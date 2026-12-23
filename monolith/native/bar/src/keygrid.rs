//! Super + P: every shortcut you have, by what it's for. The groups down the side with how many
//! are in each (the one you're at lit), the shortcuts beside them by name with their keys drawn as
//! keys. Typing finds one by what it does or by its keys ("super b"); a click on one goes to it in
//! Settings, to change it. The same list and names as Settings → Keyboard shortcuts (keys.py).

use std::sync::Mutex;

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::keyspage::{self, SECTIONS};
use crate::launcher::{self, Do, Entry, CAT_BASE, FIELD};

const SIDE: f32 = 262.0;
const GAP: f32 = 12.0;
const HEAD: f32 = 38.0;
const ROW: f32 = 40.0;
/// a line of keys, in a row with more of them than fit beside each other
const LINE: f32 = 30.0;
const CAP: f32 = 24.0;
/// under a group's last row
const AFTER: f32 = 10.0;
/// between two keys of a set; around the word between two sets
const TIGHT: f32 = 4.0;
/// the button's hit, after the groups'
pub const CHANGE: usize = 900;
/// keys in a set, and sets, in an Entry's `sub`
const KEY: char = '\u{1f}';
/// stands for the numbers left out between two keys ("1 … 0")
const TO: &str = "…";

/// a group down the side: its name, its icon, how many it has
#[derive(Clone, Debug, PartialEq)]
pub struct Sec { pub name: String, pub icon: &'static str }

#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub secs: Vec<Sec>,
    /// each shortcut's lines of keys, by its place in the list
    lines: Vec<usize>,
    size: (f32, f32),
    /// the group picked at the side (or by an arrow): lit until the list is scrolled
    pub pick: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row { Head(usize), Item(usize) }

// ── the list ──

static KEPT: Mutex<Option<Vec<Entry>>> = Mutex::new(None);
static NEWS: Mutex<Option<Vec<Entry>>> = Mutex::new(None);

/// what the menu shows. Read once (a tenth of a second), then kept: shown at once the next time,
/// and read again behind it, in case a shortcut was changed meanwhile (`news`)
pub fn load() -> Vec<Entry> {
    let kept = KEPT.lock().ok().and_then(|k| k.clone());
    if let Some(k) = kept {
        std::thread::spawn(|| {
            let now = read();
            let new = KEPT.lock().ok().is_some_and(|mut k| { let new = k.as_ref().is_none_or(|k| !same(k, &now)); if new { *k = Some(now.clone()); } new });
            if new { if let Ok(mut n) = NEWS.lock() { *n = Some(now); } crate::pages::redraw(); }
        });
        return k;
    }
    let l = read();
    if let Ok(mut k) = KEPT.lock() { *k = Some(l.clone()); }
    l
}
/// a newer list than the one shown
pub fn news() -> Option<Vec<Entry>> { NEWS.lock().ok().and_then(|mut n| n.take()) }
fn same(a: &[Entry], b: &[Entry]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.name == b.name && a.sub == b.sub && a.cats == b.cats) }

fn read() -> Vec<Entry> {
    let l = keyspage::list().map(|v| entries(&v)).unwrap_or_default();
    if !l.is_empty() { return l; }
    // (no Python, or a config it can't read: the keys as the desktop has them, one list)
    launcher::keys().into_iter().map(|e| Entry { keywords: e.sub.clone(), sub: set_of(&e.sub), cats: "Other".into(), id: e.name.clone(), ..e }).collect()
}
fn set_of(keys: &str) -> String { keyspage::caps(keys).join(&KEY.to_string()) }

/// keys.py's groups as the menu's entries, group after group: `cats` the group, `sub` the keys by
/// name, `keywords` the same as they're written, `id` what finds it in Settings. Ones with no keys
/// left out; "Workspace 1" to "Workspace 10", with keys alike, as one
fn entries(v: &Value) -> Vec<Entry> {
    struct It { title: String, sec: String, keys: Vec<String>, to: usize }
    let mut l: Vec<It> = Vec::new();
    for g in v["groups"].as_array().into_iter().flatten() {
        let keys: Vec<String> = g["keys"].as_array().into_iter().flatten().filter_map(|k| k["key"].as_str()).map(String::from).collect();
        let (Some(t), false) = (g["title"].as_str(), keys.is_empty()) else { continue };
        let it = It { title: t.into(), sec: g["section"].as_str().filter(|s| !s.is_empty()).unwrap_or("Other").into(), keys, to: 0 };
        if let Some(p) = l.last_mut().filter(|p| p.sec == it.sec && follows(&p.title, p.to, &p.keys, &it.title, &it.keys)) { p.to = p.to.max(1) + 1; p.keys.extend(it.keys); continue; }
        l.push(it);
    }
    let place = |s: &str| SECTIONS.iter().position(|x| x.1 == s).unwrap_or(SECTIONS.len());
    // (your own config's groups, and the like, after the known ones as they come)
    let mut own: Vec<String> = Vec::new();
    for i in &l { if place(&i.sec) == SECTIONS.len() && !own.contains(&i.sec) { own.push(i.sec.clone()); } }
    l.sort_by_key(|i| (place(&i.sec), own.iter().position(|o| *o == i.sec)));
    l.into_iter().map(|i| {
        let name = crate::i18n::tr(&i.title).to_string();
        let (name, sub, id) = if i.to > 1 {
            // (its sets: the first one's, with the last one's number after it)
            let n = i.keys.len() / i.to;
            let sub = i.keys[..n].iter().zip(&i.keys[i.keys.len() - n..]).map(|(a, b)| format!("{}{KEY}{TO}{KEY}{}", set_of(a), keyspage::caps(b).pop().unwrap_or_default())).collect::<Vec<_>>().join("\n");
            let at = name.rfind('1').unwrap_or(name.len());
            (format!("{}1 – {}{}", &name[..at], i.to, name.get(at + 1..).unwrap_or("")), sub, i.title.trim_end_matches(" 1").to_string())
        } else { (name, i.keys.iter().map(|k| set_of(k)).collect::<Vec<_>>().join("\n"), i.title.clone()) };
        Entry { id, name, sub, keywords: i.keys.join("\n"), icon: String::new(), glyph: None, act: Do::Nothing, cats: i.sec }
    }).collect()
}

/// "Workspace 2" after "Workspace 1", its keys the same but for the number
fn follows(was: &str, to: usize, was_keys: &[String], now: &str, now_keys: &[String]) -> bool {
    let n = to.max(1) + 1;
    let Some(head) = was.strip_suffix(" 1") else { return false };
    let per = was_keys.len() / to.max(1);
    now.strip_prefix(head) == Some(format!(" {n}").as_str()) && now_keys.len() == per
        && now_keys.iter().zip(was_keys).all(|(a, b)| b.strip_suffix('1').is_some_and(|h| a.strip_prefix(h) == Some((n % 10).to_string().as_str())))
}

/// the shortcuts matching what's typed, in their order: by what they do, their group, or their keys
pub fn find(apps: &[Entry], q: &str) -> Vec<usize> {
    apps.iter().enumerate().filter(|(_, e)| {
        let keys: Vec<(String, String)> = e.keywords.split('\n').map(|k| (k.to_string(), keyspage::said(k))).collect();
        keyspage::fits(q, &e.name, &e.cats, &keys) || !q.contains('+') && keyspage::fits(q, &e.id, &e.cats, &keys)
    }).map(|(i, _)| i).collect()
}

// ── where everything is ──

fn cap_w(p: &mut Painter, t: &str, s: f32) -> f32 { if t == TO { 14.0 } else { (p.width_k(t, cap_px(t) * s, 5) / s + 15.0).max(CAP) } }
/// a key's letters: the arrows bigger, they're drawn small
fn cap_px(t: &str) -> f32 { if matches!(t, "←" | "→" | "↑" | "↓") { 16.0 } else { 11.5 } }
/// the word between two sets
fn or_w(p: &mut Painter, s: f32) -> f32 { p.width(crate::i18n::tr("or"), 11.5 * s) / s + 14.0 }

/// a row's sets: each one's keys, its x from the row's right end (to the left), its line
fn lay(p: &mut Painter, sub: &str, room: f32, s: f32) -> (Vec<(Vec<String>, f32, usize)>, usize) {
    let or = or_w(p, s);
    let mut lines: Vec<Vec<(Vec<String>, f32)>> = vec![Vec::new()];
    let mut x = 0.0;
    for set in sub.split('\n').filter(|t| !t.is_empty()) {
        let caps: Vec<String> = set.split(KEY).map(String::from).collect();
        let w = caps.iter().map(|c| cap_w(p, c, s) + TIGHT).sum::<f32>() - TIGHT;
        if x > 0.0 && x + or + w > room { lines.push(Vec::new()); x = 0.0; }
        x += if x > 0.0 { or } else { 0.0 } + w;
        if let Some(l) = lines.last_mut() { l.push((caps, w)); }
    }
    let n = lines.len();
    let mut out = Vec::new();
    for (k, l) in lines.into_iter().enumerate() {
        let mut x = l.iter().map(|e| e.1).sum::<f32>() + or * l.len().saturating_sub(1) as f32;
        for (caps, w) in l { out.push((caps, x, k)); x -= w + or; }
    }
    (out, n)
}

impl Grid {
    /// for these shortcuts, on a screen of this size (logical)
    pub fn new(p: &mut Painter, apps: &[Entry], screen: (f32, f32)) -> Grid {
        Grid::sized(p, apps, ((screen.0 - 48.0).min(1020.0).round(), (screen.1 * 0.88).min(680.0).round()))
    }
    /// a newer list in the same menu
    pub fn again(&self, p: &mut Painter, apps: &[Entry]) -> Grid { Grid::sized(p, apps, self.size) }
    fn sized(p: &mut Painter, apps: &[Entry], size: (f32, f32)) -> Grid {
        let mut g = Grid { size, ..Default::default() };
        for e in apps {
            if g.secs.iter().all(|s| s.name != e.cats) { g.secs.push(Sec { name: e.cats.clone(), icon: SECTIONS.iter().find(|s| s.1 == e.cats).map_or("keyboard", |s| s.2) }); }
        }
        let room = g.keys_room();
        g.lines = apps.iter().map(|e| lay(p, &e.sub, room, 1.0).1).collect();
        g
    }
    pub fn size(&self) -> (u32, u32) { (self.size.0 as u32, self.size.1 as u32) }
    /// the list's width, and the part of it for the keys
    fn wide(&self) -> f32 { self.size.0 - 2.0 * launcher::pad() - SIDE - GAP }
    fn keys_room(&self) -> f32 { self.wide() * 0.6 }
    fn room(&self) -> f32 { self.size.1 - 2.0 * launcher::pad() - FIELD - 8.0 }
    /// the rows for these results, each with its top and height
    pub fn rows(&self, apps: &[Entry], results: &[usize]) -> Vec<(f32, f32, Row)> {
        let mut out = Vec::new();
        let (mut y, mut last) = (0.0, usize::MAX);
        for (i, &a) in results.iter().enumerate() {
            let Some(e) = apps.get(a) else { continue };
            let sec = self.sec(e);
            if sec != last { if last != usize::MAX { y += AFTER; } out.push((y, HEAD, Row::Head(sec))); y += HEAD; last = sec; }
            let h = ROW + (self.lines.get(a).copied().unwrap_or(1).max(1) - 1) as f32 * LINE;
            out.push((y, h, Row::Item(i)));
            y += h;
        }
        out
    }
    fn sec(&self, e: &Entry) -> usize { self.secs.iter().position(|s| s.name == e.cats).unwrap_or(0) }
    pub fn end(&self, rows: &[(f32, f32, Row)]) -> f32 { rows.last().map_or(0.0, |r| (r.0 + r.1 - self.room()).max(0.0)) }
    /// how far down for a group to be at the top
    pub fn top_of(rows: &[(f32, f32, Row)], sec: usize) -> Option<f32> { rows.iter().find(|r| r.2 == Row::Head(sec)).map(|r| r.0) }
    /// the group you're at, `y` down: the one at the top at the start, at the bottom at the end (the
    /// last ones are too short to ever get to the top)
    pub fn at(&self, rows: &[(f32, f32, Row)], y: f32) -> usize {
        if let Some(k) = self.pick { return k; }
        let end = self.end(rows);
        let eye = y + 8.0 + if end > 0.0 { (self.room() - 16.0) * (y / end).clamp(0.0, 1.0) } else { 0.0 };
        rows.iter().rev().find_map(|r| match r.2 { Row::Head(k) if r.0 <= eye => Some(k), _ => None }).unwrap_or(0)
    }
    /// how far down for this one to show, with its group's name if it's the first in it
    pub fn show(&self, rows: &[(f32, f32, Row)], sel: usize, y: f32) -> f32 {
        let Some(k) = rows.iter().position(|r| r.2 == Row::Item(sel)) else { return y };
        let top = if k > 0 && matches!(rows[k - 1].2, Row::Head(_)) { rows[k - 1].0 } else { rows[k].0 };
        let bottom = rows[k].0 + rows[k].1;
        if top < y { top } else if bottom > y + self.room() { bottom - self.room() } else { y }
    }
    /// the first one showing, `y` down (where the arrows start)
    pub fn first(rows: &[(f32, f32, Row)], y: f32) -> usize { rows.iter().find_map(|r| match r.2 { Row::Item(i) if r.0 >= y - 1.0 => Some(i), _ => None }).unwrap_or(0) }
    /// the group a result is in
    pub fn of(&self, apps: &[Entry], results: &[usize], i: usize) -> Option<usize> { results.get(i).and_then(|&a| apps.get(a)).map(|e| self.sec(e)) }
    /// the group after (or before) this one that has something in it
    pub fn next(&self, rows: &[(f32, f32, Row)], now: usize, back: bool) -> usize {
        let l: Vec<usize> = rows.iter().filter_map(|r| if let Row::Head(k) = r.2 { Some(k) } else { None }).collect();
        if l.is_empty() { return now; }
        let at = l.iter().position(|&k| k == now).unwrap_or(0) + if back { l.len() - 1 } else { 1 };
        l[at % l.len()]
    }
}

pub struct View<'a> { pub apps: &'a [Entry], pub results: &'a [usize], pub query: &'a str, pub hover: Option<usize>,
    /// the one chosen by the arrows (none until they're used)
    pub sel: Option<usize>, pub grid: &'a Grid, pub y: f32,
    /// where the light at the side is, in groups: gliding from one to the next
    pub lit: f32 }

/// a group's height at the side: all of them fit
fn item_h(n: usize, room: f32) -> f32 { (room / n.max(1) as f32).clamp(20.0, 40.0) }

/// the menu; returns each shortcut's box (its place in the results), each group's (CAT_BASE + which)
/// and the button's (CAT_BASE + CHANGE)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let (soft, softer, hair) = (p.colors.soft, p.colors.softer, p.colors.hair);
    let cap = p.colors.m("surface_container_highest", (52, 52, 52), 1.0);
    let cap_edge = crate::draw::lerp(cap, p.colors.panel, 0.6);
    let dy = (1.0 - progress) * 14.0 * s;
    launcher::sheet(p, &mut pm, dy, s);
    let pad = launcher::pad();
    let g = v.grid;
    let high = g.size.1 - 2.0 * pad;
    let rows = g.rows(v.apps, v.results);
    let end = g.end(&rows);
    let y = v.y.clamp(0.0, end);

    // ── the side ──
    let sx = pad;
    Painter::pill(&mut pm, sx * s, dy + pad * s, SIDE * s, high * s, 18.0 * s, soft);
    let title = p.fit(crate::i18n::tr("Keyboard shortcuts"), 14.5 * s, 5, (SIDE - 32.0) * s);
    p.text_k(&mut pm, &title, (sx + 16.0) * s, dy + (pad + 25.0) * s, 14.5 * s, text, 5);
    let (top, foot) = (pad + 46.0, 46.0);
    let ih = item_h(g.secs.len(), high - 46.0 - foot - 8.0);
    let now = g.at(&rows, y);
    if !rows.is_empty() {
        let ly = top + v.lit.clamp(0.0, g.secs.len().saturating_sub(1) as f32) * ih;
        Painter::pill(&mut pm, (sx + 8.0) * s, dy + (ly + 1.0) * s, (SIDE - 16.0) * s, (ih - 2.0) * s, 12.0 * s, softer);
        Painter::pill(&mut pm, (sx + 8.0) * s, dy + (ly + ih / 2.0 - 8.0) * s, 3.0 * s, 16.0 * s, 1.5 * s, accent);
    }
    for (k, sec) in g.secs.iter().enumerate() {
        let iy = top + k as f32 * ih;
        let mid = iy + ih / 2.0;
        // (while something's typed: how many of them match; none, dimmed)
        let n = v.results.iter().filter(|&&a| v.apps.get(a).is_some_and(|e| e.cats == sec.name)).count();
        let on = k == now && !rows.is_empty();
        if !on && v.hover == Some(CAT_BASE + k) { Painter::pill(&mut pm, (sx + 8.0) * s, dy + (iy + 1.0) * s, (SIDE - 16.0) * s, (ih - 2.0) * s, 12.0 * s, softer); }
        let mut col = if on { text } else { dim };
        if n == 0 { col.set_alpha(col.alpha() * 0.45); }
        crate::cc::glyph_f(p, &mut pm, sec.icon, sx + 28.0, dy / s + mid, 19.0, if on { accent } else { col }, s, on);
        let num = n.to_string();
        let nw = p.width(&num, 11.5 * s) / s;
        p.text(&mut pm, &num, (sx + SIDE - 20.0 - nw) * s, dy + mid * s, 11.5 * s, col, false);
        // (a long one a little smaller, before it's cut)
        let (full, room) = (crate::i18n::tr(&sec.name).to_string(), (SIDE - 46.0 - 28.0 - nw) * s);
        let px = [13.0, 12.2, 11.4].into_iter().find(|px| p.width_k(&full, px * s, 5) <= room).unwrap_or(11.4);
        let name = p.fit(&full, px * s, 5, room);
        p.text_k(&mut pm, &name, (sx + 46.0) * s, dy + mid * s, px * s, col, 5);
        hits.push((sx + 8.0, iy, SIDE - 16.0, ih, CAT_BASE + k));
    }
    // (to change them: Settings)
    let by = pad + high - foot;
    let over = v.hover == Some(CAT_BASE + CHANGE);
    Painter::pill(&mut pm, (sx + 8.0) * s, dy + by * s, (SIDE - 16.0) * s, (foot - 8.0) * s, 12.0 * s, if over { cap } else { softer });
    crate::cc::glyph_f(p, &mut pm, "edit", sx + 28.0, dy / s + by + (foot - 8.0) / 2.0, 17.0, accent, s, false);
    let t = p.fit(crate::i18n::tr("Change your keybinds"), 12.5 * s, 5, (SIDE - 66.0) * s);
    p.text_k(&mut pm, &t, (sx + 46.0) * s, dy + (by + (foot - 8.0) / 2.0) * s, 12.5 * s, text, 5);
    hits.push((sx + 8.0, by, SIDE - 16.0, foot - 8.0, CAT_BASE + CHANGE));

    // ── the list ──
    let (x0, wide) = (pad + SIDE + GAP, g.wide());
    launcher::field(p, &mut pm, launcher::Kind::Keys, v.query, v.results.len(), (x0 * s, dy + pad * s, wide * s), s);
    let gy = pad + FIELD + 8.0;
    let room = g.room();
    if let Some(mut layer) = tiny_skia::Pixmap::new(w, h) {
        let mut lm = layer.as_mut();
        let or = crate::i18n::tr("or").to_string();
        for (k, &(ry, rh, row)) in rows.iter().enumerate() {
            let t = gy + ry - y;
            if t + rh < gy { continue; }
            if t > gy + room { break; }
            match row {
                Row::Head(sec) => {
                    let name = crate::i18n::tr(&g.secs[sec].name).to_string();
                    p.text_k(&mut lm, &name, (x0 + 12.0) * s, dy + (t + rh / 2.0 + 3.0) * s, 13.0 * s, if sec == now { accent } else { dim }, 5);
                }
                Row::Item(i) => {
                    let Some(e) = v.results.get(i).and_then(|&a| v.apps.get(a)) else { continue };
                    let (hov, sel) = (v.hover == Some(i), v.sel == Some(i));
                    // (a line between two, not beside the lit one)
                    let lit = |r: Option<&(f32, f32, Row)>| r.is_some_and(|r| matches!(r.2, Row::Item(j) if v.hover == Some(j) || v.sel == Some(j)));
                    if hov || sel { Painter::pill(&mut lm, x0 * s, dy + (t + 1.0) * s, wide * s, (rh - 2.0) * s, 12.0 * s, if sel { softer } else { soft }); }
                    else if matches!(rows.get(k + 1).map(|r| r.2), Some(Row::Item(_))) && !lit(rows.get(k + 1)) { Painter::pill(&mut lm, (x0 + 12.0) * s, dy + (t + rh - 0.5) * s, (wide - 24.0) * s, s.max(1.0), 0.0, hair); }
                    let (sets, lines) = lay(p, &e.sub, g.keys_room(), s);
                    let right = x0 + wide - 12.0;
                    let far = sets.iter().map(|e| e.1).fold(0.0, f32::max);
                    let y1 = t + (rh - (lines as f32 - 1.0) * LINE) / 2.0;
                    for (j, (caps, from, line)) in sets.iter().enumerate() {
                        let mut x = right - from;
                        let mid = y1 + *line as f32 * LINE;
                        for c in caps {
                            let cw = cap_w(p, c, s);
                            let px = cap_px(c);
                            let tw = p.width_k(c, px * s, 5) / s;
                            if c != TO {
                                // (a keycap: its face, its side a little darker under it)
                                Painter::pill(&mut lm, x * s, dy + (mid - CAP / 2.0 + 1.0) * s, cw * s, CAP * s, 7.0 * s, cap_edge);
                                Painter::pill(&mut lm, x * s, dy + (mid - CAP / 2.0 - 1.0) * s, cw * s, (CAP - 1.0) * s, 7.0 * s, cap);
                            }
                            p.text_k(&mut lm, c, (x + (cw - tw) / 2.0) * s, dy + (mid - 1.0) * s, px * s, if c == TO { dim } else { text }, 5);
                            x += cw + TIGHT;
                        }
                        if sets.get(j + 1).is_some_and(|n| n.2 == *line) { p.text(&mut lm, &or, (x - TIGHT + 7.0) * s, dy + (mid - 0.5) * s, 11.5 * s, dim, false); }
                    }
                    let pen = if hov || sel { 24.0 } else { 0.0 };
                    let name = p.fit(&e.name, 13.5 * s, 0, (wide - 24.0 - far - 16.0 - pen) * s);
                    p.text(&mut lm, &name, (x0 + 12.0) * s, dy + (t + rh / 2.0) * s, 13.5 * s, text, false);
                    if pen > 0.0 { let nw = p.width(&name, 13.5 * s) / s; crate::cc::glyph_f(p, &mut lm, "edit", x0 + 12.0 + nw + 15.0, dy / s + t + rh / 2.0, 14.0, dim, s, false); }
                    // (only what shows can be pressed)
                    let (v0, v1) = (t.max(gy), (t + rh).min(gy + room));
                    if v1 > v0 + 4.0 { hits.push((x0, v0, wide, v1 - v0, i)); }
                }
            }
        }
        crate::draw::blit_clip(&mut pm, &layer, 0.0, dy + gy * s, w as f32, room * s);
    }
    if v.results.is_empty() {
        let say = crate::i18n::tr("No shortcut matches").to_string();
        let tw = p.width(&say, 14.0 * s) / s;
        crate::cc::glyph_f(p, &mut pm, "search_off", x0 + wide / 2.0, dy / s + gy + room / 2.0 - 26.0, 34.0, dim, s, false);
        p.text(&mut pm, &say, (x0 + (wide - tw) / 2.0) * s, dy + (gy + room / 2.0 + 8.0) * s, 14.0 * s, dim, false);
    }
    if end > 0.0 {
        let bar = (room * room / (room + end)).max(28.0);
        Painter::pill(&mut pm, (x0 + wide + (pad - 3.0) / 2.0) * s, dy + (gy + (room - bar) * y / end) * s, 3.0 * s, bar * s, 1.5 * s, hair);
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn some() -> Vec<Entry> {
        let k = |title: &str, sec: &str, keys: &[&str]| json!({ "act": title, "title": title, "section": sec, "keys": keys.iter().map(|k| json!({ "key": k })).collect::<Vec<_>>() });
        let mut l = vec![k("Lock the screen", "Session", &["Super+L"]), k("Web browser", "Apps", &["Super+B"]), k("Files", "Apps", &["Super+E", "Super+Shift+E"]), k("Sound", "Monolith", &[])];
        for i in 1..=10 { l.push(k(&format!("Workspace {i}"), "Workspaces", &[&format!("Super+{}", i % 10)])); }
        for i in 1..=3 { l.push(k(&format!("Move the window to workspace {i}"), "Workspaces", &[&format!("Super+Ctrl+{i}"), &format!("Super+Shift+{i}")])); }
        // (one with keys of its own: not in the run)
        l.push(k("Move the window to workspace 4", "Workspaces", &["Super+F4"]));
        l.push(k("Mine", "Your Bedrock config (config.toml)", &["Super+Y"]));
        entries(&json!({ "groups": l }))
    }
    fn grid(apps: &[Entry]) -> Grid {
        let mut g = Grid { size: (980.0, 300.0), lines: vec![1; apps.len()], ..Default::default() };
        for e in apps { if g.secs.iter().all(|s| s.name != e.cats) { g.secs.push(Sec { name: e.cats.clone(), icon: "keyboard" }); } }
        g
    }

    #[test]
    fn by_group_and_numbers_as_one() {
        let l = some();
        assert_eq!(l.iter().map(|e| e.cats.as_str()).collect::<Vec<_>>(), ["Apps", "Apps", "Workspaces", "Workspaces", "Workspaces", "Session", "Your Bedrock config (config.toml)"]);
        assert_eq!((l[2].name.as_str(), l[2].sub.as_str()), ("Workspace 1 – 10", "Super\u{1f}1\u{1f}…\u{1f}0"));
        assert_eq!((l[3].name.as_str(), l[3].sub.as_str()), ("Move the window to workspace 1 – 3", "Super\u{1f}Ctrl\u{1f}1\u{1f}…\u{1f}3\nSuper\u{1f}Shift\u{1f}1\u{1f}…\u{1f}3"));
        assert_eq!(l[4].name, "Move the window to workspace 4");
        assert_eq!(l[1].sub, "Super\u{1f}E\nSuper\u{1f}Shift\u{1f}E");
    }

    #[test]
    fn found_by_name_or_keys() {
        let l = some();
        let names = |q: &str| find(&l, q).into_iter().map(|i| l[i].name.clone()).collect::<Vec<_>>();
        assert_eq!(names("brow"), ["Web browser"]);
        assert_eq!(names("super+b"), ["Web browser"]);
        assert_eq!(names("super b"), ["Web browser"]);
        assert_eq!(names("super shift"), ["Files", "Move the window to workspace 1 – 3"]);
        assert_eq!(names("super 7"), ["Workspace 1 – 10"]);
        // (one of the numbers in a row that stands for ten)
        assert_eq!(names("super+7"), ["Workspace 1 – 10"]);
        assert_eq!(names("workspace 7"), ["Workspace 1 – 10"]);
        assert_eq!(names("").len(), l.len());
        assert!(names("nothing like it").is_empty());
    }

    #[test]
    fn the_side_follows() {
        let l = some();
        let g = grid(&l);
        let all = find(&l, "");
        let rows = g.rows(&l, &all);
        let end = g.end(&rows);
        assert!(end > 0.0);
        // (the first at the top, the last at the end, none skipped backwards between)
        assert_eq!((g.at(&rows, 0.0), g.at(&rows, end)), (0, g.secs.len() - 1));
        let mut was = 0;
        for k in 0..=100 { let at = g.at(&rows, end * k as f32 / 100.0); assert!(at >= was); was = at; }
        // (every one shows when it's chosen; every group can be gone to)
        for i in 0..all.len() {
            let y = g.show(&rows, i, 0.0);
            let r = rows.iter().find(|r| r.2 == Row::Item(i)).unwrap();
            assert!(r.0 >= y && r.0 + r.1 <= y + g.room() + 0.01 && y <= end + 0.01);
        }
        for k in 0..g.secs.len() { assert!(Grid::top_of(&rows, k).is_some()); }
        assert_eq!((g.next(&rows, 0, false), g.next(&rows, 0, true)), (1, g.secs.len() - 1));
        // (typed: only the groups with something in them)
        let few = find(&l, "super+l");
        let rows = g.rows(&l, &few);
        assert_eq!((rows.len(), g.at(&rows, 0.0)), (2, 2));
        assert_eq!(g.at(&g.rows(&l, &[]), 0.0), 0);
    }
}
