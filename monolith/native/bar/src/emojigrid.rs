//! The emoji menu: every emoji in a grid under its group's name, the groups as tabs over it (the
//! ones used last first), and a strip at the bottom with the one pointed at or chosen, big, by
//! name. The wheel goes through all of them, and the tabs follow; a tab goes to its group. Typing
//! searches them all.

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::launcher::{self, Entry, CAT_BASE, FIELD};

/// (emoji, name, group, short names, tags)
pub type Emoji = (String, String, usize, String, String);

/// core/emoji.js's list
pub fn parse(js: &str) -> Vec<Emoji> {
    let Some(start) = js.find("var list = ") else { return Vec::new() };
    let rest = &js[start + 11..];
    let Some(end) = rest.find("];") else { return Vec::new() };
    let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&rest[..end + 1]) else { return Vec::new() };
    let t = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    list.iter().filter_map(|e| Some((e[0].as_str()?.to_string(), e[1].as_str()?.to_string(), e[2].as_u64().unwrap_or(0) as usize, t(&e[3]), t(&e[4])))).collect()
}

/// the groups, as core/emoji.js numbers them: a name, the emoji on its tab
const GROUPS: [(&str, &str); 9] = [("Smileys and emotion", "😀"), ("People and body", "👋"), ("Animals and nature", "🐻"), ("Food and drink", "🍔"),
    ("Travel and places", "🚗"), ("Activities", "⚽"), ("Objects", "💡"), ("Symbols", "🔣"), ("Flags", "🚩")];
/// the group of the ones used last
const RECENT: usize = GROUPS.len();
fn group_name(g: usize) -> &'static str { GROUPS.get(g).map_or("Recently used", |x| x.0) }

const COLS: usize = 10;
const CELL: f32 = 48.0;
const HEAD: f32 = 32.0;
const GAP: f32 = 8.0;
const TABS: f32 = 42.0;
const FOOT: f32 = 56.0;
/// the grid's room
const ROOM: f32 = 348.0;

/// the menu's size
pub fn size() -> (u32, u32) { (launcher::W, (launcher::pad() * 2.0 + FIELD + GAP + TABS + GAP + ROOM + FOOT) as u32) }

/// a row of the grid: where it starts and how tall it is, a group's name or emojis (from which of
/// the results, how many)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row { Head(usize), Cells(usize, usize) }

/// the groups shown: which, its first emoji among the results, how many
#[derive(Clone, Debug, Default)]
pub struct Grid { pub groups: Vec<(usize, usize, usize)> }

impl Grid {
    /// everything, group by group, the ones used last first: the results' order
    pub fn new(apps: &[Entry]) -> (Grid, Vec<usize>) { Grid::with(apps, &recent()) }
    fn with(apps: &[Entry], recent: &[String]) -> (Grid, Vec<usize>) {
        let mut out = Vec::new();
        let mut groups = Vec::new();
        for ch in recent { if let Some(i) = apps.iter().position(|e| e.glyph.as_ref().is_some_and(|g| &g.0 == ch)) { out.push(i); } }
        if !out.is_empty() { groups.push((RECENT, 0, out.len())); }
        for g in 0..GROUPS.len() {
            let at = out.len();
            let name = g.to_string();
            out.extend(apps.iter().enumerate().filter(|(_, e)| e.cats == name).map(|(i, _)| i));
            if out.len() > at { groups.push((g, at, out.len() - at)); }
        }
        (Grid { groups }, out)
    }
    /// the rows, each with its top and height; `n`: the results found by typing (one list, no names)
    pub fn rows(&self, typed: Option<usize>) -> Vec<(f32, f32, Row)> {
        let mut out = Vec::new();
        let mut y = 0.0;
        let mut cells = |out: &mut Vec<(f32, f32, Row)>, y: &mut f32, at: usize, n: usize| for k in (0..n).step_by(COLS) { out.push((*y, CELL, Row::Cells(at + k, (n - k).min(COLS)))); *y += CELL; };
        if let Some(n) = typed { cells(&mut out, &mut y, 0, n); return out; }
        for &(g, at, n) in &self.groups { out.push((y, HEAD, Row::Head(g))); y += HEAD; cells(&mut out, &mut y, at, n); y += 6.0; }
        out
    }
    /// how far down the grid goes
    pub fn end(rows: &[(f32, f32, Row)]) -> f32 { rows.last().map_or(0.0, |r| (r.0 + r.1 - ROOM).max(0.0)) }
    /// where the `k`th group's name is
    pub fn top_of(&self, k: usize) -> f32 {
        let Some(g) = self.groups.get(k) else { return 0.0 };
        self.rows(None).iter().find(|r| r.2 == Row::Head(g.0)).map_or(0.0, |r| r.0)
    }
    /// the group shown at the top with the grid `y` down
    pub fn at(&self, y: f32) -> usize { (0..self.groups.len()).rev().find(|&k| self.top_of(k) <= y + 8.0).unwrap_or(0) }
    /// the group an emoji is in
    pub fn of(&self, i: usize) -> usize { self.groups.iter().position(|g| i >= g.1 && i < g.1 + g.2).unwrap_or(0) }
    /// the emoji above or below another (`d` rows): over a group's name into the next one
    pub fn step(rows: &[(f32, f32, Row)], sel: usize, d: i32) -> usize {
        let cells: Vec<(usize, usize)> = rows.iter().filter_map(|r| if let Row::Cells(a, n) = r.2 { Some((a, n)) } else { None }).collect();
        let Some(k) = cells.iter().position(|&(a, n)| sel >= a && sel < a + n) else { return 0 };
        let (a, n) = cells[(k as i32 + d).clamp(0, cells.len() as i32 - 1) as usize];
        a + (sel - cells[k].0).min(n - 1)
    }
    /// how far down the grid has to be for this emoji to show, as near as can be to where it is
    pub fn show(rows: &[(f32, f32, Row)], sel: usize, y: f32) -> f32 {
        let Some(k) = rows.iter().position(|r| matches!(r.2, Row::Cells(a, n) if sel >= a && sel < a + n)) else { return y };
        // (a group's first row: with its name)
        let top = if k > 0 && matches!(rows[k - 1].2, Row::Head(_)) { rows[k - 1].0 } else { rows[k].0 };
        let bottom = rows[k].0 + rows[k].1;
        if top < y { top } else if bottom > y + ROOM { bottom - ROOM } else { y }
    }
}

fn recent_file() -> String { format!("{}/emoji-recent.json", crate::makepal::state_dir()) }
/// the emojis used last, the latest first (two rows of them)
fn recent() -> Vec<String> {
    std::fs::read_to_string(recent_file()).ok().and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok()).unwrap_or_default().into_iter().take(2 * COLS).collect()
}
/// one more used
pub fn used(ch: &str) {
    let mut l = recent();
    l.retain(|x| x != ch);
    l.insert(0, ch.to_string());
    l.truncate(2 * COLS);
    let _ = std::fs::create_dir_all(crate::makepal::state_dir());
    if let Ok(t) = serde_json::to_string(&l) { let _ = std::fs::write(recent_file(), t); }
}

pub struct View<'a> { pub apps: &'a [Entry], pub results: &'a [usize], pub query: &'a str, pub sel: usize, pub hover: Option<usize>, pub grid: &'a Grid, pub y: f32 }

/// the menu; returns each emoji's box (its place in the results) and each tab's (CAT_BASE + which)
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
    let dy = (1.0 - progress) * 14.0 * s;
    launcher::sheet(p, &mut pm, dy, s);
    let pad = launcher::pad();
    let (x0, wide) = (pad, w as f32 / s - 2.0 * pad);
    launcher::field(p, &mut pm, launcher::Kind::Emoji, v.query, v.results.len() - if v.query.trim().is_empty() { v.grid.groups.first().filter(|g| g.0 == RECENT).map_or(0, |g| g.2) } else { 0 }, (x0 * s, dy + pad * s, wide * s), s);

    // the groups' tabs, the one shown lit
    let typing = !v.query.trim().is_empty();
    let ty = pad + FIELD + GAP;
    let seg = wide / v.grid.groups.len().max(1) as f32;
    let now = v.grid.at(v.y);
    for (k, &(g, ..)) in v.grid.groups.iter().enumerate() {
        let x = x0 + k as f32 * seg;
        let (bx, by, bw, bh) = ((x + 2.0) * s, dy + ty * s, (seg - 4.0) * s, TABS * s);
        let on = k == now && !typing;
        if on || v.hover == Some(CAT_BASE + k) { Painter::pill(&mut pm, bx, by, bw, bh, 13.0 * s, if on { softer } else { soft }); }
        let (cx, cy) = (x + seg / 2.0, ty + TABS / 2.0 - 1.0);
        if let Some((_, e)) = GROUPS.get(g) { p.emoji_at(&mut pm, e, cx * s, dy + cy * s, 20.0 * s, text); }
        else { crate::cc::glyph_f(p, &mut pm, "history", cx, dy / s + cy, 22.0, if on { text } else { dim }, s, false); }
        if on { Painter::pill(&mut pm, (cx - 8.0) * s, dy + (ty + TABS - 5.0) * s, 16.0 * s, 2.5 * s, 1.25 * s, accent); }
        hits.push((x, ty, seg, TABS, CAT_BASE + k));
    }

    // the grid, on a layer cut to its room, moved up as far as it's scrolled
    let gy = ty + TABS + GAP;
    let rows = v.grid.rows(typing.then_some(v.results.len()));
    let cw = wide / COLS as f32;
    let y = v.y.clamp(0.0, Grid::end(&rows));
    if let Some(mut layer) = tiny_skia::Pixmap::new(w, h) {
        let mut lm = layer.as_mut();
        for &(ry, rh, row) in &rows {
            let top = gy + ry - y;
            if top + rh < gy { continue; }
            if top > gy + ROOM { break; }
            match row {
                Row::Head(g) => { p.text_k(&mut lm, group_name(g), (x0 + 6.0) * s, dy + (top + rh / 2.0 + 2.0) * s, 12.5 * s, dim, 5); }
                Row::Cells(at, n) => for c in 0..n {
                    let i = at + c;
                    let Some(e) = v.results.get(i).and_then(|&a| v.apps.get(a)) else { continue };
                    let x = x0 + c as f32 * cw;
                    let (cx, cy) = (x + cw / 2.0, top + rh / 2.0);
                    let (sel, hov) = (i == v.sel, v.hover == Some(i));
                    if sel || hov { Painter::pill(&mut lm, (cx - 22.0) * s, dy + (cy - 22.0) * s, 44.0 * s, 44.0 * s, 13.0 * s, if sel { softer } else { soft }); }
                    if let Some((g, _)) = &e.glyph { p.emoji_at(&mut lm, g, cx * s, dy + cy * s, if hov { 30.0 } else { 27.0 } * s, text); }
                    // (only what shows can be pressed)
                    let (v0, v1) = (top.max(gy), (top + rh).min(gy + ROOM));
                    if v1 > v0 + 4.0 { hits.push((x, v0, cw, v1 - v0, i)); }
                }
            }
        }
        crate::draw::blit_clip(&mut pm, &layer, 0.0, dy + gy * s, w as f32, ROOM * s);
    }
    // (nothing to draw them with: said, and what to do)
    if !p.emoji_there() && !v.results.is_empty() {
        for (k, (say, px, w, col)) in [("No emoji font is installed", 15.0, 5, text), ("Install Noto Color Emoji to see them.", 12.5, 0, dim), ("They can still be picked by name.", 12.5, 0, dim)].into_iter().enumerate() {
            let say = p.fit(crate::i18n::tr(say), px * s, w, (wide - 12.0) * s);
            let tw = p.width_k(&say, px * s, w);
            p.text_k(&mut pm, &say, (x0 + wide / 2.0) * s - tw / 2.0, dy + (gy + ROOM / 2.0 + k as f32 * 22.0) * s, px * s, col, w);
        }
    }
    if v.results.is_empty() { p.text(&mut pm, "Nothing matches that", (x0 + 6.0) * s, dy + (gy + 20.0) * s, 13.5 * s, dim, false); }
    // (how far down it is, at the edge)
    let end = Grid::end(&rows);
    if end > 0.0 {
        let bar = (ROOM * ROOM / (ROOM + end)).max(28.0);
        Painter::pill(&mut pm, (x0 + wide + (pad - 3.0) / 2.0) * s, dy + (gy + (ROOM - bar) * y / end) * s, 3.0 * s, bar * s, 1.5 * s, hair);
    }

    // the strip: the one pointed at, else the chosen one
    let fy = gy + ROOM;
    Painter::pill(&mut pm, x0 * s, dy + (fy + 5.0) * s, wide * s, s.max(1.0), 0.0, hair);
    let say = v.hover.filter(|&i| i < CAT_BASE).unwrap_or(v.sel);
    let hint = crate::i18n::tr(crate::launcher::enter_says()).to_string();
    let hw = p.width(&hint, 12.0 * s) / s;
    let mid = fy + 5.0 + (FOOT - 5.0) / 2.0 + 4.0;
    if let Some(e) = v.results.get(say).and_then(|&a| v.apps.get(a)) {
        if let Some((g, _)) = &e.glyph { p.emoji_at(&mut pm, g, (x0 + 22.0) * s, dy + mid * s, 34.0 * s, text); }
        let room = wide - 56.0 - hw - 18.0;
        let mut name: String = e.name.clone();
        if let Some(c) = name.get(..1) { name = c.to_uppercase() + &name[1..]; }
        let name = p.fit(&name, 14.0 * s, 5, room * s);
        p.text_k(&mut pm, &name, (x0 + 50.0) * s, dy + (mid - 8.5) * s, 14.0 * s, text, 5);
        // (what else finds it)
        let words = p.fit(e.keywords.trim(), 12.0 * s, 0, room * s);
        p.text(&mut pm, &words, (x0 + 50.0) * s, dy + (mid + 9.5) * s, 12.0 * s, dim, false);
        p.text(&mut pm, &hint, (x0 + wide - hw - 6.0) * s, dy + mid * s, 12.0 * s, dim, false);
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

    fn some() -> Vec<Entry> {
        // (13 smileys, 3 people, 11 flags)
        [(0, 13), (1, 3), (8, 11)].iter().flat_map(|&(g, n)| (0..n).map(move |i| Entry { id: String::new(), name: format!("e{g}-{i}"), sub: String::new(), keywords: String::new(), icon: String::new(),
            glyph: Some((format!("{g}{i}"), 2)), act: launcher::Do::Nothing, cats: g.to_string() })).collect()
    }

    #[test]
    fn groups_and_steps() {
        let apps = some();
        // (the ones used last: a group of their own, first; ones not in the list left out)
        let (g, order) = Grid::with(&apps, &["82".into(), "gone".into(), "00".into()]);
        assert_eq!((g.groups[0], &order[..2]), ((RECENT, 0, 2), &[18usize, 0][..]));
        let (g, order) = Grid::with(&apps, &[]);
        assert_eq!(order.len(), 27);
        assert_eq!(g.groups, vec![(0, 0, 13), (1, 13, 3), (8, 16, 11)]);
        let rows = g.rows(None);
        // (three names, 2 + 1 + 2 rows)
        assert_eq!(rows.iter().filter(|r| matches!(r.2, Row::Head(_))).count(), 3);
        assert_eq!(rows.len(), 8);
        // (down over a name into the next group, kept on its row's end; and back)
        assert_eq!(Grid::step(&rows, 2, 1), 12);
        assert_eq!(Grid::step(&rows, 12, 1), 15);
        assert_eq!(Grid::step(&rows, 15, 1), 18);
        assert_eq!(Grid::step(&rows, 18, 1), 26);
        assert_eq!(Grid::step(&rows, 26, 1), 26);
        assert_eq!(Grid::step(&rows, 13, -1), 10);
        assert_eq!(Grid::step(&rows, 0, -1), 0);
        // (a tab goes to its name, and that group is then the one shown)
        for k in 0..3 { assert_eq!(g.at(g.top_of(k)), k); assert_eq!(g.of(g.groups[k].1), k); }
        // (typed: one list)
        assert_eq!(g.rows(Some(12)).len(), 2);
    }

    #[test]
    fn the_chosen_one_shows() {
        let apps = some();
        let (g, order) = Grid::with(&apps, &[]);
        let rows = g.rows(None);
        let mut y = 0.0;
        for i in 0..order.len() {
            y = Grid::show(&rows, i, y);
            let r = rows.iter().find(|r| matches!(r.2, Row::Cells(a, n) if i >= a && i < a + n)).unwrap();
            assert!(r.0 >= y - 0.01 && r.0 + r.1 <= y + ROOM + 0.01, "{i} at {y}");
        }
        assert!(y <= Grid::end(&rows) + 0.01);
    }
}
