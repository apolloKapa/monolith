//! Settings as a terminal draws (Appearance → Settings window → Terminal): one font, one size, on
//! lines, in thin square boxes with their names in the line. Parts at the left, the open page, and
//! under it the setting you're on: what it does, what it is now and as it came. Switches are [x],
//! numbers a row of blocks; the line you're on is turned round. What a page draws by itself (a
//! picture, a list with buttons) is as elsewhere, in this font and without round corners.

use tiny_skia::{Color, PixmapMut};

use crate::draw::{lerp, Painter};
use crate::preflooks::Geo;
use crate::prefs::{alpha, opts_of, place, value, Cat, Ctl, Hit, Prefs, Row};

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

pub const PX: f32 = 15.0;
/// a line's height, and a letter's width
pub const LINE: f32 = 22.0;
fn cw() -> f32 { CW.with(|c| c.get()) }
thread_local! { static CW: std::cell::Cell<f32> = const { std::cell::Cell::new(9.0) }; }

pub const PARTS: (f32, f32) = (22.0, 272.0);
const PAGE: f32 = 314.0;
const TOP: f32 = 58.0;
/// how tall the box under the page is: lower in a low window, so the page keeps its lines
fn says(hl: f32) -> f32 { (hl * 0.17).clamp(96.0, 146.0) }
/// how many letters a setting's name has, and how many blocks a number
const NAME: usize = 34;
const BLOCKS: usize = 24;

/// how many letters wide a word is as it's shown (a Chinese or Japanese one takes two)
fn len(t: &str) -> usize { crate::i18n::tr(t).chars().map(|c| if (c as u32) >= 0x2e80 && !(0xfb00..0xfe30).contains(&(c as u32)) { 2 } else { 1 }).sum() }

/// the open part's pages on lines: (which, how many letters in, the line)
fn tab_lines(cat: &Cat, room: usize) -> Vec<(usize, usize, usize)> {
    let (mut x, mut y) = (0, 0);
    cat.tabs.iter().enumerate().map(|(k, t)| {
        let w = len(t.1) + 4;
        if x > 0 && x + w > room { x = 0; y += 1; }
        let at = (k, x, y);
        x += w + 1;
        at
    }).collect()
}
fn inner(wl: f32) -> (f32, f32) { (PAGE + 18.0, wl - 22.0 - PAGE - 36.0) }
/// how wide the page is in a window this wide
pub fn geo_w(wl: f32) -> f32 { inner(wl).1 }
fn lines_of(st: &Prefs, wl: f32) -> usize { place(st.tab).filter(|c| c.0.tabs.len() > 1).map_or(0, |(c, _)| tab_lines(c, (inner(wl).1 / cw()) as usize).last().map_or(0, |l| l.2 + 1)) }

pub fn geo(st: &Prefs, wl: f32, hl: f32) -> Geo {
    let (x, w) = inner(wl);
    let n = lines_of(st, wl);
    Geo { x, w, top: TOP + 14.0 + if n > 0 { n as f32 * LINE + 8.0 } else { 0.0 }, bottom: page_foot(hl) - 8.0, lead: 4.0 }
}
fn foot(hl: f32) -> f32 { hl - 52.0 }
fn page_foot(hl: f32) -> f32 { foot(hl) - says(hl) - 20.0 }

/// where the search is typed: after the prompt
pub fn find_at() -> (f32, f32, f32, f32) { (22.0, 14.0, 560.0, 30.0) }

/// a box with its name in the line
fn frame(p: &mut Painter, pm: &mut PixmapMut, at: (f32, f32, f32, f32), name: &str, on: bool, s: f32) {
    let (x, y, w, h) = at;
    let (text, sub) = (p.colors.text, crate::prefrail::dim(&p.colors));
    let col = if on { lerp(sub, text, 0.6) } else { lerp(sub, bg(p), 0.35) };
    let t = (1.5 * s).round().max(1.0);
    let name = p.fit(name, PX * s, 3, (w - 60.0) * s);
    let nw = p.width_k(&name, PX * s, 3) / s;
    let mut bar = |x: f32, y: f32, w: f32, h: f32| Painter::pill_plain(pm, (x * s).round(), (y * s).round(), w, h, 0.0, col);
    let (a, b) = if name.is_empty() { (0.0, 0.0) } else { (18.0, 18.0 + nw + 18.0) };
    bar(x, y, a * s, t);
    bar(x + b, y, (w - b) * s, t);
    bar(x, y + h, w * s + t, t);
    bar(x, y, t, h * s);
    bar(x + w, y, t, h * s);
    p.text_k(pm, &name, (x + a + 9.0) * s, y * s, PX * s, text, 3);
}
fn bg(p: &Painter) -> Color { p.colors.m("surface", (13, 13, 13), 1.0) }

/// what stays the same: the two boxes at the left and round the page have the open part's name in
/// them, so only the letter's width is found here
pub fn back(p: &mut Painter, _pm: &mut PixmapMut, _wl: f32, _hl: f32, s: f32) {
    let w = p.width_k("0", PX * s, 0) / s;
    CW.with(|c| c.set(w.clamp(6.0, 12.0)));
}

/// words, then where they end
fn say(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, t: &str, col: Color, bold: bool, s: f32) -> f32 { p.text_k(pm, t, x * s, y * s, PX * s, col, if bold { 3 } else { 0 }) / s }

#[allow(clippy::too_many_arguments)]
pub fn top(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], ci: usize, hits: &mut Hits) {
    let c = &p.colors;
    let (text, sub, accent, ink) = (c.text, crate::prefrail::dim(c), c.accent, c.m("on_primary", (0, 0, 0), 1.0));
    let cat = &cats[ci];
    // the prompt, and what's typed to find
    let y = 29.0;
    let e = say(p, pm, 26.0, y, &crate::lock::user(), sub, false, s);
    let e = say(p, pm, e + cw(), y, "~", text, false, s);
    let e = say(p, pm, e + cw(), y, "monolith settings", text, true, s);
    let x = e + 2.0 * cw();
    let tid = crate::draw::mid("typed-find", 0);
    let end = p.typed_in(pm, tid, &st.query, x * s, y * s, PX * s, 360.0 * s, text, 0, false) / s;
    let ha = crate::typed::hint(tid, st.query.is_empty());
    let at = if st.query.is_empty() && !st.searching { say(p, pm, x, y, "type to search", crate::typed::faded(sub, ha), false, s) + cw() } else { end };
    Painter::pill_plain(pm, at * s, (y - 10.0) * s, cw() * s, 20.0 * s, 0.0, if st.searching { accent } else { alpha(text, 0.85) });
    if !st.query.is_empty() { hits.push((at + 6.0, y - 14.0, 40.0, 28.0, Hit::FindClear)); say(p, pm, at + 2.0 * cw(), y, "x", sub, false, s); }
    hits.push((22.0, 14.0, (at + 60.0 - 22.0).max(560.0), 30.0, Hit::Search));

    // the parts, in their groups
    let bottom = foot(hl);
    frame(p, pm, (PARTS.0, TOP, PARTS.1, bottom - TOP), "Parts", st.nav, s);
    let (y0, y1) = (TOP + 14.0, bottom - 6.0);
    let mut all: Vec<(Option<usize>, &str)> = Vec::new();
    for (k, c) in cats.iter().enumerate() {
        if k == 0 || c.gap { if let Some(g) = crate::prefisl::GROUPS.get(crate::prefisl::group(cats, k)) { all.push((None, g)); } }
        all.push((Some(k), c.title));
    }
    let step = ((y1 - y0) / all.len() as f32).clamp(18.0, LINE);
    st.max_side = (step * all.len() as f32 - (y1 - y0)).max(0.0);
    st.side_scroll = st.side_scroll.clamp(0.0, st.max_side);
    if st.rail_at != Some(ci) {
        st.rail_at = Some(ci);
        let at = all.iter().position(|a| a.0 == Some(ci)).unwrap_or(0) as f32 * step;
        if at < st.side_scroll { st.side_scroll = at; } else if at + step > st.side_scroll + y1 - y0 { st.side_scroll = at + step - (y1 - y0); }
    }
    if (st.side_glide.to - st.side_scroll).abs() > 0.01 { st.side_glide.go(st.side_scroll, false); }
    let off = st.side_glide.now();
    if st.side_glide.moving() { st.motion.moving = true; }
    let keep = (st.max_side > 0.0).then(|| crate::draw::Outside::keep(pm, y0 * s, y1 * s));
    let (lx, lw) = (PARTS.0 + 14.0, PARTS.1 - 28.0);
    for (n, (k, t)) in all.iter().enumerate() {
        let y = y0 - off + n as f32 * step;
        if y + step < y0 || y > y1 { continue; }
        let mid = y + step / 2.0;
        let Some(k) = *k else { say(p, pm, lx + 4.0, mid, t, sub, false, s); continue };
        let (is, hov) = (k == ci, st.hover == Some(Hit::Cat(k)));
        if is { Painter::pill_plain(pm, lx * s, y * s, lw * s, (step - 1.0) * s, 0.0, accent); } else if hov { Painter::pill_plain(pm, lx * s, y * s, lw * s, (step - 1.0) * s, 0.0, alpha(text, 0.10)); }
        if is { say(p, pm, lx + 4.0, mid, ">", ink, true, s); }
        let t = p.fit(t, PX * s, if is { 3 } else { 0 }, (lw - 2.0 * cw() - 8.0) * s);
        say(p, pm, lx + 4.0 + 2.0 * cw(), mid, &t, if is { ink } else { text }, is, s);
        let (a, b) = (y.max(y0), (y + step).min(y1));
        if b > a { hits.push((lx, a, lw, b - a, Hit::Cat(k))); }
    }
    if let Some(k) = keep { k.back(pm, lx * s, (lx + lw) * s); }

    // the page's box and its pages
    let pf = page_foot(hl);
    frame(p, pm, (PAGE, TOP, wl - 22.0 - PAGE, pf - TOP), cat.title, !st.nav, s);
    let (ix, iw) = inner(wl);
    if cat.tabs.len() > 1 {
        for (k, x, l) in tab_lines(cat, (iw / cw()) as usize) {
            let t = &cat.tabs[k];
            let is = t.0 == st.tab;
            let (x, mid) = (ix + x as f32 * cw(), TOP + 14.0 + (l as f32 + 0.5) * LINE);
            let w = (len(t.1) + 4) as f32 * cw();
            if is { Painter::pill_plain(pm, x * s, (mid - 10.0) * s, w * s, 20.0 * s, 0.0, accent); } else if st.hover == Some(Hit::Tab(t.0)) { Painter::pill_plain(pm, x * s, (mid - 10.0) * s, w * s, 20.0 * s, 0.0, alpha(text, 0.10)); }
            let e = say(p, pm, x + cw(), mid, &format!("{}", k + 1), if is { ink } else { sub }, is, s);
            say(p, pm, e + cw(), mid, t.1, if is { ink } else { text }, is, s);
            hits.push((x, mid - LINE / 2.0, w, LINE, Hit::Tab(t.0)));
        }
    }

    // the setting you're on
    let at = st.hover.as_ref().and_then(Hit::row).and_then(|i| st.rows.get(i).map(|r| (i, *r))).filter(|r| !r.1.title.is_empty() && !matches!(r.1.ctl, Ctl::Head | Ctl::Custom(_)));
    frame(p, pm, (PAGE, pf + 20.0, wl - 22.0 - PAGE, says(hl)), at.map_or("", |a| a.1.title), false, s);
    let y = pf + 20.0 + 24.0;
    if let Some((i, r)) = at {
        let words = st.says.iter().find(|x| x.0 == i).map(|x| x.1.clone()).unwrap_or_else(|| crate::i18n::tr(r.desc).to_string());
        let l = crate::prefs::wrap(p, &words, PX * s, iw * s, if says(hl) < 118.0 { 2 } else { 3 });
        for (k, t) in l.iter().enumerate() { say(p, pm, ix, y + k as f32 * LINE, t, text, false, s); }
        let y = pf + 20.0 + says(hl) - 26.0;
        let now = value(&st.v, &st.niri, r);
        let mut x = ix;
        let mut pair = |p: &mut Painter, pm: &mut PixmapMut, a: &str, b: &str, bold: bool| {
            if b.is_empty() || x > ix + iw - 80.0 { return; }
            x = say(p, pm, x, y, a, sub, false, s) + cw();
            let b = p.fit(b, PX * s, if bold { 3 } else { 0 }, (ix + iw - x) * s);
            x = say(p, pm, x, y, &b, text, bold, s) + 4.0 * cw();
        };
        let (a, b) = (word(r, &now), word(r, &r.def.json()));
        pair(p, pm, "Now", &a, true);
        if !crate::prefs_order::NODEF.contains(&r.key) { pair(p, pm, "As it came", &b, false); }
        if let Ctl::Number { from, to, step, unit, zero, .. } = r.ctl {
            let to = crate::pages::slide_end(r.key).or_else(|| crate::prefs_order::slide(r.page, r.title)).unwrap_or(to);
            pair(p, pm, "From", &crate::i18n::trf("{} to {}", &[&crate::prefs::number_text(from, unit, zero, step, from), &crate::prefs::number_text(to, unit, zero, step, from)]), false);
        }
    } else {
        let l = crate::prefs::wrap(p, cat.desc, PX * s, iw * s, 3);
        for (k, t) in l.iter().enumerate() { say(p, pm, ix, y + k as f32 * LINE, t, sub, false, s); }
    }

    // the keys
    let y = hl - 26.0;
    let n = cat.tabs.len();
    let pages = if n > 1 { format!("1-{}", n.min(9)) } else { String::new() };
    let keys: [(&str, &str, Option<Hit>); 8] = [("↑ ↓", "Move", None), ("← →", "Change", None), ("Tab", "Other side", None), (&pages, "Page", None), ("/", "Search", Some(Hit::Search)),
        ("r", "As it came", at.map(|a| Hit::Revert(a.0))), ("u", "Undo", Some(Hit::Set("undo:do", "0"))), ("q", "Close", Some(Hit::Close))];
    // (as many as fit in this language)
    let mut x = 24.0;
    for (k, does, hit) in keys {
        if k.is_empty() { continue; }
        let w = (len(k) + 2) as f32 * cw();
        let all = w + (len(does) + 1) as f32 * cw();
        if x + all > wl - 22.0 { continue; }
        let hov = hit.is_some() && st.hover == hit;
        Painter::pill_plain(pm, x * s, (y - 10.0) * s, w * s, 20.0 * s, 0.0, if hov { text } else { accent });
        say(p, pm, x + cw(), y, k, ink, true, s);
        say(p, pm, x + w + cw(), y, does, if hov { text } else { lerp(sub, text, 0.6) }, false, s);
        if let Some(h) = hit { hits.push((x, y - 13.0, all, 26.0, h)); }
        x += all + 2.0 * cw();
    }
}

/// a setting's value in words
fn word(r: &Row, v: &serde_json::Value) -> String {
    match r.ctl {
        Ctl::Toggle => crate::i18n::tr(if v.as_bool().unwrap_or(false) { "On" } else { "Off" }).to_string(),
        Ctl::Number { from, step, scale, unit, zero, .. } => v.as_f64().map_or(String::new(), |n| crate::i18n::tr(&crate::prefs::number_text(n / scale, unit, zero, step, from)).to_string()),
        Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Gallery(_) => opts_of(&r.ctl).and_then(|o| o.iter().find(|o| crate::prefs::matches(v, &o.0))).map_or(String::new(), |o| crate::i18n::tr(o.1).to_string()),
        Ctl::Field { .. } | Ctl::FieldBtn { .. } => v.as_str().unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// a setting that is one line here (the others are drawn as elsewhere)
pub fn plain(r: &Row) -> bool {
    let own = ["menuown:", "winop:", "ownapp:", "apprule:", "defapp:", "keys:", "bind@", "mini:", "anim:"].iter().any(|k| r.key.starts_with(k)) || matches!(r.key, "general.avatar" | "kb:layouts" | "weather:city");
    !own && !r.title.is_empty() && matches!(r.ctl, Ctl::Toggle | Ctl::Number { .. } | Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Gallery(_) | Ctl::Field { .. } | Ctl::Button { .. } | Ctl::Buttons(_))
}

/// one setting's line, `at` (left, middle, width). Gives back where its list hangs from while that's open
#[allow(clippy::too_many_arguments)]
pub fn row(p: &mut Painter, pm: &mut PixmapMut, i: usize, r: &Row, at: (f32, f32, f32), op: f32, changed: bool, s: f32, st: &mut Prefs, hits: &mut Hits) -> Option<(usize, f32, f32, f32, f32)> {
    let (x, mid, w) = at;
    let c = &p.colors;
    let (text, sub, accent, ink) = (alpha(c.text, op), alpha(crate::prefrail::dim(c), op), alpha(c.accent, op), c.m("on_primary", (0, 0, 0), 1.0));
    let cw = cw();
    let y = mid - LINE / 2.0;
    let on = st.hover.as_ref().is_some_and(|h| h.row() == Some(i)) || st.popup == Some(i);
    let name_w = (NAME + 2) as f32 * cw;
    if on {
        Painter::pill_plain(pm, x * s, y * s, w * s, (LINE - 1.0) * s, 0.0, alpha(text, 0.12));
        Painter::pill_plain(pm, x * s, y * s, name_w * s, (LINE - 1.0) * s, 0.0, accent);
        say(p, pm, x + 3.0, mid, ">", ink, true, s);
    }
    let k = if on { 3 } else { 0 };
    let t = p.fit(r.title, PX * s, k, (name_w - 4.0 * cw) * s);
    let e = say(p, pm, x + 2.0 * cw, mid, &t, if on { ink } else { text }, on, s);
    // (changed from how it came: a star)
    if changed { say(p, pm, e + cw * 0.5, mid, "*", if on { ink } else { accent }, true, s); }
    let vx = x + name_w + cw;
    let v = value(&st.v, &st.niri, r);
    let editing = st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone());
    let mut hang = None;
    let end = x + w;
    match r.ctl {
        Ctl::Toggle => { say(p, pm, vx, mid, if v.as_bool().unwrap_or(false) { "[x]" } else { "[ ]" }, text, false, s); hits.push((vx - cw, y, 5.0 * cw, LINE, Hit::Row(i))); }
        Ctl::Number { from, to, step, scale, unit, zero } => {
            let cur = v.as_f64().unwrap_or(from * scale) / scale;
            let to = crate::pages::slide_end(r.key).or_else(|| crate::prefs_order::slide(r.page, r.title)).unwrap_or(to);
            let f = if to > from { ((cur.clamp(from, to) - from) / (to - from)) as f32 } else { 0.0 };
            let bw = BLOCKS as f32 * cw;
            shade(pm, vx, y + 1.0, bw, LINE - 3.0, alpha(sub, 0.75), s);
            Painter::pill_plain(pm, vx * s, (y + 1.0) * s, (f * BLOCKS as f32).round() * cw * s, (LINE - 3.0) * s, 0.0, lerp(text, accent, 0.5));
            st.slide_at(i, vx, bw);
            let nx = vx + bw + 2.0 * cw;
            match &editing {
                Some(t) => { let e = say(p, pm, nx, mid, t, text, true, s); Painter::pill_plain(pm, e * s, (mid - 9.0) * s, cw * s, 18.0 * s, 0.0, accent); }
                None => { let t = crate::prefs::number_text(cur, unit, zero, step, from); let e = say(p, pm, nx, mid, &t, text, false, s);
                    if on && e + 18.0 * cw < end { say(p, pm, e + 4.0 * cw, mid, "← → to change", sub, false, s); } }
            }
            hits.push((nx - 4.0, y, 14.0 * cw, LINE, Hit::NumEdit(i)));
            hits.push((vx - 2.0, y, bw + 4.0, LINE, Hit::Slide(i)));
        }
        Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Gallery(_) => {
            let open = st.popup == Some(i);
            let t = word(r, &v);
            let t = if t.is_empty() { crate::i18n::tr("Choose…").to_string() } else { t };
            let t = p.fit(&t, PX * s, 0, (end - vx - 4.0 * cw) * s);
            let e = say(p, pm, vx, mid, &t, text, false, s);
            say(p, pm, e + cw, mid, if open { "▴" } else { "▾" }, sub, false, s);
            hits.push((vx - cw, y, (e - vx + 4.0 * cw).max(120.0), LINE, Hit::Open(i)));
            if open { hang = Some((i, vx - cw, y, (e - vx + 6.0 * cw).max(260.0).min(end - vx + cw), LINE)); }
        }
        Ctl::Field { placeholder } => {
            let t = editing.clone().unwrap_or_else(|| v.as_str().unwrap_or("").to_string());
            let fw = (end - vx - 4.0 * cw).min(36.0 * cw);
            say(p, pm, vx, mid, "[", sub, false, s);
            if editing.is_some() {
                let e = p.typed_in(pm, crate::draw::mid("typed-term", i), &t, (vx + cw) * s, mid * s, PX * s, fw * s, text, 0, false) / s;
                Painter::pill_plain(pm, e * s, (mid - 9.0) * s, cw * s, 18.0 * s, 0.0, if e > vx + cw + fw - 1.0 { alpha(accent, 0.6) } else { accent });
            } else {
            let shown = if t.is_empty() { p.fit(placeholder, PX * s, 0, fw * s) } else { crate::typed::fit_end(p, &t, PX * s, fw * s).into_owned() };
            say(p, pm, vx + cw, mid, &shown, if t.is_empty() { sub } else { text }, false, s);
            }
            say(p, pm, vx + fw + 2.0 * cw, mid, "]", sub, false, s);
            hits.push((vx, y, fw + 3.0 * cw, LINE, Hit::Field(i)));
        }
        Ctl::Button { label, .. } => { let b = crate::prefs_order::btn(r.page, r.title); button(p, pm, vx, y, b.map_or(label, |b| b.2), Hit::Act(i), st, hits, s); }
        Ctl::Buttons(list) => {
            let mut bx = vx;
            for (k, b) in list.iter().enumerate() { bx = button(p, pm, bx, y, if !b.label.is_empty() { b.label } else if b.icon == "add" { "+" } else { "x" }, Hit::Btn(i, k), st, hits, s) + cw; }
        }
        _ => {}
    }
    hits.push((x, y, w, LINE, Hit::Over(i)));
    hang
}

/// "< Show it >": a button. Gives back where it ends
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, t: &str, hit: Hit, st: &Prefs, hits: &mut Hits, s: f32) -> f32 {
    let (text, sub, accent, ink) = (p.colors.text, crate::prefrail::dim(&p.colors), p.colors.accent, p.colors.m("on_primary", (0, 0, 0), 1.0));
    let w = p.width_k(t, PX * s, 0) / s + 4.0 * cw();
    let hov = st.hover.as_ref() == Some(&hit);
    if hov { Painter::pill_plain(pm, x * s, y * s, w * s, (LINE - 1.0) * s, 0.0, accent); }
    let mid = y + LINE / 2.0;
    say(p, pm, x, mid, "<", if hov { ink } else { sub }, false, s);
    say(p, pm, x + 2.0 * cw(), mid, t, if hov { ink } else { text }, false, s);
    say(p, pm, x + w - cw(), mid, ">", if hov { ink } else { sub }, false, s);
    hits.push((x, y, w, LINE, hit));
    x + w
}

/// a group's name with its line across the page
pub fn heading(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, w: f32, t: &str, op: f32, s: f32) {
    let (text, sub) = (alpha(p.colors.text, op), alpha(crate::prefrail::dim(&p.colors), op));
    let t = p.fit(t, PX * s, 3, (w - 60.0) * s);
    let e = say(p, pm, x, mid, &t, text, true, s) + cw();
    Painter::pill_plain(pm, (e * s).round(), (mid * s).round(), (x + w - e) * s, (1.5 * s).round().max(1.0), 0.0, lerp(sub, bg(p), 0.35));
}
/// blocks half there: dots
fn shade(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, c: Color, s: f32) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let d = (s.round() as i32).max(1);
    let (x0, y0) = ((x * s).round() as i32, (y * s).round() as i32);
    let (x1, y1) = (((x + w) * s).round() as i32, ((y + h) * s).round() as i32);
    let a = c.alpha();
    let v = [c.red(), c.green(), c.blue()].map(|k| k * a * 255.0);
    let data = pm.data_mut();
    for yy in y0.max(0)..y1.min(ph) {
        for xx in x0.max(0)..x1.min(pw) {
            if ((xx - x0) / d) % 3 != 0 || ((yy - y0) / d) % 3 != 0 { continue; }
            let k = ((yy * pw + xx) * 4) as usize;
            for (o, v) in data[k..k + 3].iter_mut().zip(v) { *o = (*o as f32 * (1.0 - a) + v) as u8; }
            data[k + 3] = (data[k + 3] as f32 * (1.0 - a) + a * 255.0) as u8;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_on_as_many_lines_as_they_need() {
        let cats = crate::prefs_data::CATS;
        for c in cats {
            let l = tab_lines(c, 80);
            assert_eq!(l.len(), c.tabs.len());
            for (a, b) in l.iter().zip(l.iter().skip(1)) { assert!(b.2 == a.2 && b.1 > a.1 + len(c.tabs[a.0].1) + 3 || b.2 == a.2 + 1 && b.1 == 0, "{:?}", l); }
            assert!(l.iter().all(|x| x.1 + len(c.tabs[x.0].1) + 4 <= 80));
        }
    }
}
