//! The desktop's icons on the screen (Desktop mode; what they are and how they're pictured is
//! deskicons.rs). Each icon is a small surface of its own under the windows, on one screen (the
//! biggest, or the one set), on a grid in the room the taskbar leaves. A click selects, a double
//! click opens, a drag moves the selection to other cells (onto a folder or the Trash: into
//! it), a box dragged out on the wallpaper selects what it touches, a right click has the menu. They never take the keyboard (see icon_layer).
//!
//! An icon held and moved doesn't move itself: its own surface is what the pointer's place is
//! told against, so it stays (faint) and a copy follows the pointer until it's let go.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::Region,
    reexports::client::{protocol::{wl_output, wl_shm}, Proxy},
    seat::{keyboard::{KeyEvent, Keysym}, pointer::{PointerEvent, PointerEventKind}},
    shell::{wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerSurface, LayerSurfaceConfigure}, WaylandSurface},
    shm::slot::SlotPool,
};
use tiny_skia::Pixmap;

use crate::deskicons::{self, Item, Kind};
use crate::{draw, menu, prefs, tray, App, ExactBuffer, MenuWin, Panel};

#[path = "carpetwin.rs"]
mod carpetwin;

pub struct IconSurf { key: String, layer: LayerSurface, pool: Option<SlotPool>, at: (i32, i32), configured: bool, drawn: String }

/// an icon held with the left button: where on it, and once it's been moved its copy that follows
/// A box being dragged out on the wallpaper: what it touches is selected. Its picture is one
/// see-through surface over the screen, there only while the button is held
/// see-through surface just the box's size, moved and resized as the box is (a surface over the
/// whole screen drawn anew at each move of the mouse took 60-80 ms a time: with a fast mouse
/// Hyprland, never read in time, cut the shell off). Drawn at most once a frame
struct Band { from: (f64, f64), at: (f64, f64), surf: Option<IconSurf>, size: (u32, u32), req: (i32, i32, u32, u32), conf: (u32, u32), due: bool, last: Instant, born: Instant }

/// (`ghosts`: the copies that follow the pointer, the held icon's first, each with where its icon lies)
struct Press { key: String, from: (f64, f64), at: (f64, f64), moved: bool, ghosts: Vec<(IconSurf, (i32, i32))> }

/// A file's name being typed anew: what's before the caret and what's after it. It starts with
/// the caret before the name's ending (".txt" stays behind it) and the name itself as good as
/// selected (`fresh`: the first letter typed replaces it)
pub struct Rename { key: String, before: String, after: String, fresh: bool, p: Panel }

#[derive(Default)]
pub struct DeskIcons {
    items: Vec<Item>,
    surfs: Vec<IconSurf>,
    sel: HashSet<String>,
    hover: Option<String>,
    press: Option<Press>,
    band: Option<Band>,
    /// the box let go, fading away: since when, and how bright it was then
    band_out: Option<(Band, Instant, f32)>,
    /// the cells a widget covers (no icon is put there: under a widget it can't be clicked)
    shut: HashSet<(u32, u32)>,
    /// the last icon clicked, and when (a second click soon after opens it)
    clicked: Option<(String, Instant)>,
    out: Option<wl_output::WlOutput>,
    scale: i32,
    /// the grid: its top-left on the screen, its columns and rows, the icons' size
    origin: (i32, i32),
    grid: (u32, u32),
    size: u32,
    /// picture files' own small pictures (and which were asked for: name and when changed)
    thumbs: HashMap<String, Pixmap>,
    asked: HashMap<String, String>,
    trash_full: bool,
    rename: Option<Rename>,
    /// where the menu was opened on the icons' screen (a new folder goes there)
    menu_at: Option<(f64, f64)>,
    /// the icon whose surface may have the keyboard (the one last clicked, while something's selected)
    kb: Option<String>,
    /// the folder changed while an icon was dragged: looked at again once it's let go (#292)
    missed: bool,
    /// the carpet over them (carpetwin.rs)
    carpet: Option<carpetwin::Carpet>,
}

const RENAME_W: u32 = 230;
/// how often a drag's picture is brought up to date at most (a 240 Hz screen's frame)
const FRAME: Duration = Duration::from_micros(4166);
const RENAME_H: u32 = 40;
/// how long the selection's box takes to come and to go (at the normal speed), and how many
/// icons' copies follow the pointer at most
const BAND_IN: f32 = 0.11;
const BAND_OUT: f32 = 0.16;
const GHOSTS: usize = 48;

impl DeskIcons {
    fn item(&self, key: &str) -> Option<&Item> { self.items.iter().find(|i| i.key == key) }
    /// the selected ones, in the desktop's own order
    fn chosen(&self) -> Vec<Item> { self.items.iter().filter(|i| self.sel.contains(&i.key)).cloned().collect() }
    fn cell_at(&self, x: f64, y: f64) -> (u32, u32) {
        let (cw, ch) = deskicons::cell(self.size);
        let c = ((x - self.origin.0 as f64) / cw as f64).floor().clamp(0.0, self.grid.0.saturating_sub(1) as f64) as u32;
        let r = ((y - self.origin.1 as f64) / ch as f64).floor().clamp(0.0, self.grid.1.saturating_sub(1) as f64) as u32;
        (c, r)
    }
    fn pos(&self, cell: (u32, u32)) -> (i32, i32) {
        let (cw, ch) = deskicons::cell(self.size);
        (self.origin.0 + (cell.0 * cw) as i32, self.origin.1 + (cell.1 * ch) as i32)
    }
}

/// a file that can be renamed, trashed or moved: one of the folder's own (not Home, not the Trash)
fn own(it: &Item) -> bool { !matches!(it.kind, Kind::Home | Kind::Trash) && !it.key.starts_with(':') }

impl App {
    fn icon_layer(&self, out: &wl_output::WlOutput, at: (i32, i32), size: (u32, u32), ghost: bool) -> LayerSurface { self.icon_layer_on(out, at, size, ghost, if ghost { Layer::Overlay } else { Layer::Bottom }) }
    fn icon_layer_on(&self, out: &wl_output::WlOutput, at: (i32, i32), size: (u32, u32), inert: bool, on: Layer) -> LayerSurface {
        let s = self.compositor.create_surface(&self.qh);
        // (the copy that follows the pointer, and the selection's box, take no clicks)
        if inert { if let Ok(r) = Region::new(&self.compositor) { s.set_input_region(Some(r.wl_region())); } }
        let l = self.layer_shell.create_layer_surface(&self.qh, s, on, Some("monolith-native-desk-icon"), Some(out));
        l.set_anchor(Anchor::TOP | Anchor::LEFT);
        l.set_exclusive_zone(-1);
        l.set_margin(at.1, 0, 0, at.0);
        l.set_size(size.0, size.1);
        // (Hyprland: not the keyboard's as it comes. Hyprland gives it to a surface that may have it
        // as soon as it's there, and a window opened after that came up without it: the one clicked
        // asks then (icon_keys_on). Elsewhere (niri, mango) an icon gets it when clicked)
        l.set_keyboard_interactivity(if inert || crate::hypr::here() { KeyboardInteractivity::None } else { KeyboardInteractivity::OnDemand });
        l.commit();
        l
    }

    fn icons_gone(&mut self) {
        self.icons.kb = None;
        self.icons.carpet = None;
        if let Some(mut r) = self.icons.rename.take() { r.p.gone(); }
        self.icons.surfs.clear();
        self.icons.items.clear();
        self.icons.sel.clear();
        self.icons.press = None;
        self.icons.band = None;
        self.icons.band_out = None;
        self.icons.hover = None;
        self.icons.out = None;
    }

    /// The icons as the folder and the settings have them now: which screen, the grid in the
    /// room the taskbar leaves, a surface for each (made, moved or taken away), all drawn
    pub(crate) fn sync_icons(&mut self) {
        let v = prefs::load();
        let o = deskicons::opts(&v);
        let mut best: Option<usize> = None;
        if o.on {
            let area = |b: &crate::Bar| b.wall.size.0 as u64 * b.wall.size.1 as u64 * (b.scale.max(1) as u64).pow(2);
            for (i, b) in self.bars.iter().enumerate() {
                if b.wall.size.0 == 0 { continue; }
                if !o.screen.is_empty() && b.name == o.screen { best = Some(i); break; }
                if best.is_none_or(|j| area(b) > area(&self.bars[j])) { best = Some(i); }
            }
        }
        let Some(i) = best else { self.icons_gone(); return };
        deskicons::watch();
        let b = &self.bars[i];
        let (out, scale) = (b.output.clone(), b.scale.max(1));
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, b.wall.size.0 as i32, b.wall.size.1 as i32);
        // (the room the taskbar keeps for itself, when it's always there)
        let mut kept = "";
        if let Some(sp) = self.island.as_ref().filter(|sp| !sp.hidden.contains(&b.name) && sp.show != "edge" && sp.show != "dodge") {
            let r = sp.reserve().max(b.zone_min);
            kept = sp.edge();
            match sp.edge() { "left" => x0 += r, "right" => x1 -= r, "bottom" => y1 -= r, _ => y0 += r }
        }
        // (the Frame style's border round the screen, on the other edges: the icons inside it.
        // They were placed from the screen's edge, so the corner icon's box (Home) went under the
        // frame and its rounded corner)
        if let Some(sp) = self.island.as_ref().filter(|sp| sp.style == "frame" && !sp.hidden.contains(&b.name)) {
            // (the bar's own edge only when it keeps no room there (it hides): its room holds the frame)
            let fw = sp.frame_wr().0.ceil() as i32;
            if kept != "left" { x0 += fw; }
            if kept != "right" { x1 -= fw; }
            if kept != "top" { y0 += fw; }
            if kept != "bottom" { y1 -= fw; }
        }
        let (cw, ch) = deskicons::cell(o.size);
        let grid = ((((x1 - x0) - 2 * deskicons::EDGE).max(0) as u32 / cw).max(1), (((y1 - y0) - 2 * deskicons::EDGE).max(0) as u32 / ch).max(1));
        let origin = (x0 + deskicons::EDGE, y0 + deskicons::EDGE);
        // (another screen, or icons of another size: every surface anew)
        if self.icons.out.as_ref() != Some(&out) || self.icons.scale != scale || self.icons.size != o.size {
            self.icons.surfs.clear();
            self.icons.carpet = None;
            self.icons.thumbs.clear();
            self.icons.asked.clear();
        }
        self.icons.out = Some(out.clone());
        (self.icons.scale, self.icons.size, self.icons.origin, self.icons.grid) = (scale, o.size, origin, grid);
        let (mut items, whole) = deskicons::scan(&deskicons::folder(), &o);
        let saved = deskicons::load_cells();
        let shut = self.icon_cells_under_widgets(&out, origin, grid, o.size);
        let mut blocked = shut.clone();
        let room = (x0, y0, x1, y1);
        blocked.extend(self.carpet_cells(&v, room));
        let over = deskicons::place(&mut items, &saved, grid.0, grid.1, &blocked, &shut);
        self.icons.shut = shut;
        // (kept only from a whole reading: a folder that couldn't be read for a moment wrote its
        // empty desktop over every icon's place (#293))
        // (a smaller screen than they were put in place on, for a moment: the big one off, or not there yet at
        // the login. They come closer together, and the places you gave them are kept for when it's back)
        let squeezed = items.iter().any(|it| saved.get(&it.key).is_some_and(|c| c.0 >= grid.0 || c.1 >= grid.1));
        if whole && !squeezed && (items.len() != saved.len() || items.iter().any(|it| saved.get(&it.key) != Some(&it.cell))) { deskicons::save_cells(&items); }
        // (no room for them all: the last cell is "N more", the folder opened from it (#294))
        if !over.is_empty() {
            let last = (grid.0 - 1, grid.1 - 1);
            let mut gone: HashSet<usize> = over.into_iter().collect();
            if let Some(k) = items.iter().enumerate().position(|(i, it)| it.cell == last && !gone.contains(&i)) { gone.insert(k); }
            let n = gone.len();
            let mut k = 0;
            items.retain(|_| { k += 1; !gone.contains(&(k - 1)) });
            items.push(Item { key: ":more".into(), path: deskicons::folder(), label: crate::i18n::trf("{} more", &[&n]), kind: Kind::Folder, icon: String::new(), cell: last });
        }
        self.icons.trash_full = o.trash && deskicons::trash_count() > 0;
        self.icons.surfs.retain(|s| items.iter().any(|it| it.key == s.key));
        self.icons.sel.retain(|k| items.iter().any(|it| &it.key == k));
        self.icons.thumbs.retain(|k, _| items.iter().any(|it| &it.key == k));
        self.icons.asked.retain(|k, _| items.iter().any(|it| &it.key == k));
        if self.icons.hover.as_ref().is_some_and(|h| !items.iter().any(|it| &it.key == h)) { self.icons.hover = None; }
        self.icons.items = items;
        self.icons_layout();
        self.sync_carpet(&v, room);
        // (a picture file: its own picture in place of its type's icon, read off to the side)
        for it in &self.icons.items {
            if it.kind != Kind::File || !deskicons::is_picture(&it.path) { continue; }
            let stamp = std::fs::metadata(&it.path).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default();
            if self.icons.asked.get(&it.key) == Some(&stamp) { continue; }
            self.icons.asked.insert(it.key.clone(), stamp.clone());
            deskicons::thumb(it.key.clone(), stamp, it.path.clone(), o.size * scale as u32);
        }
        self.icons_draw_all();
    }

    /// the cells whose picture a widget on the icons' screen covers a good part of (a quarter or
    /// more): new icons, and sorted ones, go round them
    fn icon_cells_under_widgets(&self, out: &wl_output::WlOutput, origin: (i32, i32), grid: (u32, u32), size: u32) -> HashSet<(u32, u32)> {
        let Some(screen) = self.bars.iter().find(|b| &b.output == out).map(|b| b.wall.size) else { return HashSet::new() };
        let rects: Vec<(f64, f64, f64, f64)> = self.widgets.iter().filter(|w| &w.output == out).map(|w| {
            let (bw, bh) = (w.boxed.0 as f64, w.boxed.1 as f64);
            let x = (w.spec.x * screen.0 as f64).clamp(0.0, (screen.0 as f64 - bw).max(0.0));
            let y = (w.spec.y * screen.1 as f64).clamp(0.0, (screen.1 as f64 - bh).max(0.0));
            (x, y, x + bw, y + bh)
        }).collect();
        let (cw, ch) = deskicons::cell(size);
        let mut out = HashSet::new();
        for c in 0..grid.0 { for r in 0..grid.1 {
            let (px, py) = (origin.0 as f64 + (c * cw) as f64, origin.1 as f64 + (r * ch) as f64);
            let (ax, bx, ay, by) = (px + cw as f64 * 0.2, px + cw as f64 * 0.8, py + 6.0, py + ch as f64 - 10.0);
            let area = (bx - ax) * (by - ay);
            if rects.iter().any(|&(x0, y0, x1, y1)| ((bx.min(x1) - ax.max(x0)).max(0.0) * (by.min(y1) - ay.max(y0)).max(0.0)) >= area * 0.25) { out.insert((c, r)); }
        } }
        out
    }

    /// The widgets cover other cells than when the icons were last laid out (one was moved, added
    /// or resized; at the start they come after the icons). Not while one is held in the editor
    pub(crate) fn icons_widgets_moved(&self) -> bool {
        let Some(out) = self.icons.out.clone() else { return false };
        if self.widedit_holding() || self.icons.press.is_some() { return false; }
        self.icon_cells_under_widgets(&out, self.icons.origin, self.icons.grid, self.icons.size) != self.icons.shut
    }

    /// every icon's surface where its cell is: made if it has none yet, moved if it's elsewhere
    fn icons_layout(&mut self) {
        let Some(out) = self.icons.out.clone() else { return };
        let size = deskicons::cell(self.icons.size);
        let want: Vec<(String, (i32, i32))> = self.icons.items.iter().map(|it| (it.key.clone(), self.icons.pos(it.cell))).collect();
        let mut new = false;
        for (key, at) in want {
            match self.icons.surfs.iter_mut().find(|s| s.key == key) {
                Some(s) => if s.at != at { s.at = at; s.layer.set_margin(at.1, 0, 0, at.0); s.layer.commit(); },
                None => {
                    let layer = self.icon_layer(&out, at, size, false);
                    new = true;
                    self.icons.surfs.push(IconSurf { key, layer, pool: None, at, configured: false, drawn: String::new() });
                }
            }
        }
        // (they lie over the carpet, having come after it)
        if new { self.carpet_raise(); }
    }

    pub(crate) fn icons_draw_all(&mut self) { for k in 0..self.icons.surfs.len() { self.draw_icon(k); } self.draw_carpet(); }
    /// the colours or the icon theme changed: every icon pictured anew
    pub(crate) fn icons_restyle(&mut self) {
        deskicons::forget_theme();
        for s in &mut self.icons.surfs { s.drawn.clear(); }
        self.icons_draw_all();
        if self.icons.carpet.is_some() { self.sync_icons(); }
    }
    fn draw_icon_of(&mut self, key: &str) { if let Some(k) = self.icons.surfs.iter().position(|s| s.key == key) { self.draw_icon(k); } }

    fn draw_icon(&mut self, k: usize) {
        if self.lock_covers() { return; }
        let ic = &mut self.icons;
        let Some(sf) = ic.surfs.get_mut(k) else { return };
        if !sf.configured { return; }
        let Some(it) = ic.items.iter().find(|i| i.key == sf.key) else { return };
        let dragged = ic.press.as_ref().is_some_and(|p| p.moved && (p.key == sf.key || ic.sel.contains(&sf.key)));
        let look = deskicons::Look { hover: ic.hover.as_deref() == Some(sf.key.as_str()) && !dragged, selected: ic.sel.contains(&sf.key), faint: dragged };
        let thumb = ic.thumbs.get(&sf.key);
        let full = ic.trash_full && it.kind == Kind::Trash;
        let want = format!("{:?} {:?} {} {look:?} {full} {}", it.kind, it.label, it.icon, thumb.is_some());
        if sf.drawn == want { return; }
        let _prof = crate::prof::Span::new("draw_icon");
        let (cw, ch) = deskicons::cell(ic.size);
        let (w, h) = ((cw as i32) * ic.scale, (ch as i32) * ic.scale);
        let pool = match &mut sf.pool { Some(p) => p, None => { let Ok(p) = SlotPool::new((w * h * 4 * 2) as usize, &self.shm) else { return }; sf.pool.insert(p) } };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        deskicons::paint(&mut self.painter, canvas, w as u32, h as u32, ic.scale as f32, it, ic.size, look, full, thumb);
        sf.drawn = want;
        let s = sf.layer.wl_surface();
        s.set_buffer_scale(ic.scale);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { sf.layer.commit(); }
    }

    /// the copies of the held icons that follow the pointer: each drawn once it may be
    /// (only the one held had a copy: of several selected, the others stayed where they were,
    /// faint, and nothing showed that they came along)
    fn draw_icon_ghost(&mut self) {
        let ic = &mut self.icons;
        let Some(p) = ic.press.as_mut() else { return };
        let (cw, ch) = deskicons::cell(ic.size);
        let (w, h) = ((cw as i32) * ic.scale, (ch as i32) * ic.scale);
        for (g, _) in p.ghosts.iter_mut().filter(|(g, _)| g.configured && g.drawn.is_empty()) {
            let Some(it) = ic.items.iter().find(|i| i.key == g.key) else { continue };
            let pool = match &mut g.pool { Some(p) => p, None => { let Ok(p) = SlotPool::new((w * h * 4 * 2) as usize, &self.shm) else { continue }; g.pool.insert(p) } };
            let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            let look = deskicons::Look { hover: false, selected: true, faint: false };
            deskicons::paint(&mut self.painter, canvas, w as u32, h as u32, ic.scale as f32, it, ic.size, look, ic.trash_full && it.kind == Kind::Trash, ic.thumbs.get(&g.key));
            g.drawn = "1".into();
            let s = g.layer.wl_surface();
            s.set_buffer_scale(ic.scale);
            s.damage_buffer(0, 0, w, h);
            if buffer.attach_to(s).is_ok() { g.layer.commit(); }
        }
    }

    /// the box as it is now, on its own surface (once that's been told the size asked for)
    fn draw_icon_band(&mut self) { self.band_draw(false); }

    /// The selection's box (`leaving`: the one let go, on its way out). Its corners are the
    /// system's (Roundness, the style's own cut), and it comes and goes softly: it was a plain
    /// square that was there at once and gone at once
    fn band_draw(&mut self, leaving: bool) {
        let sc = self.icons.scale.max(1);
        let accent = self.painter.colors.accent;
        let (bd, a) = if leaving {
            let Some((bd, since, a0)) = self.icons.band_out.as_mut() else { return };
            let a = *a0 * (1.0 - fade(*since, BAND_OUT));
            (bd, a)
        } else {
            let Some(bd) = self.icons.band.as_mut() else { return };
            let a = fade(bd.born, BAND_IN);
            (bd, a)
        };
        let (x, y, bw, bh) = bd.req;
        if bd.conf != (bw, bh) { return; }
        let Some(g) = bd.surf.as_mut().filter(|g| g.configured) else { return };
        let _prof = crate::prof::Span::new("draw_icon_band");
        let (w, h) = (bw as i32 * sc, bh as i32 * sc);
        let pool = match &mut g.pool { Some(p) => p, None => { let Ok(p) = SlotPool::new((w * h * 4 * 2).max(4096) as usize, &self.shm) else { return }; g.pool.insert(p) } };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            let (mut fill, mut line) = (accent, accent);
            fill.set_alpha(0.22 * a); line.set_alpha(0.85 * a);
            let (fw, fh) = (w as f32, h as f32);
            let t = sc as f32;
            let r = crate::draw::radius().min(16.0) * t;
            crate::draw::Painter::outlined_plain(&mut pm, 0.0, 0.0, fw, fh, r, fill, t, line);
        }
        if g.at != (x, y) { g.at = (x, y); g.layer.set_margin(y, 0, 0, x); }
        let sf = g.layer.wl_surface();
        sf.set_buffer_scale(sc);
        sf.damage_buffer(0, 0, w, h);
        if buffer.attach_to(sf).is_ok() { g.layer.commit(); }
    }

    /// the box let go: it fades away where it is (at once with animations off)
    fn icon_band_end(&mut self) {
        let Some(bd) = self.icons.band.take() else { return };
        if bd.surf.is_none() || !crate::draw::motion().on { return; }
        let a = fade(bd.born, BAND_IN);
        self.icons.band_out = Some((bd, Instant::now(), a));
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(FRAME * 2), |_, _, app: &mut App| {
            let Some((_, since, _)) = &app.icons.band_out else { return calloop::timer::TimeoutAction::Drop };
            if fade(*since, BAND_OUT) >= 1.0 { app.icons.band_out = None; return calloop::timer::TimeoutAction::Drop; }
            app.band_draw(true);
            calloop::timer::TimeoutAction::ToDuration(FRAME * 2)
        });
    }

    /// the box's corner at (x, y) on the icons' screen: what it touches selected, its surface
    /// made (past a few pixels), its picture due at the next frame
    fn icon_band_to(&mut self, x: f64, y: f64) {
        let Some(out) = self.icons.out.clone() else { return };
        let Some(bd) = self.icons.band.as_mut() else { return };
        bd.at = (x, y);
        let (dx, dy) = (bd.at.0 - bd.from.0, bd.at.1 - bd.from.1);
        if bd.surf.is_none() && dx * dx + dy * dy <= 36.0 { return; }
        let r = band_rect(bd);
        if bd.surf.is_none() {
            let layer = self.icon_layer_on(&out, (r.0, r.1), (r.2, r.3), true, Layer::Bottom);
            let bd = self.icons.band.as_mut().unwrap();
            bd.req = r;
            bd.born = Instant::now();
            bd.surf = Some(IconSurf { key: String::new(), layer, pool: None, at: (r.0, r.1), configured: false, drawn: String::new() });
            // (it comes in softly: drawn on until it's all there, the pointer moving or not)
            if crate::draw::motion().on {
                let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(FRAME * 2), |_, _, app: &mut App| {
                    let Some(bd) = &app.icons.band else { return calloop::timer::TimeoutAction::Drop };
                    let done = fade(bd.born, BAND_IN) >= 1.0;
                    app.draw_icon_band();
                    if done { calloop::timer::TimeoutAction::Drop } else { calloop::timer::TimeoutAction::ToDuration(FRAME * 2) }
                });
            }
        }
        let ic = &self.icons;
        let bd = ic.band.as_ref().unwrap();
        let (x0, x1, y0, y1) = (bd.from.0.min(bd.at.0), bd.from.0.max(bd.at.0), bd.from.1.min(bd.at.1), bd.from.1.max(bd.at.1));
        let (cw, ch) = deskicons::cell(ic.size);
        // (an icon's picture and name, not the whole of its cell)
        let sel: HashSet<String> = ic.items.iter().filter(|it| {
            let (px, py) = ic.pos(it.cell);
            let (ax, bx, ay, by) = (px as f64 + cw as f64 * 0.2, px as f64 + cw as f64 * 0.8, py as f64 + 6.0, py as f64 + ch as f64 - 10.0);
            ax < x1 && bx > x0 && ay < y1 && by > y0 && !ic.hidden(it.cell)
        }).map(|it| it.key.clone()).collect();
        if sel != ic.sel { self.icons.sel = sel; self.icons_draw_all(); }
        // (at once, but not more often than a 240 Hz screen shows: a mouse tells its moves up to 1000 times a second)
        let bd = self.icons.band.as_mut().unwrap();
        if bd.due { return; }
        let wait = FRAME.saturating_sub(bd.last.elapsed());
        if wait.is_zero() { self.icon_band_tick(); return; }
        bd.due = true;
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(wait), |_, _, app: &mut App| { app.icon_band_tick(); calloop::timer::TimeoutAction::Drop });
    }

    /// the box's surface to where the box is now: resized (drawn once Hyprland says so) or moved and drawn
    fn icon_band_tick(&mut self) {
        let Some(bd) = self.icons.band.as_mut() else { return };
        bd.due = false;
        let r = band_rect(bd);
        // (a new size asked for and not yet given: drawn when it is, and caught up then)
        if bd.conf != (bd.req.2, bd.req.3) { return; }
        let Some(g) = bd.surf.as_mut() else { return };
        bd.last = Instant::now();
        if (r.2, r.3) != (bd.req.2, bd.req.3) {
            bd.req = r;
            g.at = (r.0, r.1);
            g.layer.set_size(r.2, r.3);
            g.layer.set_margin(r.1, 0, 0, r.0);
            g.layer.commit();
            return;
        }
        if r != bd.req { bd.req = r; self.draw_icon_band(); }
    }

    /// a surface of the icons' told its size: drawn. Whether it was one of theirs
    pub(crate) fn icon_configure(&mut self, layer: &LayerSurface, c: &LayerSurfaceConfigure) -> bool {
        if let Some(k) = self.icons.surfs.iter().position(|s| &s.layer == layer) {
            let s = &mut self.icons.surfs[k];
            s.configured = true;
            s.drawn.clear();
            self.draw_icon(k);
            return true;
        }
        if self.carpet_configure(layer) { return true; }
        if let Some((g, _)) = self.icons.press.as_mut().and_then(|p| p.ghosts.iter_mut().find(|(g, _)| &g.layer == layer)) {
            g.configured = true;
            g.drawn.clear();
            self.draw_icon_ghost();
            return true;
        }
        if let Some(bd) = self.icons.band.as_mut().filter(|b| b.surf.as_ref().is_some_and(|g| &g.layer == layer)) {
            bd.conf = (c.new_size.0, c.new_size.1);
            if let Some(g) = bd.surf.as_mut() { g.configured = true; }
            self.draw_icon_band();
            // (the pointer went on while the size was asked for)
            self.icon_band_tick();
            return true;
        }
        if let Some((bd, _, _)) = self.icons.band_out.as_mut().filter(|(b, _, _)| b.surf.as_ref().is_some_and(|g| &g.layer == layer)) {
            bd.conf = (c.new_size.0, c.new_size.1);
            bd.req = (bd.req.0, bd.req.1, c.new_size.0, c.new_size.1);
            if let Some(g) = bd.surf.as_mut() { g.configured = true; }
            self.band_draw(true);
            return true;
        }
        if let Some(r) = &mut self.icons.rename {
            if &r.p.cover == layer { crate::fill_cover(&mut r.p, c); return true; }
            if &r.p.layer == layer { r.p.configured = true; self.draw_icon_rename(); return true; }
        }
        false
    }
    /// the compositor took one of their surfaces away (its screen went)
    pub(crate) fn icon_closed(&mut self, layer: &LayerSurface) {
        self.icons.surfs.retain(|s| &s.layer != layer);
        self.carpet_closed(layer);
        if self.icons.band.as_ref().is_some_and(|b| b.surf.as_ref().is_some_and(|g| &g.layer == layer)) { self.icons.band = None; }
        if self.icons.band_out.as_ref().is_some_and(|(b, _, _)| b.surf.as_ref().is_some_and(|g| &g.layer == layer)) { self.icons.band_out = None; }
        if self.icons.rename.as_ref().is_some_and(|r| &r.p.layer == layer || &r.p.cover == layer) { self.icons.rename = None; }
    }

    /// the folder changed, or a picture file's small picture is ready
    pub(crate) fn icon_msg(&mut self, m: deskicons::Msg) {
        match m {
            deskicons::Msg::Changed => { if self.icons.press.as_ref().is_none_or(|p| !p.moved) { self.sync_icons(); } else { self.icons.missed = true; } }
            deskicons::Msg::Thumb(key, stamp, px, v) => {
                if self.icons.asked.get(&key) != Some(&stamp) { return; }
                if px == 0 { if self.icons.thumbs.remove(&key).is_some() { if let Some(sf) = self.icons.surfs.iter_mut().find(|s| s.key == key) { sf.drawn.clear(); } self.draw_icon_of(&key); } return; }
                if px != self.icons.size * self.icons.scale.max(1) as u32 { return; }
                let Some(pm) = tiny_skia::IntSize::from_wh(px, px).and_then(|sz| Pixmap::from_vec(v, sz)) else { return };
                self.icons.thumbs.insert(key.clone(), pm);
                // (drawn anew: a picture replaced by another had one before too, and the check
                // that a redraw's needed saw nothing new (#289))
                if let Some(sf) = self.icons.surfs.iter_mut().find(|s| s.key == key) { sf.drawn.clear(); }
                self.draw_icon_of(&key);
            }
            deskicons::Msg::Left(paths) => {
                for it in &self.icons.items { if paths.contains(&it.path) { self.icons.sel.insert(it.key.clone()); } }
                self.icons_draw_all();
            }
        }
    }

    /// A pointer event on the icons (or on the box a name is typed in); whether it was theirs.
    /// A left click on the wallpaper lets go of what was selected, and is left to the wallpaper
    pub(crate) fn icon_pointer(&mut self, e: &PointerEvent) -> bool {
        let id = e.surface.id();
        // (a press while a drag still waits for its end (Hyprland's word never came): it ends there)
        if matches!(e.kind, PointerEventKind::Press { .. }) && (self.icons.press.as_ref().is_some_and(|p| p.moved) || self.icons.band.is_some()) { self.icon_up(); }
        if let Some(r) = &self.icons.rename {
            // (a click outside the box: the name as typed is taken)
            if r.p.cover.wl_surface().id() == id { if let PointerEventKind::Press { .. } = e.kind { self.icon_rename_end(true); } return true; }
            if r.p.layer.wl_surface().id() == id { return true; }
        }
        if self.carpet_pointer(e) { return true; }
        let Some(k) = self.icons.surfs.iter().position(|s| s.layer.wl_surface().id() == id) else {
            // (the wallpaper of the icons' screen: a press lets go of what was selected, and
            // dragged from there it's a box that selects what it touches)
            let Some(b) = self.bars.iter().find(|b| b.wall.layer.wl_surface().id() == id) else { return false };
            if self.icons.out.as_ref() != Some(&b.output) || self.lock.is_some() || self.editor.is_some() { return false; }
            let size = b.wall.size;
            match e.kind {
                PointerEventKind::Press { button: 0x110, .. } => {
                    if !self.icons.sel.is_empty() { self.icons.sel.clear(); self.icons_draw_all(); }
                    self.icon_keys_off();
                    self.icons.band = Some(Band { from: e.position, at: e.position, surf: None, size, req: (0, 0, 0, 0), conf: (0, 0), due: false, last: Instant::now(), born: Instant::now() });
                    // (Hyprland: over an icon the pointer is the icon's, and the box would end. Where
                    // the pointer is comes from Hyprland, and the box ends when the button really comes up)
                    if crate::hypr::here() { self.icon_hold_watch(); }
                }
                PointerEventKind::Motion { .. } if self.icons.band.is_some() => {
                    if !crate::hypr::here() { self.icon_band_to(e.position.0, e.position.1); }
                    return self.icons.band.as_ref().is_some_and(|b| b.surf.is_some());
                }
                PointerEventKind::Release { button: 0x110, .. } | PointerEventKind::Leave { .. } if self.icons.band.is_some() => {
                    // (Hyprland: the pointer going over an icon, the button still held, comes as a
                    // Leave and a release that didn't happen. The box ends at the real one: icon_up)
                    if crate::hypr::here() { return false; }
                    self.icon_band_end();
                }
                _ => {}
            }
            return false;
        };
        if self.lock.is_some() { return true; }
        let key = self.icons.surfs[k].key.clone();
        let (x, y) = e.position;
        // (Ctrl is known only while the keyboard is the shell's: a menu of its open)
        let ctrl = self.ctrl && self.kb_on.is_some();
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                // (held: past a few pixels it's a drag, and its copy follows from then on)
                if self.icons.press.as_ref().is_some_and(|p| p.key == key) {
                    // (Hyprland: where it is comes from Hyprland itself, icon_poll)
                    if !crate::hypr::here() { self.icon_drag_to(k, x, y); }
                    return true;
                }
                if self.icons.press.is_none() && self.icons.hover.as_deref() != Some(key.as_str()) {
                    let was = self.icons.hover.replace(key.clone());
                    if let Some(w) = was { self.draw_icon_of(&w); }
                    self.draw_icon(k);
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.icons.press.is_none() && self.icons.hover.as_deref() == Some(key.as_str()) { self.icons.hover = None; self.draw_icon(k); }
            }
            PointerEventKind::Press { button: 0x110, .. } => {
                if ctrl { if !self.icons.sel.remove(&key) { self.icons.sel.insert(key.clone()); } }
                else if !self.icons.sel.contains(&key) { self.icons.sel = HashSet::from([key.clone()]); }
                let twice = !ctrl && self.icons.clicked.as_ref().is_some_and(|(k2, t)| *k2 == key && t.elapsed() < Duration::from_millis(450));
                if twice {
                    self.icons.clicked = None;
                    self.icons.sel = HashSet::from([key.clone()]);
                    self.icon_open_chosen();
                } else {
                    self.icons.clicked = Some((key.clone(), Instant::now()));
                    self.icons.press = Some(Press { key, from: (x, y), at: (x, y), moved: false, ghosts: Vec::new() });
                    if crate::hypr::here() { self.icon_hold_watch(); }
                }
                self.icons_draw_all();
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                // (Hyprland: the pointer gone off the icon dragged, Hyprland says the button came up
                // though it's still held. The drag goes on, and ends when it really does (icon_up))
                if crate::hypr::here() && self.icons.press.as_ref().is_some_and(|p| p.moved) { return true; }
                if crate::hypr::here() { crate::hypr::eval("if MonolithDesk then MonolithDesk.iconHeld = nil end"); }
                if let Some(p) = self.icons.press.take() {
                    // (the keyboard asked for once the button's up: asked as it went down, Hyprland
                    // let go of the press at once, and an icon could be dragged only on a second try)
                    if !self.icons.sel.is_empty() { self.icon_keys_on(&p.key); }
                    if p.moved { self.icon_drop(&p, k); }
                    // (one of several selected, clicked and not moved: it alone is selected now)
                    else if !ctrl && self.icons.sel.len() > 1 { self.icons.sel = HashSet::from([key]); }
                    self.icons_draw_all();
                }
            }
            PointerEventKind::Press { button: 0x111, .. } => {
                if !self.icons.sel.contains(&key) { self.icons.sel = HashSet::from([key]); }
                self.icons_draw_all();
                let at = self.icons.surfs[k].at;
                self.open_icon_menu(at.0 as f64 + x, at.1 as f64 + y, false);
            }
            _ => {}
        }
        true
    }

    /// the held icon's pointer at (x, y) on its own surface: past a few pixels it's a drag, its
    /// copy made and following from then on
    fn icon_drag_to(&mut self, k: usize, x: f64, y: f64) {
        let Some(key) = self.icons.surfs.get(k).map(|s| s.key.clone()) else { return };
        let at = self.icons.surfs[k].at;
        let Some(out) = self.icons.out.clone() else { return };
        let size = deskicons::cell(self.icons.size);
        let Some(start) = self.icons.press.as_mut().filter(|p| p.key == key).map(|p| { p.at = (x, y); let (dx, dy) = (x - p.from.0, y - p.from.1); !p.moved && dx * dx + dy * dy > 36.0 }) else { return };
        if start {
            // (the one held, then the others selected that can be seen: each its own copy, made
            // last first so the held one's lies on top)
            let ic = &self.icons;
            let mut who: Vec<(String, (i32, i32))> = vec![(key.clone(), at)];
            who.extend(ic.items.iter().filter(|it| it.key != key && ic.sel.contains(&it.key) && !ic.hidden(it.cell)).filter_map(|it| ic.surfs.iter().find(|s| s.key == it.key).map(|s| (it.key.clone(), s.at))).take(GHOSTS - 1));
            let mut ghosts: Vec<(IconSurf, (i32, i32))> = who.into_iter().rev().map(|(key, home)| {
                let layer = self.icon_layer(&out, home, size, true);
                (IconSurf { key, layer, pool: None, at: home, configured: false, drawn: String::new() }, home)
            }).collect();
            ghosts.reverse();
            let p = self.icons.press.as_mut().unwrap();
            p.moved = true;
            p.ghosts = ghosts;
            self.icons.clicked = None;
            self.icons_draw_all();
        }
        if let Some(p) = self.icons.press.as_mut().filter(|p| p.moved) {
            let by = ((x - p.from.0).round() as i32, (y - p.from.1).round() as i32);
            for (g, home) in p.ghosts.iter_mut() {
                let to = (home.0 + by.0, home.1 + by.1);
                if g.at != to { g.at = to; g.layer.set_margin(to.1, 0, 0, to.0); g.layer.commit(); }
            }
        }
        if self.icons.press.as_ref().is_some_and(|p| p.moved) { self.carpet_near(at.0 as f64 + x, at.1 as f64 + y); }
        // (held over the AppImages window: it lights up as for files from a file manager)
        if self.icons.press.as_ref().is_some_and(|p| p.moved) {
            let over = matches!(self.icon_over_menu(&out, (at.0 as f64 + x, at.1 as f64 + y)), Some(crate::DropTo::AppImages));
            if self.appimg_win.as_ref().is_some_and(|w| w.st.drop_hover != over) {
                if let Some(w) = &mut self.appimg_win { w.st.drop_hover = over; }
                self.draw_appimages();
            }
        }
    }

    /// An icon held at (x, y) on its screen: the menu or widget of the shell's under it that takes
    /// files (the AppImages window, a Convert widget). Icons are moved by the shell itself, not
    /// handed to the compositor as a file manager's are, so nothing told those it was over them:
    /// an AppImage on the desktop couldn't be dragged into the AppImages window
    fn icon_over_menu(&self, out: &wl_output::WlOutput, at: (f64, f64)) -> Option<crate::DropTo> {
        let inside = |r: Option<(i32, i32, i32, i32)>| r.is_some_and(|(x, y, w, h)| at.0 >= x as f64 && at.1 >= y as f64 && at.0 < (x + w) as f64 && at.1 < (y + h) as f64);
        if let Some(w) = self.appimg_win.as_ref().filter(|w| w.p.closing.is_none() && &w.p.output == out) {
            if inside(self.placed_rect(out, &w.p.layer)) { return Some(crate::DropTo::AppImages); }
        }
        self.widgets.iter().find(|w| matches!(w.spec.kind.as_str(), "convert" | "download") && &w.output == out && inside(self.placed_rect(out, &w.layer))).map(|w| crate::DropTo::Convert(w.spec.id.clone()))
    }

    /// where a surface of the shell's is on its screen (left, top, wide, high), from what it was
    /// told (anchors, size, margins)
    fn placed_rect(&self, out: &wl_output::WlOutput, l: &crate::shadow::Placed) -> Option<(i32, i32, i32, i32)> {
        let b = self.bars.iter().find(|b| &b.output == out)?;
        let kept = match b.kept { Some(("top", z)) => (z, 0, 0, 0), Some(("right", z)) => (0, z, 0, 0), Some(("bottom", z)) => (0, 0, z, 0), Some(("left", z)) => (0, 0, 0, z), _ => (0, 0, 0, 0) };
        let link = l.link.borrow();
        let o = crate::shadow::origin(&link.place, (b.wall.size.0 as i32, b.wall.size.1 as i32), kept);
        Some((o.0, o.1, link.place.size.0 as i32, link.place.size.1 as i32))
    }

    /// Hyprland, an icon held: where the pointer is, asked of Hyprland (it tells the held icon only
    /// while the pointer is over it, so a drag stopped at its edge). Whether it's still held
    pub(crate) fn icon_poll(&mut self) -> bool {
        let Some(out) = self.icons.out.clone() else { return false };
        if self.icons.band.is_some() {
            let Some((ox, oy)) = self.outputs.info(&out).and_then(|i| i.logical_position) else { return true };
            let Some((cx, cy)) = crate::hypr::cursor_pos() else { return true };
            self.icon_band_to(cx - ox as f64, cy - oy as f64);
            return true;
        }
        if self.carpet_held() {
            let Some((ox, oy)) = self.outputs.info(&out).and_then(|i| i.logical_position) else { return true };
            if let Some((cx, cy)) = crate::hypr::cursor_pos() { self.carpet_poll(cx - ox as f64, cy - oy as f64); }
            return true;
        }
        let Some(key) = self.icons.press.as_ref().map(|p| p.key.clone()) else { return false };
        let Some(k) = self.icons.surfs.iter().position(|s| s.key == key) else { return false };
        let Some((ox, oy)) = self.outputs.info(&out).and_then(|i| i.logical_position) else { return true };
        let Some((cx, cy)) = crate::hypr::cursor_pos() else { return true };
        let at = self.icons.surfs[k].at;
        self.icon_drag_to(k, cx - ox as f64 - at.0 as f64, cy - oy as f64 - at.1 as f64);
        true
    }

    /// Hyprland: the button really came up (Desktop mode's script, `monolith msg desk iconUp`):
    /// a drag dropped where the pointer is
    pub(crate) fn icon_up(&mut self) {
        if self.icons.band.is_some() { self.icon_poll(); self.icon_band_end(); return; }
        if self.carpet_held() { self.icon_poll(); self.carpet_up(); return; }
        if !self.icons.press.as_ref().is_some_and(|p| p.moved) { return; }
        self.icon_poll();
        let Some(p) = self.icons.press.take() else { return };
        if let Some(k) = self.icons.surfs.iter().position(|s| s.key == p.key) { self.icon_drop(&p, k); }
        if !self.icons.sel.is_empty() { self.icon_keys_on(&p.key); }
        self.icons_draw_all();
    }

    /// Hyprland, the button held on an icon or the wallpaper: Desktop mode's script asked to say
    /// when it comes up, and where the pointer is asked for each frame meanwhile
    fn icon_hold_watch(&mut self) {
        crate::hypr::eval("if MonolithDesk then MonolithDesk.iconHeld = true end");
        // (as often as a 240 Hz screen shows a picture: every 16 ms looked like 30 frames a second there)
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(FRAME), |_, _, app: &mut App| {
            if app.icon_poll() { calloop::timer::TimeoutAction::ToDuration(FRAME) } else { calloop::timer::TimeoutAction::Drop }
        });
    }

    /// The held icons let go. Over a folder or the Trash (one that isn't being moved itself):
    /// into it. Elsewhere: each to the cell it's over, the others of the selection keeping
    /// their places beside it, a taken cell giving way to the nearest free one
    fn icon_drop(&mut self, p: &Press, k: usize) {
        let at = self.icons.surfs[k].at;
        self.icon_drop_now(p, k);
        self.carpet_dropped(at.0 as f64 + p.at.0, at.1 as f64 + p.at.1);
        if std::mem::take(&mut self.icons.missed) { self.sync_icons(); }
    }

    fn icon_drop_now(&mut self, p: &Press, k: usize) {
        // (let go over the AppImages window or a Convert widget: the files go to it, as files
        // from a file manager do; the icons keep their places)
        if let Some(out) = self.icons.out.clone() {
            let at = self.icons.surfs[k].at;
            if let Some(to) = self.icon_over_menu(&out, (at.0 as f64 + p.at.0, at.1 as f64 + p.at.1)) {
                let ic = &self.icons;
                let mut moving = ic.chosen();
                if let Some(held) = ic.item(&p.key) { if !moving.iter().any(|i| i.key == held.key) { moving.push(held.clone()); } }
                let files: Vec<String> = moving.iter().filter(|i| own(i)).map(|i| i.path.to_string_lossy().to_string()).collect();
                if let Some(w) = &mut self.appimg_win { w.st.drop_hover = false; }
                if !files.is_empty() {
                    match to {
                        crate::DropTo::AppImages => self.add_appimages(files),
                        crate::DropTo::Convert(item) => self.convert_dropped(&item, &files.join("\n")),
                        _ => {}
                    }
                }
                self.draw_appimages();
                return;
            }
        }
        let ic = &self.icons;
        let at = ic.surfs[k].at;
        let (cw, ch) = deskicons::cell(ic.size);
        let mid = (at.0 as f64 + (p.at.0 - p.from.0) + cw as f64 / 2.0, at.1 as f64 + (p.at.1 - p.from.1) + ch as f64 / 2.0);
        let target = ic.cell_at(mid.0, mid.1);
        let Some(held) = ic.item(&p.key).cloned() else { return };
        let moving: Vec<Item> = { let mut v = ic.chosen(); if !v.iter().any(|i| i.key == held.key) { v.push(held.clone()); } v };
        if let Some(into) = ic.items.iter().find(|i| i.cell == target && !moving.iter().any(|m| m.key == i.key) && matches!(i.kind, Kind::Folder | Kind::Trash) && i.key != ":more" && !ic.hidden(i.cell)).cloned() {
            let files: Vec<std::path::PathBuf> = moving.iter().filter(|i| own(i)).map(|i| i.path.clone()).collect();
            if into.kind == Kind::Trash { deskicons::trash_files(files); }
            else {
                // (nothing is ever written over: a name the folder already has stays on the desktop;
                // a folder on another drive too, and what didn't go is said (it failed unsaid, #283))
                let dir = into.path.clone();
                std::thread::spawn(move || crate::drop_problems(&crate::put_into(&files, &dir, false)));
            }
            self.sync_icons();
            return;
        }
        let (dc, dr) = (target.0 as i64 - held.cell.0 as i64, target.1 as i64 - held.cell.1 as i64);
        if (dc, dr) == (0, 0) { return; }
        let mut taken: HashSet<(u32, u32)> = ic.items.iter().filter(|i| !moving.iter().any(|m| m.key == i.key)).map(|i| i.cell).collect();
        let (cols, rows) = ic.grid;
        // (let go over the carpet: all of them under it, close together)
        let under = if ic.on_carpet(at.0 as f64 + p.at.0, at.1 as f64 + p.at.1) { ic.under() } else { HashSet::new() };
        let mut to: Vec<(String, (u32, u32))> = Vec::new();
        // (the one held first: it gets the cell it was let go over when that's free)
        for it in std::iter::once(&held).chain(moving.iter().filter(|m| m.key != held.key)) {
            let want = ((it.cell.0 as i64 + dc).clamp(0, cols as i64 - 1) as u32, (it.cell.1 as i64 + dr).clamp(0, rows as i64 - 1) as u32);
            // (where its corner is open first: there they're seen again when it's opened)
            let within = |bare: bool| -> Option<(u32, u32)> {
                let out: HashSet<(u32, u32)> = (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))).filter(|c| !under.contains(c) || taken.contains(c) || ic.shut.contains(c) || bare && ic.hidden(*c)).collect();
                deskicons::free_near(&out, if under.contains(&want) { want } else { target }, cols, rows)
            };
            let c = within(true).or_else(|| within(false));
            // (not under a widget: let go there it lay beneath it and couldn't be picked up again.
            // It lands beside the widget; only a desktop with no other room left puts it there)
            let open = || { let both: HashSet<(u32, u32)> = taken.union(&ic.shut).copied().collect(); deskicons::free_near(&both, want, cols, rows) };
            let Some(c) = c.or_else(open).or_else(|| deskicons::free_near(&taken, want, cols, rows)) else { continue };
            taken.insert(c);
            to.push((it.key.clone(), c));
        }
        for (key, c) in to { if let Some(it) = self.icons.items.iter_mut().find(|i| i.key == key) { it.cell = c; } }
        deskicons::save_cells(&self.icons.items);
        self.icons_layout();
    }

    /// what was opened isn't still shown picked (the bright box stayed until a click on the bare wallpaper)
    fn icon_open_chosen(&mut self) { for it in self.icons.chosen() { deskicons::open(&it); } self.icons_deselect(); }

    /// nothing selected any more (a window took the focus, the selection was opened)
    pub(crate) fn icons_deselect(&mut self) {
        if self.icons.sel.is_empty() || self.icons.press.is_some() || self.icons.rename.is_some() { return; }
        self.icons.sel.clear();
        self.icon_keys_off();
        self.icons_draw_all();
    }

    /// The icon clicked may have the keyboard (Delete, Enter, Escape, F2 on the selection). Only
    /// that one and only while something's selected: an icon that always could, Hyprland gave the
    /// keyboard to as it came, and windows opened after that came up without it
    fn icon_keys_on(&mut self, key: &str) {
        if self.icons.kb.as_deref() == Some(key) { return; }
        if !crate::hypr::here() { self.icons.kb = Some(key.to_string()); return; }
        self.icon_keys_off();
        // (Hyprland gives an on-demand surface the keyboard only when clicked, and this one is
        // asked as the click is: so the keyboard's taken at once, and on-demand once it's here
        // (icon_keys_here): a click on a window takes it from there)
        if let Some(sf) = self.icons.surfs.iter().find(|s| s.key == key) {
            sf.layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            sf.layer.commit();
            self.icons.kb = Some(key.to_string());
        }
    }

    /// the keyboard given back (the selection gone, a window in front)
    pub(crate) fn icon_keys_off(&mut self) {
        let Some(k) = self.icons.kb.take() else { return };
        if !crate::hypr::here() { return; }
        if let Some(sf) = self.icons.surfs.iter().find(|s| s.key == k) {
            sf.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            sf.layer.commit();
        }
    }

    /// Files dragged from an app (a file manager) over an icon: where they'd go. The Trash, Home or
    /// a folder take them; other icons don't
    pub(crate) fn icon_drop_into(&self, s: &smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface) -> Option<(String, crate::DropTo)> {
        let sf = self.icons.surfs.iter().find(|sf| sf.layer.wl_surface() == s)?;
        let it = self.icons.item(&sf.key)?;
        match it.kind {
            Kind::Trash => Some((it.key.clone(), crate::DropTo::Trash)),
            Kind::Home | Kind::Folder => Some((it.key.clone(), crate::DropTo::Into(it.path.clone()))),
            _ => None,
        }
    }

    /// the icon files are held over lit (or none)
    pub(crate) fn icon_drop_hover(&mut self, key: Option<String>) {
        if self.icons.hover == key { return; }
        let was = std::mem::replace(&mut self.icons.hover, key.clone());
        for k in [was, key].into_iter().flatten() {
            if let Some(i) = self.icons.surfs.iter().position(|sf| sf.key == k) { self.draw_icon(i); }
        }
    }

    /// the keyboard come to the icon that asked: on-demand from now on
    pub(crate) fn icon_keys_here(&mut self) {
        if !crate::hypr::here() { return; }
        let Some(k) = self.icons.kb.clone() else { return };
        if let Some(sf) = self.icons.surfs.iter().find(|s| s.key == k) {
            sf.layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            sf.layer.commit();
        }
    }

    /// whether a surface is the icon that has the keyboard
    pub(crate) fn icon_has_keys(&self, s: &smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface) -> bool {
        if !crate::hypr::here() { return self.icons.surfs.iter().any(|sf| sf.layer.wl_surface() == s); }
        self.icons.kb.as_ref().is_some_and(|k| self.icons.surfs.iter().any(|sf| &sf.key == k && sf.layer.wl_surface() == s))
    }

    /// a key on the selected icons: Delete to the Trash, Enter opens, Escape lets go, F2 renames
    pub(crate) fn icon_key(&mut self, e: &KeyEvent) {
        match e.keysym {
            Keysym::Delete | Keysym::KP_Delete => {
                let files: Vec<std::path::PathBuf> = self.icons.chosen().iter().filter(|i| own(i)).map(|i| i.path.clone()).collect();
                if files.is_empty() { return; }
                self.icons.sel.clear();
                self.icon_keys_off();
                self.icons_draw_all();
                deskicons::trash_files(files);
            }
            Keysym::Return | Keysym::KP_Enter => self.icon_open_chosen(),
            Keysym::Escape => { self.icons.sel.clear(); self.icon_keys_off(); self.icons_draw_all(); }
            Keysym::F2 => {
                let chosen = self.icons.chosen();
                if chosen.len() == 1 { let k = chosen[0].key.clone(); self.icon_rename_start(&k); }
            }
            _ => {}
        }
    }

    /// a menu of rows at a place on a screen (the desktop menu's look)
    pub(crate) fn open_rows_menu(&mut self, output: &wl_output::WlOutput, x: f64, y: f64, key: String, entries: Vec<tray::Entry>) {
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((1920, 1080));
        self.close_menus();
        let size = (menu::W, menu::desk_height(&entries));
        let left = (x.round() as i32).clamp(8, (screen.0 as i32 - size.0 as i32 - 8).max(8));
        let top = (y.round() as i32).clamp(8, (screen.1 as i32 - size.1 as i32 - 8).max(8));
        let mut p = self.make_panel(output, "monolith-native-menu", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::OnDemand);
        p.layer.set_exclusive_zone(-1);
        p.anim = draw::Anim::Drop;
        p.layer.set_margin(top, 0, 0, left);
        self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
        p.layer.commit();
        self.menu = Some(MenuWin { p, key, entries, rows: Vec::new(), hover: None, hold: None, hint: None });
    }

    /// the selected icons' menu at a place on their screen (`sure`: the Trash's "for good?")
    fn open_icon_menu(&mut self, x: f64, y: f64, sure: bool) {
        if self.lock.is_some() { return; }
        let Some(out) = self.icons.out.clone() else { return };
        let e = |id: i32, label: &str| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: None, depth: 0 };
        let off = |label: String| tray::Entry { id: menu::W_LABEL, label, enabled: false, separator: false, toggle: None, depth: 0 };
        let sep = || tray::Entry { id: 0, label: String::new(), enabled: false, separator: true, toggle: None, depth: 0 };
        let chosen = self.icons.chosen();
        let Some(first) = chosen.first() else { return };
        let files = chosen.iter().filter(|i| own(i)).count();
        let entries = if sure {
            let n = deskicons::trash_count();
            vec![off(if n == 1 { crate::i18n::trf("Delete {} item for good?", &[&n]) } else { crate::i18n::trf("Delete {} items for good?", &[&n]) }), e(menu::I_EMPTY_YES, "Delete them"), e(menu::I_KEEP, "Keep them")]
        } else if chosen.len() == 1 && first.kind == Kind::Trash {
            let mut v = vec![e(menu::I_OPEN, "Open")];
            if self.icons.trash_full { v.push(e(menu::I_EMPTY, "Empty the Trash")); }
            v
        } else {
            let mut v = vec![e(menu::I_OPEN, if chosen.len() > 1 { "Open all" } else { "Open" })];
            // (a shortcut's name is its own, inside its file: not the file's name to change)
            if chosen.len() == 1 && matches!(first.kind, Kind::Folder | Kind::File) && own(first) { v.push(e(menu::I_RENAME, "Rename")); }
            if files > 0 { v.extend([e(menu::I_COPY, "Copy"), sep(), e(menu::I_TRASH, "Move to the Trash")]); }
            v
        };
        self.icons.menu_at = Some((x, y));
        self.open_rows_menu(&out, x, y, "icons:".into(), entries);
    }

    /// what the desktop's own menu gains in Desktop mode (a right click on the wallpaper of the
    /// icons' screen): a folder made there, the folder opened, the icons put in order
    pub(crate) fn icon_desk_rows(&mut self, output: &wl_output::WlOutput, x: f64, y: f64) -> Vec<tray::Entry> {
        if self.icons.out.as_ref() != Some(output) { return Vec::new(); }
        self.icons.menu_at = Some((x, y));
        let e = |id: i32, label: &str| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: None, depth: 0 };
        vec![e(menu::I_NEW_FOLDER, "New folder"), e(menu::I_FOLDER, "Open the Desktop folder"), e(menu::I_SORT, "Sort the icons"), e(menu::I_CARPET, if self.icons.carpet.is_some() { "Roll up the carpet" } else { "Lay out a carpet" }), tray::Entry { id: 0, label: String::new(), enabled: false, separator: true, toggle: None, depth: 0 }]
    }

    pub(crate) fn icon_menu_pick(&mut self, id: i32) {
        let chosen = self.icons.chosen();
        let files: Vec<std::path::PathBuf> = chosen.iter().filter(|i| own(i)).map(|i| i.path.clone()).collect();
        match id {
            menu::I_OPEN => self.icon_open_chosen(),
            menu::I_RENAME => { if let Some(k) = chosen.first().map(|i| i.key.clone()) { self.icon_rename_start(&k); } }
            menu::I_CARPET | menu::I_CARPET_FOLD | menu::I_CARPET_NEXT => self.carpet_pick(id),
            menu::I_COPY => deskicons::copy(&files),
            menu::I_TRASH => deskicons::trash_files(files),
            menu::I_EMPTY => { if let Some((x, y)) = self.icons.menu_at { self.open_icon_menu(x, y, true); } }
            menu::I_EMPTY_YES => deskicons::empty_trash(),
            menu::I_FOLDER => deskicons::open_folder(&deskicons::folder()),
            menu::I_SORT => {
                // (no place kept any more: each in the folder's order, down from the top left)
                for it in &mut self.icons.items { it.cell = (u32::MAX, u32::MAX); }
                deskicons::save_cells(&[]);
                self.sync_icons();
            }
            menu::I_NEW_FOLDER => {
                let Some(name) = deskicons::new_folder(&deskicons::folder()) else { return };
                // (where the menu was opened, when that cell is free; its name asked for at once)
                if let Some((x, y)) = self.icons.menu_at {
                    let want = self.icons.cell_at(x, y);
                    let taken: HashSet<(u32, u32)> = self.icons.items.iter().map(|i| i.cell).collect();
                    if let Some(c) = deskicons::free_near(&taken, want, self.icons.grid.0, self.icons.grid.1) {
                        let mut all = self.icons.items.clone();
                        all.push(Item { key: name.clone(), path: deskicons::folder().join(&name), label: name.clone(), kind: Kind::Folder, icon: String::new(), cell: c });
                        deskicons::save_cells(&all);
                    }
                }
                self.sync_icons();
                self.icons.sel = HashSet::from([name.clone()]);
                self.icons_draw_all();
                self.icon_rename_start(&name);
            }
            _ => {}
        }
    }

    // ── a name typed anew ──

    fn icon_rename_start(&mut self, key: &str) {
        if let Some(mut r) = self.icons.rename.take() { r.p.gone(); }
        let (Some(it), Some(out)) = (self.icons.item(key).cloned(), self.icons.out.clone()) else { return };
        if !matches!(it.kind, Kind::Folder | Kind::File) { return; }
        let Some(at) = self.icons.surfs.iter().find(|s| s.key == key).map(|s| s.at) else { return };
        let screen = self.bars.iter().find(|b| b.output == out).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let (cw, _) = deskicons::cell(self.icons.size);
        // (over the name, as wide as a name needs)
        let left = (at.0 + cw as i32 / 2 - RENAME_W as i32 / 2).clamp(6, (screen.0 as i32 - RENAME_W as i32 - 6).max(6));
        let top = (at.1 + self.icons.size as i32 + 8).clamp(6, (screen.1 as i32 - RENAME_H as i32 - 6).max(6));
        self.close_menus();
        let p = self.make_panel(&out, "monolith-native-rename", Layer::Overlay, Anchor::TOP | Anchor::LEFT, (RENAME_W, RENAME_H), (0, 0), KeyboardInteractivity::Exclusive);
        p.layer.set_exclusive_zone(-1);
        p.layer.set_margin(top, 0, 0, left);
        p.layer.commit();
        // (a folder's name has no ending to keep)
        let cut = if it.kind == Kind::File { it.key.rfind('.').filter(|i| *i > 0).unwrap_or(it.key.len()) } else { it.key.len() };
        self.icons.rename = Some(Rename { key: key.to_string(), before: it.key[..cut].to_string(), after: it.key[cut..].to_string(), fresh: true, p });
    }

    /// the box shut: the name taken (when a file can have it), or left as it was
    fn icon_rename_end(&mut self, take: bool) {
        let Some(mut r) = self.icons.rename.take() else { return };
        if !take { r.p.gone(); return; }
        let Some(it) = self.icons.item(&r.key).cloned() else { r.p.gone(); return };
        let want = format!("{}{}", r.before, r.after);
        let Some(new) = deskicons::rename(&it.path, &want) else {
            // (the box stays with what was typed, and why it can't be is said: it shut, and the
            // name typed was lost (#286))
            let t = want.trim();
            let why = if t.is_empty() || t.contains('/') || t == "." || t == ".." || t.len() > 255 { "A file can't have that name" } else if it.path.with_file_name(t).exists() || it.path.with_file_name(t).is_symlink() { "There's already something called that" } else { "It couldn't be renamed" };
            crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr(why), t]).spawn());
            self.icons.rename = Some(r);
            self.draw_icon_rename();
            return;
        };
        r.p.gone();
        if new == it.key { return; }
        // (it stays in its cell under its new name)
        if let Some(i) = self.icons.items.iter_mut().find(|i| i.key == r.key) { i.key = new.clone(); }
        deskicons::save_cells(&self.icons.items);
        self.icons.surfs.retain(|s| s.key != r.key);
        self.sync_icons();
        self.icons.sel = HashSet::from([new]);
        self.icons_draw_all();
    }

    pub(crate) fn icon_renaming(&self) -> bool { self.icons.rename.is_some() }

    pub(crate) fn icon_rename_key(&mut self, e: &KeyEvent) {
        let ctrl = self.ctrl;
        let Some(r) = &mut self.icons.rename else { return };
        match e.keysym {
            Keysym::Return | Keysym::KP_Enter => { self.icon_rename_end(true); return; }
            Keysym::Escape => { self.icon_rename_end(false); return; }
            Keysym::BackSpace => { if r.fresh { r.before.clear(); } else { r.before.pop(); } }
            Keysym::Delete => { if r.fresh { r.before.clear(); } else if !r.after.is_empty() { r.after.remove(0); } }
            Keysym::Left => { if !r.fresh { if let Some(c) = r.before.pop() { r.after.insert(0, c); } } }
            Keysym::Right => { if let Some(c) = r.after.chars().next() { r.after.remove(0); r.before.push(c); } }
            Keysym::Home => { let b = std::mem::take(&mut r.before); r.after.insert_str(0, &b); }
            Keysym::End => { let a = std::mem::take(&mut r.after); r.before.push_str(&a); }
            _ => {
                let Some(t) = e.utf8.as_ref().filter(|t| !t.is_empty() && !t.chars().any(|c| c.is_control() || c == '/')) else { return };
                // (what's selected goes: counted without it, a 255-byte name took no letter (#287))
                let kept = if r.fresh { r.after.len() } else { r.before.len() + r.after.len() };
                if ctrl || kept + t.len() > 255 { return; }
                if r.fresh { r.before.clear(); }
                r.before.push_str(t);
            }
        }
        r.fresh = false;
        self.draw_icon_rename();
    }

    fn draw_icon_rename(&mut self) {
        let Some(r) = &mut self.icons.rename else { return };
        if !r.p.configured { return; }
        let sc = r.p.scale;
        let s = sc as f32;
        let (pw, ph) = (r.p.size.0 as i32 * sc, r.p.size.1 as i32 * sc);
        if r.p.pool.len() < (pw * ph * 4) as usize { r.p.pool.resize((pw * ph * 4) as usize).ok(); }
        let Ok((buffer, canvas)) = r.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, pw as u32, ph as u32) {
            let p = &mut self.painter;
            let (w, h) = (pw as f32, ph as f32);
            let (accent, text, panel) = (p.colors.accent, p.colors.text, p.colors.panel);
            draw::Painter::pill(&mut pm, 0.0, 0.0, w, h, 12.0 * s, accent);
            draw::Painter::pill(&mut pm, 1.5 * s, 1.5 * s, w - 3.0 * s, h - 3.0 * s, 10.5 * s, panel);
            let px = 13.0 * s;
            // (longer than the box: what's just before the caret shown, where the typing is)
            let (mut before, mut after) = (r.before.clone(), r.after.clone());
            let room = w - 28.0 * s;
            while p.width_k(&format!("{before}{after}"), px, 0) > room && after.chars().count() > 6 { after.pop(); }
            while p.width_k(&format!("{before}{after}"), px, 0) > room && before.chars().count() > 1 { before.remove(0); }
            let x = 14.0 * s;
            let bw = p.width_k(&before, px, 0);
            if r.fresh && !before.is_empty() {
                let mut a = accent; a.set_alpha(0.35);
                draw::Painter::pill(&mut pm, x - 3.0 * s, h / 2.0 - 11.0 * s, bw + 6.0 * s, 22.0 * s, 5.0 * s, a);
            }
            p.text_k(&mut pm, &before, x, h / 2.0, px, text, 0);
            p.text_k(&mut pm, &after, x + bw, h / 2.0, px, text, 0);
            if !r.fresh { draw::Painter::pill(&mut pm, (x + bw).round(), h / 2.0 - 9.0 * s, 1.5 * s, 18.0 * s, 0.75 * s, accent); }
        }
        let surf = r.p.layer.wl_surface();
        surf.set_buffer_scale(sc);
        surf.damage_buffer(0, 0, pw, ph);
        let surf = &surf.clone();
        r.p.shadow_frame(None, r.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(surf).is_ok() { r.p.layer.commit(); }
    }
}

/// how far a fade begun at `since` has come (0 to 1, eased; 1 at once with animations off)
fn fade(since: Instant, secs: f32) -> f32 {
    let m = crate::draw::motion();
    if !m.on { return 1.0; }
    let k = (since.elapsed().as_secs_f32() / (secs / m.speed).max(0.001)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// the box from where it was started to where the pointer is, on the screen (a pixel at least each way)
fn band_rect(bd: &Band) -> (i32, i32, u32, u32) {
    let (sw, sh) = (bd.size.0 as f64, bd.size.1 as f64);
    let x0 = bd.from.0.min(bd.at.0).clamp(0.0, sw - 1.0).round();
    let y0 = bd.from.1.min(bd.at.1).clamp(0.0, sh - 1.0).round();
    let x1 = bd.from.0.max(bd.at.0).clamp(0.0, sw).round();
    let y1 = bd.from.1.max(bd.at.1).clamp(0.0, sh).round();
    (x0 as i32, y0 as i32, ((x1 - x0) as u32).max(1), ((y1 - y0) as u32).max(1))
}
