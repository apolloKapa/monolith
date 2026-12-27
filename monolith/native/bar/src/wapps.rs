//! The Apps widget: the apps you choose, each a tile with its icon, laid out in a pattern (its
//! look: a grid, staggered columns, a honeycomb, a circle, a diamond, a pyramid, a wave, a
//! zigzag). Tiles are squircles (continuous corners, their own Corner smoothing), plain rounded
//! squares, circles, hexagons or nothing at all. A click starts the app (main.rs: BASE + its place).
//! Its apps are opts.apps ({id, name, icon}, the dock's pinned apps' own form); unset, the dock's.

use crate::draw::Painter;
use crate::faces::{alpha, opt_col, opt_num, opt_on, opt_str, plate, rgb, Buttons, Now};
use serde_json::Value;
use tiny_skia::{Color, Pixmap, PixmapMut};

/// app n's button: BASE + n
pub const BASE: u8 = 100;
/// the most a widget shows (buttons go up to 255)
pub const MAX: usize = 120;

/// its looks (the patterns), in the order they're offered
pub const PATTERNS: &[(&str, &str)] = &[("grid", "Grid"), ("staggered", "Staggered"), ("honeycomb", "Honeycomb"), ("circle", "Circle"),
    ("diamond", "Diamond"), ("pyramid", "Pyramid"), ("wave", "Wave"), ("zigzag", "Zigzag")];

#[derive(Clone, Debug, PartialEq)]
pub struct App { pub id: String, pub name: String, pub icon: String }

fn app_of(v: &Value) -> Option<App> {
    if let Some(id) = v.as_str() { return (!id.is_empty()).then(|| App { id: id.into(), name: id.trim_end_matches(".desktop").into(), icon: id.trim_end_matches(".desktop").into() }); }
    let id = v["id"].as_str().filter(|s| !s.is_empty())?.to_string();
    let name = v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
    let icon = v["icon"].as_str().filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
    Some(App { id, name, icon })
}
/// the dock's pinned apps (its own list, else the one a new install has)
pub fn dock_apps() -> Vec<Value> { crate::settings::get("dock.pinned").as_array().cloned().unwrap_or_else(crate::default_pinned) }
/// the apps a widget shows: its own list (even an empty one), else the dock's
pub fn chosen(o: &Value) -> Vec<App> {
    let list = if o["apps"].is_array() { o["apps"].as_array().cloned().unwrap_or_default() } else { dock_apps() };
    list.iter().filter_map(app_of).take(MAX).collect()
}
/// the same as kept (for the editor to change), all of it: cut at MAX here, an edit saved the
/// list cut and the apps past it were gone (#632)
pub fn chosen_raw(o: &Value) -> Vec<Value> {
    let list = if o["apps"].is_array() { o["apps"].as_array().cloned().unwrap_or_default() } else { dock_apps() };
    list.into_iter().filter(|v| app_of(v).is_some()).collect()
}

/// the apps each widget drew, by its settings: a click starts the one drawn on the tile. Taken
/// from the list again at the click, the dock's (only apps installed) could have changed since,
/// and the tile started the app after it (#629)
static DRAWN: std::sync::Mutex<Vec<(String, Vec<App>)>> = std::sync::Mutex::new(Vec::new());
/// the tiles' shape each widget drew, by its settings: (shape, corner, smoothing), for `hit`
static SHAPES: std::sync::Mutex<Vec<(String, (String, f32, f32))>> = std::sync::Mutex::new(Vec::new());

/// a point (logical) on tile button `b` of a widget with these settings, by the tile's own shape:
/// a hexagon's tips past the square answered nothing, a circle's empty corners started its app
/// (#626)
pub fn hit(o: &Value, b: &(f32, f32, f32, f32, u8), x: f32, y: f32) -> bool {
    if b.4 < BASE { return true; }
    let key = o.to_string();
    let Some((shape, rk, sm)) = SHAPES.lock().ok().and_then(|l| l.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())) else { return true };
    if shape == "none" { return true; }
    let t = b.2;
    let r = t * rk;
    let corner = if shape == "squircle" { crate::draw::smooth_corner(r, t / 2.0, sm) } else { (r, 2.0) };
    tile_sdf(x - (b.0 + b.2 / 2.0), y - (b.1 + b.3 / 2.0), t, &shape, r, corner) <= 0.5
}

/// the corner slider's share of a tile as drawn: a hexagon's corners go to a fifth of it, so the
/// slider's 0 to 50 % is spread over that (from 20 up all were the same) (#627)
fn corner_k(shape: &str, pct: f32) -> f32 {
    let k = (pct / 100.0).clamp(0.0, 0.5);
    if shape == "hexagon" { k / 0.5 * 0.2 } else { k }
}

/// tile `k` of a widget with these settings clicked: its app started, on a thread (finding it reads
/// every app's file: the shell waited for that (#633)), said so when it can't be (#630)
pub fn press(o: &Value, k: usize) {
    let key = o.to_string();
    let drawn = DRAWN.lock().ok().and_then(|d| d.iter().find(|(o, _)| *o == key).and_then(|(_, l)| l.get(k).cloned()));
    let Some(app) = drawn.or_else(|| chosen(o).get(k).cloned()) else { return };
    std::thread::spawn(move || {
        // (its id as the launcher has them, without ".desktop": with it, it never matched)
        let id = app.id.trim_end_matches(".desktop");
        if !crate::launcher::start(id) {
            let mut c = std::process::Command::new("notify-send");
            c.args(["-a", "Monolith", &crate::i18n::trf("Couldn't start {}", &[&app.name]), &crate::i18n::trf("No installed app is called {}", &[&id])]);
            crate::reap::bg(c.spawn());
        }
    });
}

/// where each tile's middle is, in tiles (a tile 1 across; `p` from one tile to the next), and
/// how far a tile reaches from its middle (across, down)
fn place(pattern: &str, n: usize, cols: usize, p: f32) -> Vec<(f32, f32)> {
    let c = cols.max(1);
    let h3 = 3f32.sqrt() / 2.0;
    match pattern {
        "staggered" => (0..n).map(|i| ((i % c) as f32 * p, (i / c) as f32 * p + if (i % c) % 2 == 1 { p / 2.0 } else { 0.0 })).collect(),
        // (rows of hexagons, every other one half a tile across: they nest)
        "honeycomb" => (0..n).map(|i| { let (r, k) = (i / c, i % c); (k as f32 * p + if r % 2 == 1 { p / 2.0 } else { 0.0 }, r as f32 * p * h3) }).collect(),
        "circle" => {
            if n <= 1 { return vec![(0.0, 0.0); n]; }
            // (round a circle, the first at the top, each a tile and its gap from the next, across or
            // down: square tiles a tile apart on the slant still overlapped at their corners (#625))
            let at = |rad: f32| -> Vec<(f32, f32)> { (0..n).map(|i| { let a = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2; (rad * a.cos(), rad * a.sin()) }).collect() };
            let rad = (p / (2.0 * (std::f32::consts::PI / n as f32).sin())).max(p / 2.0);
            let pts = at(rad);
            let mut near = f32::MAX;
            for a in 0..n { for b in a + 1..n { near = near.min((pts[a].0 - pts[b].0).abs().max((pts[a].1 - pts[b].1).abs())); } }
            if near < p * 0.999 && near > 0.0 { at(rad * p / near) } else { pts }
        }
        "diamond" | "pyramid" => {
            // (rows growing by one, the diamond's shrinking again past its widest; each row centred)
            let mut rows = Vec::new();
            if pattern == "pyramid" { let (mut k, mut left) = (1, n); while left > 0 { rows.push(k.min(left)); left -= k.min(left); k += 1; } }
            else {
                // (the smallest whole diamond holding them all (rows 1, 2 .. k .. 2, 1, or with two
                // widest rows), then the spare ones taken off the bottom: it still narrows to a
                // point at the top and comes back in under its widest row)
                let shape = |rr: usize| -> Vec<usize> { (0..rr).map(|r| (r + 1).min(rr - r)).collect() };
                let mut rr = 1; while shape(rr).iter().sum::<usize>() < n { rr += 1; }
                rows = shape(rr);
                let mut spare = rows.iter().sum::<usize>() - n;
                while spare > 0 { let last = rows.len() - 1; let take = spare.min(rows[last]); rows[last] -= take; spare -= take; if rows[last] == 0 { rows.pop(); } }
            }
            let mut out = Vec::new();
            for (r, &k) in rows.iter().enumerate() { for j in 0..k { out.push(((j as f32 - (k as f32 - 1.0) / 2.0) * p, r as f32 * p * 0.92)); } }
            out
        }
        "wave" => (0..n).map(|i| { let (r, k) = (i / c, i % c); (k as f32 * p, r as f32 * p * 1.9 + (k as f32 * 0.9).sin() * p * 0.42) }).collect(),
        "zigzag" => (0..n).map(|i| { let (r, k) = (i / c, i % c); (k as f32 * p * 0.62, r as f32 * p * 2.15 + if k % 2 == 1 { p } else { 0.0 }) }).collect(),
        _ => (0..n).map(|i| ((i % c) as f32 * p, (i / c) as f32 * p)).collect(),
    }
}
fn has_cols(pattern: &str) -> bool { !matches!(pattern, "circle" | "diamond" | "pyramid") }

/// the tiles laid out in a box (px): each one's middle, and the tile's size
#[allow(clippy::too_many_arguments)]
pub fn layout(pattern: &str, n: usize, cols: usize, gap: f32, label: f32, hex: bool, w: f32, h: f32, max_t: f32) -> (Vec<(f32, f32)>, f32) {
    if n == 0 || w <= 1.0 || h <= 1.0 { return (Vec::new(), 0.0); }
    let p = 1.0 + gap;
    // (how far a tile reaches: a hexagon is taller than wide; a name hangs under it)
    let (ex, ey_up, ey_dn) = (0.5, if hex { 0.5774 } else { 0.5 }, if hex { 0.5774 } else { 0.5 } + label);
    // (names under the tiles: rows further apart)
    let row_k = (p + label) / p;
    let try_cols = |c: usize| {
        let pts: Vec<(f32, f32)> = place(pattern, n, c, p).into_iter().map(|(x, y)| (x, y * row_k)).collect();
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, y) in &pts { x0 = x0.min(x - ex); x1 = x1.max(x + ex); y0 = y0.min(y - ey_up); y1 = y1.max(y + ey_dn); }
        let t = (w / (x1 - x0)).min(h / (y1 - y0)).min(max_t);
        (pts, t, (x0, x1, y0, y1))
    };
    // (columns: as set, else as many as make the tiles biggest in this box)
    let best = if cols > 0 || !has_cols(pattern) { try_cols(cols.max(1).min(n)) }
        else { (1..=n).map(try_cols).fold(None::<(Vec<(f32, f32)>, f32, (f32, f32, f32, f32))>, |b, x| match b { Some(b) if b.1 >= x.1 - 0.01 => Some(b), _ => Some(x) }).unwrap() };
    let (pts, t, (x0, x1, y0, y1)) = best;
    // (in the middle of the box)
    let (ox, oy) = ((w - (x1 - x0) * t) / 2.0 - x0 * t, (h - (y1 - y0) * t) / 2.0 - y0 * t);
    (pts.into_iter().map(|(x, y)| (ox + x * t, oy + y * t)).collect(), t)
}

/// how far (x, y) is outside a tile in the middle (0, 0), `t` across (under 0: inside)
fn tile_sdf(x: f32, y: f32, t: f32, shape: &str, r: f32, (e, n): (f32, f32)) -> f32 {
    let half = t / 2.0;
    match shape {
        "circle" => (x * x + y * y).sqrt() - half,
        "hexagon" => {
            // (pointy top, as wide as the tile (its flat sides left and right), corners softened
            // by `r`: a hexagon's distance (Inigo Quilez's), across and down swapped)
            let rr = r.min(half * 0.4);
            let a = half - rr;
            let k = (-0.866_025_4f32, 0.5f32, 0.577_350_3f32);
            let (mut px, mut py) = (y.abs(), x.abs());
            let d = 2.0 * (k.0 * px + k.1 * py).min(0.0);
            px -= d * k.0; py -= d * k.1;
            px -= px.clamp(-k.2 * a, k.2 * a);
            py -= a;
            (px * px + py * py).sqrt() * py.signum() - rr
        }
        _ => {
            // (a squircle: a superellipse corner reaching further along each side; n 2 a circle's)
            if n > 2.05 {
                let (qx, qy) = (x.abs() - (half - e), y.abs() - (half - e));
                let (ox, oy) = (qx.max(0.0) / e, qy.max(0.0) / e);
                return (ox.powf(n) + oy.powf(n)).powf(1.0 / n) * e + qx.max(qy).min(0.0) - e;
            }
            let (qx, qy) = (x.abs() - (half - r), y.abs() - (half - r));
            (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
        }
    }
}

/// a tile filled, and its edge `bw` thick inside it (px)
#[allow(clippy::too_many_arguments)]
fn tile(pm: &mut PixmapMut, cx: f32, cy: f32, t: f32, shape: &str, r: f32, sm: f32, fill: Color, edge: Option<(Color, f32)>) {
    let corner = if shape == "squircle" { crate::draw::smooth_corner(r, t / 2.0, sm) } else { (r, 2.0) };
    let reach = t / 2.0 * if shape == "hexagon" { 1.16 } else { 1.0 } + 1.0;
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = (((cx - reach).floor() as i32).max(0), ((cx + reach).ceil() as i32).min(cw));
    let (y0, y1) = (((cy - reach).floor() as i32).max(0), ((cy + reach).ceil() as i32).min(ch));
    let f = fill.premultiply().to_color_u8();
    let ec = edge.map(|(c, w)| (c.premultiply().to_color_u8(), w));
    let data = pm.data_mut();
    let put = |d: &mut [u8], c: &tiny_skia::PremultipliedColorU8, cov: f32| {
        let k = (cov.clamp(0.0, 1.0) * 255.0) as u32;
        if k == 0 { return; }
        let src = [c.red(), c.green(), c.blue(), c.alpha()];
        let a = src[3] as u32 * k / 255;
        for j in 0..4 { d[j] = ((src[j] as u32 * k / 255) + (d[j] as u32 * (255 - a) + 127) / 255).min(255) as u8; }
    };
    for py in y0..y1 {
        for px in x0..x1 {
            let d = tile_sdf(px as f32 + 0.5 - cx, py as f32 + 0.5 - cy, t, shape, r, corner);
            if d >= 0.5 { continue; }
            let i = ((py * cw + px) * 4) as usize;
            let px4 = &mut data[i..i + 4];
            put(px4, &f, 0.5 - d);
            if let Some((c, w)) = &ec { put(px4, c, (0.5 - d).min(1.0) - (0.5 - (d + w)).clamp(0.0, 1.0)); }
        }
    }
}

/// an app's icon, `px` across (the widgets' icon cache)
fn icon_of(name: &str, px: u32) -> Option<Pixmap> { crate::widgets::app_icon(name, px) }

/// the widget drawn; its tiles are its buttons (logical)
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, pattern: &str) -> Buttons {
    let o = n.o;
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let apps = chosen(o);
    if let Ok(mut d) = DRAWN.lock() {
        let key = o.to_string();
        d.retain(|(k, _)| *k != key);
        d.push((key, apps.clone()));
        while d.len() > 16 { d.remove(0); }
    }
    let text = p.colors.text;
    if apps.is_empty() {
        let z = (w / 240.0).min(h / 120.0).clamp(0.3, 2.0);
        crate::wfaces::icon(p, pm, "apps", w / 2.0, h / 2.0 - 12.0 * z, 26.0 * z, alpha(text, 0.6), false);
        let t = "Choose apps in its settings";
        let tw = p.width_k(t, 11.0 * z, 0);
        p.text_k(pm, t, (w - tw) / 2.0, h / 2.0 + 16.0 * z, 11.0 * z, alpha(text, 0.6), 0);
        return Vec::new();
    }
    let shape = match opt_str(o, "tileShape", "") { "" => if pattern == "honeycomb" { "hexagon" } else { "squircle" }, s => s }.to_string();
    let bare = shape == "none";
    let mut labels = opt_on(o, "labels", false);
    let gap = (opt_num(o, "gap", 22.0) as f32 / 100.0).clamp(0.0, 1.5);
    let cols = opt_num(o, "columns", 0.0).max(0.0) as usize;
    // (room round the edge: a card's own, none when there's no card)
    let pad = if opt_str(o, "background", "blur") == "clear" { 4.0 * s } else { (w.min(h) * 0.06).clamp(8.0 * s, 20.0 * s) };
    let mut label_k = if labels { 0.34 } else { 0.0 };
    let max_t = opt_num(o, "maxTile", 160.0) as f32 * s;
    let (mut pts, mut t) = layout(pattern, apps.len(), cols, gap, label_k, shape == "hexagon", w - 2.0 * pad, h - 2.0 * pad, max_t);
    // (the names' room is a third of a tile; less than their smallest text (8 px) needs: no names.
    // A small tile's name ran over the rows above and below it (#628))
    if labels && t * label_k < 8.0 * s * 1.25 {
        labels = false;
        label_k = 0.0;
        (pts, t) = layout(pattern, apps.len(), cols, gap, label_k, shape == "hexagon", w - 2.0 * pad, h - 2.0 * pad, max_t);
    }
    if t < 4.0 { return Vec::new(); }
    let rk = corner_k(&shape, opt_num(o, "tileRadius", if shape == "hexagon" { 50.0 } else { 28.0 }) as f32);
    let r = t * rk;
    let sm = if shape == "rounded" { 0.0 } else { (opt_num(o, "cornerSmoothing", 0.8) as f32).clamp(0.0, 1.0) };
    if let Ok(mut l) = SHAPES.lock() {
        let key = o.to_string();
        l.retain(|(k, _)| *k != key);
        l.push((key, (shape.clone(), rk, sm)));
        while l.len() > 16 { l.remove(0); }
    }
    // (the tiles' fill follows Transparency, as the cards do)
    let ta = if crate::draw::see_through() { (opt_num(o, "tileOpacity", 0.85) as f32).clamp(0.0, 1.0) } else { 1.0 };
    let base = rgb(p, "surface_container_highest", (40, 40, 40), 1.0);
    let fill_c = alpha(opt_col(p, o, "tileColor", base), ta);
    let edge = opt_on(o, "tileBorder", true).then(|| (alpha(text, 0.16 * ta.max(0.4)), (1.0 * s).max(1.0)));
    let hover_c = alpha(crate::draw::lerp(opt_col(p, o, "tileColor", base), text, 0.12), ta.max(0.5));
    let icon_k = (opt_num(o, "iconSize", if bare { 100.0 } else { 62.0 }) as f32 / 100.0).clamp(0.2, 1.0);
    let label_c = opt_col(p, o, "labelColor", text);
    let mut out = Vec::new();
    for (k, (app, &(cx, cy))) in apps.iter().zip(&pts).enumerate() {
        let (cx, cy) = (cx + pad, cy + pad);
        let id = BASE.saturating_add(k.min(255 - BASE as usize) as u8);
        let hov = n.hover == Some(id) && !n.editing;
        // (under the pointer: a touch bigger and lighter)
        let tt = if hov { t * 1.06 } else { t };
        if !bare { tile(pm, cx, cy, tt, &shape, r * tt / t, sm, if hov { hover_c } else { fill_c }, edge); }
        else if hov { tile(pm, cx, cy, tt, "squircle", tt * 0.28, 0.8, alpha(text, 0.1), None); }
        let ip = (tt * icon_k).round().max(4.0) as u32;
        match crate::appicons::of(&app.id).and_then(|n| icon_of(&n, ip)).or_else(|| icon_of(&app.icon, ip)).or_else(|| (app.icon != app.id).then(|| icon_of(&app.id.trim_end_matches(".desktop").to_lowercase(), ip)).flatten()) {
            Some(pic) => crate::draw::blit_over(pm, &pic, (cx - pic.width() as f32 / 2.0).round() as i32, (cy - pic.height() as f32 / 2.0).round() as i32, None),
            None => {
                // (no icon: its first letter)
                let l: String = app.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let lw = p.width_k(&l, tt * 0.42, 5);
                p.text_k(pm, &l, cx - lw / 2.0, cy, tt * 0.42, text, 5);
            }
        }
        if labels {
            let px = (t * 0.15).clamp(8.0 * s, 15.0 * s);
            let room = t * (1.0 + gap) - 2.0;
            let nm = crate::wfaces::elide(p, &app.name, px, 0, room);
            let nw = p.width_k(&nm, px, 0);
            let below = if shape == "hexagon" { t * 0.5774 } else { t * 0.5 };
            p.text_k(pm, &nm, cx - nw / 2.0, cy + below + t * label_k * 0.5, px, label_c, 0);
        }
        // (its button the tile's whole height: a hexagon's tips too (#626))
        let th = if shape == "hexagon" { t * 1.1547 } else { t };
        out.push(((cx - t / 2.0) / s, (cy - th / 2.0) / s, t / s, th / s, id));
    }
    out
}

#[cfg(test)]
mod apps_test {
    use super::*;

    #[test]
    fn every_pattern_fits_its_box_without_overlap() {
        for (pat, _) in PATTERNS {
            for n in [1usize, 2, 5, 9, 13] {
                for (w, h) in [(300.0, 220.0), (120.0, 600.0), (700.0, 140.0)] {
                    let hex = *pat == "honeycomb";
                    let (pts, t) = layout(pat, n, 0, 0.2, 0.0, hex, w, h, 1000.0);
                    assert_eq!(pts.len(), n, "{pat} {n}");
                    assert!(t > 1.0, "{pat} {n} {w}x{h}: {t}");
                    let ey = if hex { 0.5774 * t } else { 0.5 * t };
                    for &(x, y) in &pts { assert!(x - t / 2.0 >= -0.5 && x + t / 2.0 <= w + 0.5 && y - ey >= -0.5 && y + ey <= h + 0.5, "{pat} {n} {w}x{h} ({x},{y}) t {t}"); }
                    // (no two tiles on top of each other: their middles a tile apart, near enough)
                    for a in 0..n { for b in a + 1..n {
                        let (dx, dy) = (pts[a].0 - pts[b].0, pts[a].1 - pts[b].1);
                        assert!(dx.abs() >= t * 0.99 || dy.abs() >= t * 0.99 || (dx * dx + dy * dy).sqrt() >= t * 0.99, "{pat} {n}: {a} and {b} overlap");
                    } }
                }
            }
        }
    }

    #[test]
    fn tall_box_gets_few_columns() {
        let (pts, _) = layout("grid", 11, 0, 0.2, 0.0, false, 120.0, 600.0, 1000.0);
        let xs: std::collections::BTreeSet<i32> = pts.iter().map(|p| p.0.round() as i32).collect();
        assert_eq!(xs.len(), 2);
    }
}

#[cfg(test)]
mod apps_picture {
    /// every pattern drawn, for a look (APPS_OUT, else /tmp/apps.png)
    #[test]
    #[ignore]
    fn apps_sheet() {
        let out = std::env::var("APPS_OUT").unwrap_or_else(|_| "/tmp/apps.png".into());
        let mut p = crate::draw::Painter::new();
        let media = crate::widgets::Media::default();
        let ids = ["librewolf", "discord", "kitty", "obsidian", "mpv", "com.obsproject.Studio", "audacity", "btop", "org.gnome.Loupe", "io.missioncenter.MissionCenter", "mullvad-vpn"];
        let apps: Vec<serde_json::Value> = ids.iter().map(|i| serde_json::json!({ "id": format!("{i}.desktop"), "name": i, "icon": i })).collect();
        let shapes = ["", "circle", "rounded", "none"];
        let (cw, ch) = (330u32, 280u32);
        let mut sheet = tiny_skia::Pixmap::new(cw * 8, ch * shapes.len() as u32).unwrap();
        sheet.fill(tiny_skia::Color::from_rgba8(30, 34, 40, 255));
        for (r, shape) in shapes.iter().enumerate() {
            for (c, (pat, _)) in super::PATTERNS.iter().enumerate() {
                let o = serde_json::json!({ "apps": apps, "tileShape": shape, "labels": r == 3, "background": "normal", "bgOpacity": 0.6 });
                let now = crate::faces::Now { hms: (1, 2, 3), user: "u", notes: 0, media: &media, art: None, hover: if c == 0 { Some(super::BASE + 1) } else { None }, avatar: None, volume: 0.5, levels: &[], hold: None, o: &o, frost: false, sys: Default::default(), weather: None, feed: &[], editing: false, fp: Default::default() };
                let (w, h) = (cw - 20, ch - 20);
                let mut px = tiny_skia::Pixmap::new(w, h).unwrap();
                { let mut pm = px.as_mut(); super::paint(&mut p, &mut pm, w as f32, h as f32, 1.0, &now, pat); }
                crate::draw::blit_over(&mut sheet.as_mut(), &px, (c as u32 * cw + 10) as i32, (r as u32 * ch + 10) as i32, None);
            }
        }
        // (the shell's pixels are blue first: turned back for the picture)
        for px in sheet.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
        sheet.save_png(&out).unwrap();
    }
}
