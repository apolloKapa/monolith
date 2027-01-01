//! A tray app's menu, as a panel under the bar: its entries (dimmed when they can't be picked,
//! a check for the ones that toggle, a submenu's entries indented), lines between groups.
//! And the desktop's own (a right click on the wallpaper): its quick switches as a row of tiles,
//! an icon and a word each, over the places it opens, each with its icon.

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::tray::Entry;

pub const W: u32 = 280;
const ROW: f32 = 32.0;
const SEP: f32 = 11.0;
/// the menus' margin: 8, more as Roundness makes their corners cut in (the desktop menu's tiles
/// and its last row ran into the curve)
fn pad() -> f32 { crate::draw::pad_in(18.0, W as f32, 2000.0, 8.0) }
/// how far in from the sides a row's highlight keeps: 6, more with Roundness. Only pushed down
/// from the corners, the first and last rows' highlight stuck out past the curve at the sides
/// (a tray app's menu at high Roundness)
fn side() -> f32 { (pad() - 2.0).max(6.0) }
/// the list's margin (a widget's looks), as `pad` for its smaller corner
fn list_pad() -> f32 { crate::draw::pad_in(16.0, W as f32, 2000.0, 6.0) }

pub fn height(entries: &[Entry]) -> u32 {
    (pad() * 2.0 + entries.iter().map(|e| if e.separator { SEP } else { ROW }).sum::<f32>()).ceil().max(40.0) as u32
}

/// how far a tray app's menu is scrolled (logical px) and how far it can go: one taller than the
/// screen ran off it, its last rows out of reach (#405)
static SCROLL: std::sync::Mutex<(f32, f32)> = std::sync::Mutex::new((0.0, 0.0));
/// a tray app's menu opening: as tall as it is, at most `room` (the screen's height less the
/// bar's and a margin), scrolled to its top
pub fn open_height(entries: &[Entry], room: u32) -> u32 {
    let full = height(entries);
    let h = full.min(room.max(120));
    if let Ok(mut sc) = SCROLL.lock() { *sc = (0.0, (full - h) as f32); }
    h
}
/// the wheel on it: true when it moved
pub fn scroll_by(dy: f32) -> bool {
    let Ok(mut sc) = SCROLL.lock() else { return false };
    let to = (sc.0 + dy).clamp(0.0, sc.1);
    let moved = (to - sc.0).abs() > 0.01;
    sc.0 = to;
    moved
}
/// a row that heads a submenu (the rows after it, further in): not picked itself (#404)
fn heading(entries: &[Entry], i: usize) -> bool {
    entries.get(i + 1).is_some_and(|n| !n.separator && n.depth > entries[i].depth)
}

/// the menu at `progress` (fading in); returns each pickable row's box (logical) and its entry
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, entries: &[Entry], hover: Option<usize>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    Painter::outlined(&mut pm, 0.0, 0.0, wf, hf, 16.0 * s, p.colors.panel, s, crate::draw::rim(p.colors.edge, p.colors.panel));
    // (Liquid glass: the menu's own box is glass like every other menu's, frosted as Glass frost
    // says. It had only its see-through fill: the wallpaper showed sharp through it)
    crate::finish::glass_pane(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 15.0 * s);
    let (off, most) = SCROLL.lock().map_or((0.0, 0.0), |sc| (sc.0.min(sc.1), sc.1));
    // (one that scrolls: its rows drawn apart, then put in inside its margins)
    let edge = pad() * s / 2.0;
    let rows = match if most > 0.0 { crate::draw::scratch(w, h) } else { None } {
        Some(mut layer) => {
            let rows = paint_rows(p, &mut layer.as_mut(), wf, hf, s, entries, hover, off, edge);
            crate::draw::blit_clip(&mut pm, &layer, 0.0, edge, wf, hf - 2.0 * edge);
            rows
        }
        None => paint_rows(p, &mut pm, wf, hf, s, entries, hover, off, 0.0),
    };
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

/// a tray menu's rows, `off` scrolled, kept `edge` in from the top and bottom
#[allow(clippy::too_many_arguments)]
fn paint_rows(p: &mut Painter, t: &mut PixmapMut, wf: f32, hf: f32, s: f32, entries: &[Entry], hover: Option<usize>, off: f32, edge: f32) -> Vec<(f32, f32, f32, f32, usize)> {
    let mut rows = Vec::new();
    let mut y = (pad() - off) * s;
    for (i, e) in entries.iter().enumerate() {
        // (scrolled: the rows out of the panel neither drawn nor picked)
        let rh = if e.separator { SEP } else { ROW } * s;
        if y + rh <= edge || y >= hf - edge { y += rh; continue; }
        if e.separator {
            // (waving with wavy lines on, as the shell's dividers)
            let dx = side() + 8.0;
            crate::draw::divider(t, dx * s, y + SEP * s / 2.0 - 0.5 * s, wf - 2.0 * dx * s, s, p.colors.soft);
            y += rh;
            continue;
        }
        let sx = side();
        let pick = e.enabled && !heading(entries, i);
        if hover == Some(i) && pick { Painter::pill(t, sx * s, y, wf - 2.0 * sx * s, rh, 10.0 * s, p.colors.softer); }
        let mut x = (sx + 10.0 + e.depth as f32 * 14.0) * s;
        if let Some(on) = e.toggle {
            if on { p.text(t, "\u{e5ca}", x - 4.0 * s, y + rh / 2.0, 18.0 * s, p.colors.accent, true); }
            x += 20.0 * s;
        }
        let col = if e.enabled { p.colors.text } else { p.colors.faint };
        let mut label = e.label.clone();
        while p.width(&label, 13.5 * s) > wf - x - (sx + 8.0) * s && label.chars().count() > 2 { label.pop(); label.pop(); label.push('…'); }
        p.text(t, &label, x, y + rh / 2.0, 13.5 * s, col, false);
        // (a row cut by the panel's edge: picked only where it shows)
        if pick {
            let (top, bot) = (y.max(edge) / s, (y + rh).min(hf - edge) / s);
            if bot > top { rows.push((sx, top, wf / s - 2.0 * sx, bot - top, i)); }
        }
        y += rh;
    }
    rows
}

// ── the desktop's menu ──

pub const NIGHT: i32 = 4;
pub const AWAKE: i32 = 5;
pub const LOCK: i32 = 8;
pub const RESTART: i32 = 9;
/// the computer's own: log out, restart, shut down; tiles in a row of their own, held a second
/// to do (as the control center's power buttons)
pub const P_LOGOUT: i32 = 11;
pub const P_REBOOT: i32 = 12;
pub const P_OFF: i32 = 13;
/// the start menu's power menu: sleep (it has the others above too)
pub const P_SLEEP: i32 = 14;
/// the whiteboard
pub const BOARD: i32 = 15;
/// the autoclicker's window
pub const CLICKER: i32 = 16;
pub fn is_power(id: i32) -> bool { matches!(id % TILE_BASE, P_LOGOUT | P_REBOOT | P_OFF) }
/// a tile's entry: its item's own id and this (any item can be a tile at the top or a row)
pub const TILE_BASE: i32 = 1000;
/// what the desktop's menu can hold (Settings → Desktop → Right-click menu): its key in the
/// settings, its name as a row, its icon, its word on a tile, and its entry's id
pub const DESK_ITEMS: &[(&str, &str, &str, &str, i32)] = &[
    ("night", "Night light", "nightlight", "Night", NIGHT), ("awake", "Stay awake", "coffee", "Awake", AWAKE), ("lock", "Lock", "lock", "Lock", LOCK),
    ("restart", "Restart Monolith", "restart_alt", "Restart", RESTART), ("logout", "Log out", "logout", "Log out", P_LOGOUT),
    ("reboot", "Restart computer", "restart_alt", "Reboot", P_REBOOT), ("poweroff", "Shut down", "power_settings_new", "Shut down", P_OFF),
    ("wallpaper", "Change wallpaper", "wallpaper", "Wallpaper", 1), ("widgets", "Edit widgets", "widgets", "Widgets", 3), ("whiteboard", "Whiteboard", "draw", "Whiteboard", BOARD), ("clicker", "Chisel (autoclicker)", "mouse", "Clicker", CLICKER),
    ("displays", "Displays", "desktop_windows", "Displays", 10), ("theme", "Theme", "palette", "Theme", 6), ("settings", "Settings", "settings", "Settings", 7),
];
/// the menu it comes with: these as tiles, these as rows ("sep": a line between rows)
pub const DESK_TILES: &[&str] = &["night", "awake", "lock", "restart", "logout", "reboot", "poweroff"];
pub const DESK_ROWS: &[&str] = &["wallpaper", "widgets", "sep", "displays", "theme", "settings"];
pub fn desk_item(key: &str) -> Option<(&'static str, &'static str, &'static str, &'static str, i32)> { DESK_ITEMS.iter().find(|d| d.0 == key).copied() }
/// the menu as set (desktop.menu: its tiles and rows), or as it comes; each item once at most
pub fn desk_layout(v: &serde_json::Value) -> (Vec<String>, Vec<String>) {
    let m = &v["desktop"]["menu"];
    let given = m.is_object();
    let list = |k: &str, d: &[&str]| -> Vec<String> {
        if !given { return d.iter().map(|x| x.to_string()).collect(); }
        m[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect()).unwrap_or_default()
    };
    let mut seen: Vec<String> = Vec::new();
    let mut keep = |k: &String, rows: bool| -> bool {
        if k == "sep" { return rows; }
        if desk_item(k).is_none() || seen.contains(k) || (k == "clicker" && !crate::chisel::installed()) { return false; }
        seen.push(k.clone()); true
    };
    let tiles: Vec<String> = list("tiles", DESK_TILES).into_iter().filter(|k| keep(k, false)).collect();
    let rows: Vec<String> = list("rows", DESK_ROWS).into_iter().filter(|k| keep(k, true)).collect();
    (tiles, rows)
}
const TILE: f32 = 60.0;
const TILE_GAP: f32 = 6.0;
const DESK_ROW: f32 = 36.0;

/// an entry that's a tile at the top: its icon and its word (the power ones a row under the rest)
pub fn tile(id: i32) -> Option<(&'static str, &'static str)> {
    if id < TILE_BASE { return None; }
    DESK_ITEMS.iter().find(|d| d.4 == id - TILE_BASE).map(|d| (d.2, d.3))
}
/// the rows of tiles: four to a row, in their order
fn tile_rows(entries: &[Entry]) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..entries.len()).filter(|i| tile(entries[*i].id).is_some()).collect();
    all.chunks(4).map(|c| c.to_vec()).collect()
}
/// a widget's own menu (a right click on it): its name, its look in a box that opens the list of
/// them (the shell's Dropdown), then what to do with it
pub const W_HEAD: i32 = 100;
pub const W_LABEL: i32 = 101;
/// the box with the look chosen (its `toggle`: the list is open)
pub const W_STYLE: i32 = 102;
pub const W_MOVE: i32 = 20;
pub const W_ADD: i32 = 21;
pub const W_REMOVE: i32 = 22;
pub const W_BACK: i32 = 23;
pub const W_TWIN: i32 = 24;
/// a look in the list: W_LOOK and its place in the kind's list
pub const W_LOOK: i32 = 200;

/// an app's menu (a right click on it in the dock or the taskbar): a new window, the app's own
/// actions (A_ACT and its place in the list), pinned or not, its windows closed
pub const A_NEW: i32 = 30;
pub const A_PIN: i32 = 31;
pub const A_UNPIN: i32 = 32;
pub const A_CLOSE: i32 = 33;
/// the app's programs ended outright (endtask.rs)
pub const A_END: i32 = 34;
/// (the launcher's menu of an app: in your favourites or not, hidden from the launcher)
pub const A_FAV: i32 = 35;
pub const A_UNFAV: i32 = 36;
pub const A_HIDE: i32 = 37;
/// another icon for it (Settings → Apps & startup → App icons)
pub const A_ICON: i32 = 39;
/// the launcher's app menu: Uninstall, in a terminal that asks first (#55)
pub const A_UNINSTALL: i32 = 38;
pub const A_ACT: i32 = 300;

/// the desktop's icons (Desktop mode): an icon's menu, and what the desktop's own menu gains
pub const I_OPEN: i32 = 40;
pub const I_FOLDER: i32 = 41;
pub const I_RENAME: i32 = 42;
pub const I_COPY: i32 = 43;
pub const I_TRASH: i32 = 44;
pub const I_EMPTY: i32 = 45;
pub const I_EMPTY_YES: i32 = 46;
pub const I_NEW_FOLDER: i32 = 47;
pub const I_SORT: i32 = 48;
pub const I_KEEP: i32 = 49;
pub const I_CARPET: i32 = 50;
pub const I_CARPET_FOLD: i32 = 51;
pub const I_CARPET_NEXT: i32 = 52;

/// a row's icon
fn row_icon(id: i32) -> &'static str {
    match id { NIGHT => "nightlight", AWAKE => "coffee", LOCK => "lock", RESTART | P_REBOOT => "restart_alt", P_SLEEP => "bedtime", P_LOGOUT => "logout", BOARD => "draw", CLICKER => "mouse", P_OFF => "power_settings_new", 1 => "wallpaper", 3 => "widgets", 10 => "desktop_windows", 6 => "palette", 7 => "settings", W_MOVE => "open_with", W_ADD => "add", W_BACK => "layers", W_TWIN => "content_copy", W_REMOVE => "delete",
        I_OPEN => "open_in_new", I_FOLDER => "folder_open", I_RENAME => "edit", I_COPY => "content_copy", I_TRASH | I_EMPTY | I_EMPTY_YES => "delete", I_NEW_FOLDER => "folder", I_SORT => "apps", I_CARPET => "texture", I_CARPET_FOLD => "layers", I_CARPET_NEXT => "palette", I_KEEP => "close",
        A_NEW => "open_in_new", A_PIN => "keep", A_UNPIN => "keep_off", A_CLOSE => "close", A_END => "dangerous", A_FAV | A_UNFAV => "star", A_HIDE => "visibility_off", A_ICON => "palette", A_UNINSTALL => "delete", k if (A_ACT..A_ACT + 16).contains(&k) => "bolt", _ => "chevron_right" }
}
/// a row's height: the widget's name stands taller, a small heading lower, the look's box with room under it
fn row_h(e: &Entry) -> f32 {
    if e.separator { SEP } else if e.id == W_HEAD { 48.0 } else if e.id == W_LABEL { 24.0 } else if e.id == W_STYLE { 46.0 } else { DESK_ROW }
}

pub fn desk_height(entries: &[Entry]) -> u32 {
    let n = tile_rows(entries).len() as f32;
    let rows: f32 = entries.iter().filter(|e| tile(e.id).is_none()).map(row_h).sum();
    (pad() * 2.0 + n * TILE + (n - 1.0).max(0.0) * TILE_GAP + rows).ceil() as u32
}

/// the desktop's menu at `progress`; each tile's and row's box (logical) and its entry
/// `hold`: a power tile held (its entry, how far: 0 to 1); `hint`: one let go too soon ("Hold…")
#[allow(clippy::too_many_arguments)]
pub fn paint_desk(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, entries: &[Entry], hover: Option<usize>, hold: Option<(usize, f32)>, hint: Option<usize>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let lw = wf / s;
    Painter::outlined(&mut pm, 0.0, 0.0, wf, hf, 18.0 * s, p.colors.panel, s, crate::draw::rim(p.colors.edge, p.colors.panel));
    // (Liquid glass: the menu's own box is glass like every other menu's, frosted as Glass frost
    // says. It had only its see-through fill: the wallpaper showed sharp through it)
    crate::finish::glass_pane(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 17.0 * s);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let tint = |c: tiny_skia::Color, a: f32| { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x };
    let mut rows = Vec::new();
    // the tiles: side by side, the same width each; one that's on is lit in the accent
    let mut y = pad();
    let danger = p.colors.m("error", (230, 80, 80), 1.0);
    let danger_c = danger;
    let on_error = p.colors.m("on_error", (255, 255, 255), 1.0);
    for (r, tiles) in tile_rows(entries).iter().enumerate() {
        if r > 0 { y += TILE_GAP; }
        let tw = (lw - 2.0 * pad() - TILE_GAP * (tiles.len() - 1) as f32) / tiles.len() as f32;
        for (k, i) in tiles.iter().enumerate() {
            let e = &entries[*i];
            let Some((icon, word)) = tile(e.id) else { continue };
            let x = pad() + k as f32 * (tw + TILE_GAP);
            let (on, hov) = (e.toggle == Some(true), hover == Some(*i));
            let off = e.id % TILE_BASE == P_OFF;
            let level = hold.filter(|h| h.0 == *i).map_or(0.0, |h| h.1);
            // (a power tile tapped, or being held: it says to hold it)
            let word = if is_power(e.id) && (level > 0.0 || hint == Some(*i)) { "Hold…" } else { word };
            let body = if on { tint(accent, if hov { 0.30 } else { 0.22 }) } else if off { tint(danger, if hov { 0.30 } else { 0.18 }) } else if hov { p.colors.soft } else { p.colors.softer };
            let ink = if off { danger } else if on { accent } else { text };
            // (the word smaller when the tile's narrower than it: Roundness takes room from the sides)
            let mut px = 10.5 * s;
            let room = (tw - 10.0) * s;
            let w0 = p.width_k(word, px, 5);
            if w0 > room { px *= (room / w0).max(0.75); }
            // (still wider, as some languages' words are: cut short with dots; it ran over the next tile)
            let word = &p.fit(word, px, 5, room);
            let ww = p.width_k(word, px, 5);
            let face = |p: &mut Painter, pm: &mut PixmapMut, body: tiny_skia::Color, ink: tiny_skia::Color, wink: tiny_skia::Color| {
                Painter::pill(pm, x * s, y * s, tw * s, TILE * s, 12.0 * s, body);
                crate::cc::glyph_f(p, pm, icon, x + tw / 2.0, y + 23.0, 21.0, ink, s, on);
                p.text_k(pm, word, (x + tw / 2.0) * s - ww / 2.0, (y + 45.0) * s, px, wink, 5);
            };
            face(p, &mut pm, body, ink, if off { danger } else if on { text } else { dim });
            // (held: the error colour sweeping across it, the face in its ink over it, as the
            // control center's power buttons)
            if level > 0.0 {
                if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                    face(p, &mut layer.as_mut(), danger, on_error, on_error);
                    crate::draw::blit_clip(&mut pm, &layer, x * s, y * s, (tw * level).max(0.5) * s, TILE * s);
                }
            }
            rows.push((x, y, tw, TILE, *i));
        }
        y += TILE;
    }
    for (i, e) in entries.iter().enumerate() {
        if tile(e.id).is_some() { continue; }
        if e.separator {
            crate::draw::divider(&mut pm, 14.0 * s, (y + SEP / 2.0 - 0.5) * s, wf - 28.0 * s, s, p.colors.soft);
            y += SEP;
            continue;
        }
        let rh = row_h(e);
        // (a widget's menu: its icon in a bubble and its name; "Style"; the look chosen, in a box that opens the list)
        if e.id == W_HEAD {
            let (icon, name) = e.label.split_once('\u{1f}').unwrap_or(("widgets", &e.label));
            // (an app's menu: the app's own icon ("app:" and its icon's name, with the id after a tab)
            let own = icon.strip_prefix("app:").and_then(|a| { let (ic, id) = a.split_once('\t').unwrap_or((a, a)); crate::desk::icon_of(&crate::desk::App { id: id.into(), icon: ic.into(), running: false, focused: false, asking: false, badge: 0 }, (30.0 * s).round() as u32) });
            match own {
                Some(ic) => crate::draw::blit_over(&mut pm, &ic, ((29.0 - 15.0) * s).round() as i32, ((y + 23.0 - 15.0) * s).round() as i32, None),
                None => {
                    Painter::pill(&mut pm, 12.0 * s, (y + 6.0) * s, 34.0 * s, 34.0 * s, 17.0 * s, tint(accent, 0.2));
                    crate::cc::glyph_f(p, &mut pm, icon.strip_prefix("app:").map_or(icon, |_| "apps"), 29.0, y + 23.0, 19.0, accent, s, true);
                }
            }
            p.text_k(&mut pm, name, 56.0 * s, (y + 23.0) * s, 14.5 * s, text, 5);
            y += rh;
            continue;
        }
        if e.id == W_LABEL { p.text(&mut pm, &e.label, 16.0 * s, (y + rh / 2.0 + 2.0) * s, 11.5 * s, dim, false); y += rh; continue; }
        let hov = hover == Some(i);
        if e.id == W_STYLE {
            // (ui/Dropdown.qml: lit under the pointer, ringed in the accent while its list is open,
            // its arrow turned over)
            let open = e.toggle == Some(true);
            let (fx, fw, fh) = (14.0, lw - 28.0, 40.0);
            let (ow, oc) = crate::draw::outline(text, accent);
            // (its fill laid over the menu's own body, its line stroked round it: a box cut out
            // and filled alone showed whatever lies behind the menu through it)
            Painter::pill(&mut pm, fx * s, y * s, fw * s, fh * s, 12.0 * s, if hov || open { p.colors.soft } else { p.colors.softer });
            let bw = if open { 2.0 } else { ow.max(1.0) };
            round_line(&mut pm, (fx + bw / 2.0) * s, (y + bw / 2.0) * s, (fw - bw) * s, (fh - bw) * s, (12.0 - bw / 2.0) * s, bw * s, if open { accent } else if ow > 0.0 { oc } else { tint(text, 0.12) });
            let mut label = e.label.clone();
            while p.width_k(&label, 13.0 * s, 5) > (fw - 16.0 - 40.0) * s && label.chars().count() > 2 { label.pop(); label.pop(); label.push('…'); }
            p.text_k(&mut pm, &label, (fx + 16.0) * s, (y + fh / 2.0) * s, 13.0 * s, text, 5);
            crate::prefs::glyph_turn(p, &mut pm, "expand_more", fx + fw - 22.0, y + fh / 2.0, 20.0, text, s, false, if open { 180.0 } else { 0.0 }, 1.0);
            rows.push((fx, y, fw, fh, i));
            y += rh;
            continue;
        }
        let danger = e.id == W_REMOVE || e.id == A_CLOSE || e.id == A_END || e.id == P_OFF;
        let red = p.colors.m("error", (255, 110, 110), 1.0);
        if hov { Painter::pill(&mut pm, 6.0 * s, y * s, wf - 12.0 * s, rh * s, 11.0 * s, if danger { tint(red, 0.16) } else { p.colors.softer }); }
        // (a switch that's on (night light, stay awake): its icon lit and filled)
        let on = e.toggle == Some(true);
        // (a power row is held a second, as its tile: tapped, it says so)
        let level = hold.filter(|h| h.0 == i).map_or(0.0, |h| h.1);
        let label = if is_power(e.id) && (level > 0.0 || hint == Some(i)) { "Hold…" } else { e.label.as_str() };
        // (a favourite's star filled: "Remove from favourites" for one that is; an outline to add one)
        crate::cc::glyph_f(p, &mut pm, row_icon(e.id), 26.0, y + rh / 2.0, 19.0, if danger { red } else if hov || on { accent } else { dim }, s, e.id == A_UNFAV || on);
        p.text(&mut pm, label, 48.0 * s, (y + rh / 2.0) * s, 13.5 * s, if danger { red } else { text }, false);
        if level > 0.0 {
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                Painter::pill(&mut lm, 6.0 * s, y * s, wf - 12.0 * s, rh * s, 11.0 * s, danger_c);
                crate::cc::glyph_f(p, &mut lm, row_icon(e.id), 26.0, y + rh / 2.0, 19.0, on_error, s, true);
                p.text(&mut lm, label, 48.0 * s, (y + rh / 2.0) * s, 13.5 * s, on_error, false);
                crate::draw::blit_clip(&mut pm, &layer, 6.0 * s, y * s, ((lw - 12.0) * level).max(0.5) * s, rh * s);
            }
        }
        rows.push((6.0, y, lw - 12.0, rh, i));
        y += rh;
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

/// a rounded box's outline, `thick` wide
#[allow(clippy::too_many_arguments)]
fn round_line(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, thick: f32, col: tiny_skia::Color) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.5523;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col); paint.anti_alias = true;
    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: thick, ..Default::default() }, tiny_skia::Transform::identity(), None);
}

// ── a list that drops out of a box (the looks of a widget) ──

const LIST_ROW: f32 = 38.0;
const LIST_GAP: f32 = 2.0;

pub fn list_height(n: usize) -> u32 { (2.0 * list_pad() + n as f32 * LIST_ROW + n.saturating_sub(1) as f32 * LIST_GAP).ceil() as u32 }

/// the list at `progress` (ui/Dropdown.qml's): the one chosen on the accent's soft colour and
/// ticked, the pointer's row lit; each row's box (logical) and its entry
pub fn paint_list(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, entries: &[Entry], hover: Option<usize>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let lw = wf / s;
    // (solid: it lies over the menu's own rows, which would show through it)
    let body = { let f = p.colors.frame; crate::draw::c(f.0, f.1, f.2, 255) };
    Painter::outlined(&mut pm, 0.0, 0.0, wf, hf, 16.0 * s, body, s, crate::draw::rim(p.colors.edge, body));
    // (Liquid glass: the menu's own box is glass like every other menu's, frosted as Glass frost
    // says. It had only its see-through fill: the wallpaper showed sharp through it)
    crate::finish::glass_pane(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 15.0 * s);
    let (box_c, on_box) = (p.colors.m("primary_container", (60, 60, 60), 1.0), p.colors.m("on_primary_container", (230, 230, 230), 1.0));
    let mut rows = Vec::new();
    let lp = list_pad();
    let mut y = lp;
    for (i, e) in entries.iter().enumerate() {
        let on = e.toggle == Some(true);
        if on { Painter::pill(&mut pm, lp * s, y * s, (lw - 2.0 * lp) * s, LIST_ROW * s, 10.0 * s, box_c); }
        else if hover == Some(i) { Painter::pill(&mut pm, lp * s, y * s, (lw - 2.0 * lp) * s, LIST_ROW * s, 10.0 * s, p.colors.soft); }
        let mut label = e.label.clone();
        while p.width_k(&label, 13.0 * s, if on { 5 } else { 0 }) > (lw - 2.0 * lp - 44.0) * s && label.chars().count() > 2 { label.pop(); label.pop(); label.push('…'); }
        p.text_k(&mut pm, &label, (lp + 12.0) * s, (y + LIST_ROW / 2.0) * s, 13.0 * s, if on { on_box } else { p.colors.text }, if on { 5 } else { 0 });
        if on { crate::cc::glyph(p, &mut pm, "check", lw - lp - 10.0 - 9.0, y + LIST_ROW / 2.0, 18.0, on_box, s); }
        rows.push((lp, y, lw - 2.0 * lp, LIST_ROW, i));
        y += LIST_ROW + LIST_GAP;
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

#[cfg(test)]
mod desk_test {
    use super::*;
    /// the desktop's menu is as tall as its tiles and its rows, whatever order they're listed in
    #[test]
    fn the_desktop_menu_fits_its_tiles_and_rows() {
        let e = |id: i32, sep: bool| Entry { id, label: String::new(), enabled: !sep, separator: sep, toggle: None, depth: 0 };
        let tb = TILE_BASE;
        let all = [e(tb + NIGHT, false), e(tb + AWAKE, false), e(tb + LOCK, false), e(tb + RESTART, false), e(0, true), e(1, false), e(3, false), e(0, true), e(10, false), e(6, false), e(7, false)];
        assert_eq!(desk_height(&all), (pad() * 2.0 + TILE + 2.0 * SEP + 5.0 * DESK_ROW).ceil() as u32);
        // (more than four tiles: a second row of them)
        let mut more = all.to_vec();
        more.extend([e(tb + P_LOGOUT, false), e(tb + P_REBOOT, false), e(tb + P_OFF, false)]);
        assert_eq!(desk_height(&more), (pad() * 2.0 + 2.0 * TILE + TILE_GAP + 2.0 * SEP + 5.0 * DESK_ROW).ceil() as u32);
        assert_eq!(desk_height(&all[5..7]), (pad() * 2.0 + 2.0 * DESK_ROW).ceil() as u32);
    }

    /// (a look at it: the menu drawn to $MENU_PNG at the Roundness in $HOME's settings)
    #[test]
    #[ignore]
    fn draw_the_desktop_menu() {
        let Ok(out) = std::env::var("MENU_PNG") else { return };
        let e = |id: i32, sep: bool, l: &str| Entry { id, label: l.into(), enabled: !sep, separator: sep, toggle: None, depth: 0 };
        let tb = TILE_BASE;
        let all = [e(tb + NIGHT, false, "Night light"), e(tb + AWAKE, false, "Stay awake"), e(tb + LOCK, false, "Lock"), e(tb + RESTART, false, "Restart Monolith"), e(tb + P_LOGOUT, false, "Log out"), e(tb + P_REBOOT, false, "Restart computer"), e(tb + P_OFF, false, "Shut down"), e(0, true, ""), e(1, false, "Change wallpaper"), e(3, false, "Edit widgets"), e(0, true, ""), e(10, false, "Displays"), e(6, false, "Theme"), e(7, false, "Settings")];
        let s = 2.0;
        let (w, h) = ((W as f32 * s) as u32, (desk_height(&all) as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        // ($MENU_HOLD: the shut down tile half held)
        let held = std::env::var("MENU_HOLD").ok().map(|_| (6, 0.5));
        paint_desk(&mut p, &mut buf, w, h, s, 1.0, &all, None, held, None);
        let pm = tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap();
        pm.to_owned().save_png(out).unwrap();
    }
}

#[cfg(test)]
mod desk_items_tests {
    /// each thing the desktop's menu can hold has an id of its own (two with one would do each
    /// other's job) and its own icon as a row
    #[test]
    fn no_two_do_the_same() {
        for (i, a) in super::DESK_ITEMS.iter().enumerate() {
            assert!(super::DESK_ITEMS[i + 1..].iter().all(|b| a.4 != b.4 && a.0 != b.0), "{}", a.0);
            assert_eq!(super::row_icon(a.4), a.2, "{}", a.0);
        }
    }
}
