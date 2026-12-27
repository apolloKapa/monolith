//! The start menu (Desktop mode's app search, hub/SearchPage.qml with your settings): the search
//! field across the top, a rail on the left (your picture; files, wallpaper, widgets, settings,
//! power), your favourites in a grid beside it (search.favPlace "left", search.favSideColumns),
//! then every app in a grid (search.grid, search.gridColumns) by how often you start them
//! (the shell's launch counts) and then by name. Typing turns the grid into a list of results.

use tiny_skia::{PixmapMut, Transform};

use crate::draw::Painter;
use crate::glyphs::icon;
use crate::launcher::Entry;

/// the margin: 11.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
pub fn pad() -> f32 { crate::draw::pad_in(16.0, 2000.0, 2000.0, 11.0) }
const FIELD_H: f32 = 45.0;
const RAIL: f32 = 56.0;
const FAV_CELL: f32 = 88.0;
pub const GRID_ROW: f32 = 92.0;
pub const LIST_ROW: f32 = 52.0;
/// rail buttons in the rows' index (past every app)
pub const RAIL_BASE: usize = 1_000_000;
pub const RAIL_BUTTONS: [(&str, &str); 5] = [("folder_open", "Files"), ("wallpaper", "Wallpaper"), ("widgets", "Widgets"), ("settings", "Settings"), ("power_settings_new", "Power")];
pub const AVATAR: usize = RAIL_BASE + 10;
/// a favourite in the rows' index: this plus its app's
pub const FAV_BASE: usize = 2_000_000;

/// the settings it follows
pub struct Start {
    pub width: f32,
    pub height: f32,
    pub cols: usize,
    pub fav_cols: usize,
    /// your favourites and the grid's apps (indexes into the apps)
    pub favs: Vec<usize>,
    pub grid: Vec<usize>,
    /// the apps hidden from it (their ids)
    pub hidden: Vec<String>,
}

fn settings() -> serde_json::Value {
    (*crate::settings::current()).clone()
}

/// Desktop mode is on (the start menu takes the app search's place)
pub fn wanted() -> bool { crate::prefs::desk_on(&settings()) }

impl Start {
    pub fn new(apps: &[Entry]) -> Start {
        let v = settings();
        let se = &v["search"];
        let hidden: Vec<String> = se["hidden"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(|s| s.trim_end_matches(".desktop").to_string())).collect();
        // (the counts as the launcher keeps them (5 or 5.0: read as none (#470)), and only with
        // Usage ranking on, as the launcher (#471))
        let ranked = se["ranking"].as_bool() != Some(false);
        let uses = |e: &Entry| if ranked { v["launches"][e.id.replace('.', "_")].as_f64().unwrap_or(0.0) as i64 } else { 0 };
        let mut grid: Vec<usize> = (0..apps.len()).filter(|&i| !hidden.contains(&apps[i].id)).collect();
        grid.sort_by(|&a, &b| uses(&apps[b]).cmp(&uses(&apps[a])).then_with(|| apps[a].name.to_lowercase().cmp(&apps[b].name.to_lowercase())));
        // (none with Favourite apps off, as in the launcher; the list kept (#467))
        let favs = if se["showFavorites"].as_bool() == Some(false) { Vec::new() } else { se["favorites"].as_array().into_iter().flatten().filter_map(|x| x.as_str())
            .filter_map(|id| apps.iter().position(|e| e.id == id || e.id == id.trim_end_matches(".desktop")))
            .filter(|&i| !hidden.contains(&apps[i].id)).collect() };
        let fav_side = matches!(se["favPlace"].as_str(), Some("left") | Some("right"));
        let width = se["width"].as_f64().unwrap_or(640.0) as f32 + RAIL;
        // (as many favourites' columns as leave the list 240 px)
        let fav_fit = (((width - RAIL - 8.0 - 240.0) / FAV_CELL).floor() as usize).max(1);
        Start {
            width,
            height: se["height"].as_f64().unwrap_or(0.0).max(7.0 * 44.0 + 8.0) as f32,
            cols: se["gridColumns"].as_u64().unwrap_or(6).clamp(2, 12) as usize,
            fav_cols: if fav_side { se["favSideColumns"].as_u64().unwrap_or(2).clamp(1, 8) as usize } else { 4 }.min(fav_fit),
            favs,
            grid,
            hidden,
        }
    }
    /// what's typed found: the hidden apps left out, as they are from the grid. The search went
    /// through every app, and one hidden came back as soon as something was typed (#465)
    pub fn hide_from(&self, apps: &[Entry], results: &mut Vec<usize>) {
        results.retain(|&i| apps.get(i).is_none_or(|e| e.id.is_empty() || !self.hidden.contains(&e.id)));
    }
    /// the grid's choice moved by the arrows (`dx` columns, `dy` rows), kept on it (#466)
    pub fn grid_move(&self, sel: usize, dx: i32, dy: i32) -> usize {
        let n = self.grid.len();
        if n == 0 { return 0; }
        let sel = sel.min(n - 1) as i64;
        let to = sel + dx as i64 + dy as i64 * self.cols as i64;
        // (up past the first row, down past the last: where it is)
        if dy != 0 && !(0..n as i64).contains(&to) { return sel as usize; }
        to.clamp(0, n as i64 - 1) as usize
    }
    /// the grid's first row shown so that the choice is in view
    pub fn grid_top(&self, sel: usize, top: usize) -> usize {
        let row = sel / self.cols.max(1);
        let rows = ((self.height / GRID_ROW).floor() as usize).max(1);
        if row < top { row } else if row >= top + rows { row + 1 - rows } else { top }
    }
    /// the panel's size (logical)
    pub fn size(&self) -> (u32, u32) { ((self.width + 2.0 * pad()).round() as u32, (pad() + 1.0 + FIELD_H + 8.0 + self.height + pad() + 2.0).round() as u32) }
    /// the favourites' column: none without favourites, and never so wide the list beside it has no
    /// room (with none, four columns of room were kept, and results were cut to a few letters: #468)
    fn fav_w(&self) -> f32 {
        if self.favs.is_empty() { return 0.0; }
        self.fav_cols as f32 * FAV_CELL
    }
    fn page_y(&self) -> f32 { pad() + 1.0 + FIELD_H + 8.0 }
    /// the grid's rows in view
    pub fn rows_shown(&self) -> usize { (self.height / GRID_ROW).ceil() as usize }
    pub fn grid_rows(&self) -> usize { self.grid.len().div_ceil(self.cols) }
    pub fn list_rows(&self) -> usize { (self.height / LIST_ROW).floor() as usize }
    /// the favourites' column (logical x, y, w, h in the menu) and how far it can scroll: more
    /// favourites than fit scroll on their own, the apps beside them stay
    pub fn fav_room(&self) -> ((f32, f32, f32, f32), f32) {
        let rows = self.favs.len().div_ceil(self.fav_cols.max(1));
        let more = if rows == 0 { 0.0 } else { (rows as f32 * (84.0 + 4.0) - 4.0 - self.height).max(0.0) };
        ((pad() + RAIL, self.page_y(), self.fav_w(), self.height), more)
    }
}

pub struct View<'a> {
    pub st: &'a Start,
    pub apps: &'a [Entry],
    pub results: &'a [usize],
    pub query: &'a str,
    pub sel: usize,
    pub top: usize,
    /// the first row as drawn: `top` gliding (a fraction: part of a row scrolled away)
    pub top_f: f32,
    pub hover: Option<usize>,
    pub avatar: Option<&'a tiny_skia::Pixmap>,
    /// the favourites scrolled down this far (logical px, gliding)
    pub fav_y: f32,
    /// the arrows have moved the grid's choice (shown then)
    pub keyed: bool,
}

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// an app as a tile: its icon over its name
#[allow(clippy::too_many_arguments)]
fn tile(p: &mut Painter, icons: &mut crate::icons::Icons, pm: &mut PixmapMut, e: &Entry, x: f32, y: f32, w: f32, h: f32, s: f32, hov: bool, clip: (f32, f32)) {
    if y + h < clip.0 || y > clip.1 { return; }
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    if hov { Painter::pill(pm, x * s, y * s, w * s, h * s, 10.0 * s, high); }
    let iy = y + (h - 60.0) / 2.0;
    let isz = (40.0 * s).round() as u32;
    let ic = (!e.icon.is_empty()).then(|| icons.get(&e.icon, isz).cloned()).flatten().or_else(|| icons.get("application-x-executable", isz).cloned());
    if let Some(ic) = ic {
        crate::draw::blit_over(pm, &ic, ((x + (w - 40.0) / 2.0) * s).round() as i32, (iy * s).round() as i32, None);
    }
    let room = (w - 8.0) * s;
    let mut name = e.name.clone();
    if p.width(&name, 11.0 * s) > room {
        while p.width(&format!("{name}…"), 11.0 * s) > room && name.chars().count() > 1 { name.pop(); }
        name = format!("{name}…");
    }
    let tw = p.width(&name, 11.0 * s);
    p.text(pm, &name, (x * s) + (w * s - tw) / 2.0, (iy + 40.0 + 6.0 + 7.5) * s, 11.0 * s, p.colors.text, false);
}

/// the menu at `progress`; returns what's where (logical x, y, w, h; an app's index, or a rail button)
pub fn paint(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let st = v.st;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let dy = (1.0 - progress) * 14.0;
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let card = p.colors.card();
    // the panel: as the launcher's, the card with the style's edge and its finish (Liquid Glass's
    // frosted pane, the lava, the waves); it was a flat card with a fixed accent edge, the desktop
    // sharp through it whatever the style
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { p.colors.hair } };
    crate::cc::edged(&mut pm, 0.0, dy, wf, hf - dy, 16.0, s, card, edge);
    let (px, py, pw, ph) = (s, dy * s + s, wf * s - 2.0 * s, (hf - dy) * s - 2.0 * s);
    crate::finish::panel(&mut pm, px, py, pw, ph, 15.0 * s, s, accent);
    crate::finish::glass_pane(&mut pm, px, py, pw, ph, 15.0 * s);
    crate::finish::lava(&mut pm, px, py, pw, ph, accent, crate::draw::clock_s());
    crate::finish::waves(&mut pm, px, py, pw, ph, accent, crate::draw::clock_s(), 0.8);
    let mut out = Vec::new();
    // the search field
    let (fx, fy, fw) = (pad(), dy + pad() + 1.0, wf - 2.0 * pad());
    Painter::pill(&mut pm, fx * s, fy * s, fw * s, FIELD_H * s, 10.0 * s, high);
    let mid = fy + FIELD_H / 2.0;
    p.text(&mut pm, &icon("search").to_string(), (fx + 14.0) * s, mid * s, 20.0 * s, accent, true);
    let tx = fx + 14.0 + 20.0 + 12.0;
    // (what's typed arrives letter by letter, the caret gliding after it: typed.rs)
    let tid = crate::draw::mid("typed-start", 0);
    let shown = crate::typed::fit_end(p, v.query, 16.0 * s, (fx + fw - 16.0 - tx) * s);
    let end = p.typed(&mut pm, tid, &shown, tx * s, mid * s, 16.0 * s, text, 0);
    let ha = crate::typed::hint(tid, v.query.is_empty());
    if ha > 0.01 { p.text(&mut pm, "Search apps   ·   > run   ·   : emoji   ·   / files", tx * s, mid * s, 16.0 * s, crate::typed::faded(sub, ha), false); }
    Painter::pill(&mut pm, end, (mid - 10.0) * s, 2.0 * s, 20.0 * s, s, text);
    // the rail: your picture at the top, the buttons at the bottom, a line beside
    let (py, ph) = (dy + st.page_y(), st.height);
    let px0 = pad();
    let track = alpha(text, 0.14);
    Painter::pill(&mut pm, (px0 + RAIL - 8.0 + 3.0) * s, py * s, s, ph * s, 0.0, track);
    let (ax, ay) = (px0 + 2.0 + 3.0, py + 2.0 + 3.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, tiny_skia::PathBuilder::from_circle((ax + 17.0) * s, (ay + 17.0) * s, 17.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = 34.0 * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => {
            Painter::pill(&mut pm, ax * s, ay * s, 34.0 * s, 34.0 * s, 17.0 * s, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
            p.text(&mut pm, &icon("person").to_string(), (ax + 7.0) * s, (ay + 17.0) * s, 20.0 * s, text, true);
        }
    }
    out.push((px0 + 2.0, py + 2.0, 40.0, 40.0, AVATAR));
    let n = RAIL_BUTTONS.len() as f32;
    let mut by = py + ph - (n * 40.0 + (n - 1.0) * 4.0);
    for (k, (ic, _)) in RAIL_BUTTONS.iter().enumerate() {
        let id = RAIL_BASE + k;
        if v.hover == Some(id) { Painter::pill(&mut pm, px0 * s, by * s, 44.0 * s, 40.0 * s, 10.0 * s, high); }
        p.text(&mut pm, &icon(ic).to_string(), (px0 + 12.0) * s, (by + 20.0) * s, 20.0 * s, text, true);
        out.push((px0, by, 44.0, 40.0, id));
        by += 44.0;
    }
    // your favourites
    let fx0 = px0 + RAIL;
    let clip = (py, py + ph);
    // (the shell's favourites are 84 apart: its grid is a little narrower than their room)
    let cw = (st.fav_w() - 16.0) / st.fav_cols as f32;
    // (on a layer cut to the page, moved up by how far they're scrolled)
    let fy = v.fav_y.clamp(0.0, st.fav_room().1);
    if let Some(mut layer) = crate::draw::scratch((st.fav_w() * s).ceil().max(1.0) as u32, (ph * s).ceil().max(1.0) as u32) {
        let mut lm = layer.as_mut();
        for (k, &i) in st.favs.iter().enumerate() {
            let (c, r) = (k % st.fav_cols, k / st.fav_cols);
            let (x, y) = (c as f32 * cw, r as f32 * (84.0 + 4.0) - fy);
            if y > ph { break; }
            if y + 84.0 < 0.0 { continue; }
            tile(p, icons, &mut lm, &v.apps[i], x, y, cw, 84.0, s, v.hover == Some(FAV_BASE + i), (0.0, ph));
            // (only what shows can be pressed)
            let (v0, v1) = (y.max(0.0), (y + 84.0).min(ph));
            if v1 > v0 + 4.0 { out.push((fx0 + x, py + v0, cw, v1 - v0, FAV_BASE + i)); }
        }
        crate::draw::blit_over(&mut pm, &layer, (fx0 * s).round() as i32, (py * s).round() as i32, None);
    }
    let _ = clip;
    if st.fav_w() > 0.0 { Painter::pill(&mut pm, (fx0 + st.fav_w() - 4.0) * s, py * s, s, ph * s, 0.0, track); }
    // every app (a grid), or what matches what's typed (a list)
    let gx = px0 + RAIL + st.fav_w() + if st.fav_w() > 0.0 { 8.0 } else { 0.0 };
    let gw = wf - pad() - gx;
    // (the grid and list cut at the page's edges)
    // (scrolled by pixels and gliding: rows start part-way, the layer below cuts them)
    let mut page = Vec::new();
    let top_i = v.top_f.max(0.0).floor() as usize;
    let frac = v.top_f.max(0.0) - top_i as f32;
    if v.query.is_empty() {
        let cell = gw / st.cols as f32;
        for (k, &i) in st.grid.iter().enumerate().skip(top_i * st.cols) {
            let (c, r) = (k % st.cols, k / st.cols - top_i);
            let (x, y) = (gx + c as f32 * cell, py + (r as f32 - frac) * GRID_ROW);
            if y > clip.1 { break; }
            page.push((x, y, cell - 4.0, 88.0, i));
        }
    } else {
        for (k, &i) in v.results.iter().enumerate().skip(top_i).take(st.list_rows() + 1) {
            let y = py + (k as f32 - top_i as f32 - frac) * LIST_ROW;
            page.push((gx, y, gw, LIST_ROW, i));
        }
    }
    // (drawn into a layer cut to the page, so a half row at the bottom is cut cleanly)
    let (pw, phh) = (pm.width(), pm.height());
    if let Some(mut layer) = crate::draw::scratch(pw, phh) {
        let mut lm = layer.as_mut();
        for (k, &(x, y, tw, th, i)) in page.iter().enumerate() {
            if v.query.is_empty() {
                tile(p, icons, &mut lm, &v.apps[i], x, y, tw, th, s, v.hover == Some(i) || (v.keyed && st.grid.get(v.sel) == Some(&i)), clip);
            } else {
                let at = top_i + k;
                if at != v.sel && v.hover == Some(i) { Painter::pill(&mut lm, x * s, y * s, tw * s, th * s, 10.0 * s, high); }
                let e = &v.apps[i];
                let rm = y + th / 2.0;
                let isz = (34.0 * s).round() as u32;
                if let Some((g, gk)) = &e.glyph {
                    p.text_k(&mut lm, &g.chars().take(1).collect::<String>(), (x + 14.0) * s, rm * s, 22.0 * s, text, *gk);
                } else if let Some(ic) = (!e.icon.is_empty()).then(|| icons.get(&e.icon, isz).cloned()).flatten().or_else(|| icons.get("application-x-executable", isz).cloned()) {
                    crate::draw::blit_over(&mut lm, &ic, ((x + 9.0) * s) as i32, ((rm - 17.0) * s) as i32, None);
                }
                let room = (tw - 70.0) * s;
                let cut = |p: &mut Painter, t: &str, px: f32| { let mut t = t.to_string(); while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); } t };
                if e.sub.is_empty() { let nm = cut(p, &e.name, 13.0 * s); p.text(&mut lm, &nm, (x + 56.0) * s, rm * s, 13.0 * s, text, false); }
                else {
                    let nm = cut(p, &e.name, 13.0 * s);
                    p.text(&mut lm, &nm, (x + 56.0) * s, (rm - 8.0) * s, 13.0 * s, text, false);
                    let sb = cut(p, &e.sub, 11.0 * s);
                    p.text(&mut lm, &sb, (x + 56.0) * s, (rm + 9.0) * s, 11.0 * s, sub, false);
                }
            }
        }
        if v.query.trim().is_empty() && page.is_empty() { p.text(&mut lm, "No apps", gx * s, (py + 20.0) * s, 13.0 * s, sub, false); }
        if !v.query.is_empty() && page.is_empty() { p.text(&mut lm, "Nothing matches that", (gx + 14.0) * s, (py + 24.0) * s, 13.0 * s, sub, false); }
        // (they go their ways as you type: rowsway.rs)
        let kind = if v.query.is_empty() { "tile" } else { "row" };
        let mut items: Vec<crate::rowsway::Item> = page.iter().map(|&(x, y, w, h, i)| crate::rowsway::Item { key: crate::rowsway::entry(kind, &v.apps[i]), x: x * s, y: y * s, w: w * s, h: h * s }).collect();
        if page.is_empty() { items.push(crate::rowsway::Item { key: 1, x: gx * s, y: py * s, w: gw * s, h: 48.0 * s }); }
        let of: &[usize] = if v.query.is_empty() { &st.grid } else { v.results };
        if !v.query.is_empty() && !page.is_empty() { crate::launcher::chosen_in(&mut pm, (gx * s, py * s, gw * s, ph * s), LIST_ROW * s, LIST_ROW * s, 10.0 * s, v.sel, v.top_f, p.colors.m("secondary_container", (79, 79, 79), 1.0)); }
        crate::rowsway::lay(&mut layer, &items, of.iter().filter_map(|i| v.apps.get(*i)).map(|e| crate::rowsway::entry(kind, e)));
        // (cut to the page: a plain copy of that part, not a masked draw of the whole layer)
        let clip = ((gx * s).round() as i32, (py * s).round() as i32, ((gx + gw) * s).round() as i32, ((py + ph) * s).round() as i32);
        crate::draw::blit_over(&mut pm, &layer, 0, 0, Some(clip));
    }
    // (only what shows can be pressed: a row cut at the page's edges, its part inside)
    for r in page {
        let (y0, y1) = (r.1.max(py), (r.1 + r.3).min(py + ph));
        if y1 > y0 + 4.0 { out.push((r.0, y0, r.2, y1 - y0, r.4)); }
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    out
}

