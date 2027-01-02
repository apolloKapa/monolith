//! What the window shows. Everything here draws from the state in app.rs and asks for changes by
//! adding an `Action`; nothing is done to files from here.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, PointerButton, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use crate::app::{Action, App, Dialog, Pane, PaneId, Sh};
use crate::convert::{self, How, Target};
use crate::dir::{Entry, Place, SortBy};
use crate::mime::{self, Kind};
use crate::ops::Conflict;
use crate::settings::{Look as Way, View};
use crate::side_icons::{self, What};
use crate::theme::{self, Colours, Theme, alpha, mix};
use crate::{open, places, util};

mod menu;
use menu::ic;
use crate::i18n::{tr, trf};

const BAR: f32 = 46.0;
const TABS: f32 = 34.0;
const STATUS: f32 = 28.0;
const UV: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// the files being dragged
pub struct DragFiles(pub Vec<PathBuf>);

// ---- roundness and movement ----------------------------------------------------------------

/// eased: quick to start, gentle to stop
fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    1.0 - (1.0 - k).powi(3)
}

/// Monolith's easing curves (the shell's draw.rs): a cubic Bézier (x1, y1, x2, y2) at `x`
pub(crate) fn curve(c: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(c[0], c[2], mid) < x { lo = mid } else { hi = mid }
    }
    at(c[1], c[3], (lo + hi) / 2.0)
}
/// a move that goes a touch past and settles
const SPRING: [f32; 4] = [0.22, 1.0, 0.36, 1.1];
/// a quick start easing to rest
const OUT_CUBIC: [f32; 4] = [0.215, 0.61, 0.355, 1.0];

/// a value on its way somewhere over a set time along a curve (as the shell's Tween); sent
/// somewhere else on the way, it goes on from where it is
#[derive(Clone, Copy)]
struct Tw {
    from: f32,
    to: f32,
    at: f64,
    secs: f32,
    curve: [f32; 4],
}

/// how long things take here: 1 as they are, less when the shell's Animation speed is higher, 0
/// with its Animations off (theme::apply puts it in egui's own animation time)
fn pace(ctx: &egui::Context) -> f32 {
    ctx.global_style().animation_time / theme::MOVES
}

/// nothing moves: the shell's Animations off, or its No animations on
pub fn still(ctx: &egui::Context) -> bool { ctx.global_style().animation_time <= 0.0 }

/// egui's own easing over a set time: at once where nothing moves
pub trait Eases {
    fn ease_bool(&self, id: Id, on: bool, secs: f32) -> f32;
    fn ease_value(&self, id: Id, to: f32, secs: f32) -> f32;
}
impl Eases for egui::Context {
    fn ease_bool(&self, id: Id, on: bool, secs: f32) -> f32 { self.animate_bool_with_time(id, on, if still(self) { 0.0 } else { secs }) }
    fn ease_value(&self, id: Id, to: f32, secs: f32) -> f32 { self.animate_value_with_time(id, to, if still(self) { 0.0 } else { secs }) }
}

/// a loading ring; where nothing moves it stands still, and asks for no frames
fn spinner(ui: &Ui, size: f32, ink: Color32, rect: Rect) {
    if !still(ui.ctx()) {
        egui::Spinner::new().size(size).color(ink).paint_at(ui, rect);
        return;
    }
    let r = rect.height().min(rect.width()) / 2.0 - 2.0;
    let dots: Vec<egui::Pos2> = (0..=24).map(|i| rect.center() + r * egui::Vec2::angled(i as f32 / 24.0 * 240f32.to_radians())).collect();
    ui.painter().add(egui::Shape::line(dots, Stroke::new(3.0, ink)));
}
/// the usual size and colour (egui's own)
fn loading(ui: &mut Ui) {
    let (size, ink) = (ui.spacing().interact_size.y, ui.visuals().strong_text_color());
    spinner_here(ui, size, ink);
}
fn spinner_here(ui: &mut Ui, size: f32, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    spinner(ui, size, ink, rect);
}

/// how far along a bar with no amount known is (0 to 1): back and forth, the middle where nothing moves
fn to_and_fro(ui: &Ui) -> f32 {
    if still(ui.ctx()) { 0.5 } else { ((ui.input(|i| i.time) * 1.4).sin() * 0.5 + 0.5) as f32 }
}

/// a wheel's notch in pieces egui doesn't smooth (it eases anything 8 points or longer): the page is
/// where it goes to at once
pub fn wheel_at_once(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !still(ctx) { return; }
    let line = ctx.options(|o| o.input_options.line_scroll_speed);
    let old = std::mem::take(&mut raw.events);
    for e in old {
        let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, phase, source, modifiers } = e else { raw.events.push(e); continue };
        let all = delta * line;
        let n = (all.length() / 6.0).ceil().clamp(1.0, 200.0);
        for _ in 0..n as usize {
            raw.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: all / n, phase, source, modifiers });
        }
    }
}

fn tween(ctx: &egui::Context, id: Id, to: f32, secs: f32, c: [f32; 4]) -> f32 {
    let secs = secs * pace(ctx);
    let now = ctx.input(|i| i.time);
    let value = |t: &Tw| {
        let k = if t.secs <= 0.0 { 1.0 } else { ((now - t.at) as f32 / t.secs).clamp(0.0, 1.0) };
        (t.from + (t.to - t.from) * curve(t.curve, k), k < 1.0)
    };
    let mut t = ctx.data(|d| d.get_temp::<Tw>(id)).unwrap_or(Tw { from: to, to, at: now, secs: 0.0, curve: c });
    if t.to != to {
        t = Tw { from: value(&t).0, to, at: now, secs, curve: c };
    }
    ctx.data_mut(|d| d.insert_temp(id, t));
    let (v, moving) = value(&t);
    if moving {
        ctx.request_repaint();
    }
    v
}

/// how far a hover (or anything turned on or off) has come, 0 to 1: it fades rather than blinks
fn fade(ui: &Ui, id: Id, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, 0.14 * pace(ui.ctx()))
}

/// how far something that began at `at` has come in `secs`, eased (frames are asked for until then)
fn since(ctx: &egui::Context, at: f64, secs: f32) -> f32 {
    let secs = secs * pace(ctx);
    let k = if secs <= 0.0 { 1.0 } else { ((ctx.input(|i| i.time) - at) as f32 / secs).clamp(0.0, 1.0) };
    if k < 1.0 {
        ctx.request_repaint();
    }
    ease(k)
}

/// the theme's roundness for a thing this tall: the shell's (Theme.radius), a pill at most
fn round(t: &Theme, h: f32) -> CornerRadius {
    CornerRadius::same(t.corner(h).round() as u8)
}

/// what is a pill by its make (a switch, its knob, a slider's): one whatever the Roundness, as the
/// shell's are; square in a square style
fn pill(t: &Theme, h: f32) -> CornerRadius {
    CornerRadius::same(t.small(h / 2.0).round() as u8)
}

/// a card's edge: the style's frame (Terminal's thin accent line, Concrete's heavy ink), else faint
fn card_stroke(t: &Theme) -> Stroke {
    // (glass: its lit rim)
    if t.glass.is_some() && t.frame <= 0.0 { return Stroke::new(1.0, Color32::from_white_alpha(if t.dark { 46 } else { 150 })); }
    if t.frame > 0.0 { Stroke::new(t.frame, t.frame_colour) } else { Stroke::new(1.0, alpha(t.outline, 0.45)) }
}

/// what the cards on the window are filled with: solid, or in Liquid glass a film over what's behind
fn card_fill(t: &Theme) -> Color32 {
    if t.glass.is_some() { t.bg.gamma_multiply(0.42) } else { t.bg }
}

/// the style's hard shadow under a card (Concrete, Doodle): solid ink, down and to the right
fn hard_shadow(ui: &Ui, t: &Theme, rect: Rect, r: CornerRadius) {
    if t.hard_shadow > 0.0 {
        ui.painter().rect_filled(rect.translate(vec2(t.hard_shadow, t.hard_shadow)), r, t.text);
    }
}

/// a floating thing's shadow (dialogs, messages): soft, or the style's hard one
fn float_shadow(t: &Theme, soft: egui::Shadow) -> egui::Shadow {
    if t.hard_shadow > 0.0 {
        let h = t.hard_shadow.round().clamp(1.0, 12.0) as i8;
        egui::Shadow { offset: [h, h], blur: 0, spread: 0, color: t.text }
    } else {
        soft
    }
}

/// a card's (the folders, the details, the dialogs): rounder than what is in it
fn card_round(t: &Theme) -> CornerRadius {
    CornerRadius::same(t.card().round() as u8)
}

fn text_job(text: &str, size: f32, color: Color32, width: f32, rows: usize, center: bool) -> LayoutJob {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat { font_id: FontId::proportional(size), color, ..Default::default() });
    job.wrap = TextWrapping { max_width: width.max(8.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    if center {
        job.halign = Align::Center;
    }
    job
}

/// one line of text, cut short with … when it doesn't fit; its width
fn line(ui: &Ui, at: Pos2, text: &str, size: f32, color: Color32, width: f32, anchor: Align2) -> f32 {
    let g = ui.painter().layout_job(text_job(text, size, color, width, 1, false));
    let w = g.size().x;
    let p = anchor.align_size_within_rect(g.size(), Rect::from_min_max(at, at)).min;
    ui.painter().galley(p, g, color);
    w
}

fn icon(ui: &Ui, sh: &mut Sh, names: &[String], rect: Rect, tint: Color32) {
    icon_in(ui, sh, names, rect, tint, None);
}

/// an icon, in a colour of its own when given one (a highlight)
fn icon_in(ui: &Ui, sh: &mut Sh, names: &[String], rect: Rect, tint: Color32, colour: Option<Color32>) {
    let px = (rect.width() * ui.ctx().pixels_per_point()).round() as u32;
    let n: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    if let Some(id) = sh.icons.get_in(ui.ctx(), &n, px, colour.map(|c| [c.r(), c.g(), c.b()])) {
        ui.painter().image(id, rect, UV, tint);
    }
}

/// a thing's highlight colour (its icon is drawn in it)
fn highlight_of(sh: &Sh, e: &Entry) -> Option<Color32> {
    sh.marks.get(&e.path).and_then(|m| m.colour.as_deref()).and_then(crate::marks::colour_of)
}

fn entry_icons(sh: &Sh, e: &Entry) -> Vec<String> {
    let mut v = if e.is_dir { places::folder_icons(&e.path) } else { mime::db().icon_names(&e.mime) };
    // (an icon of its own: first)
    // (a name out of the icon sets is marked "!": looked for in every set, see icons::in_chain)
    if let Some(own) = sh.marks.get(&e.path).and_then(|m| m.icon.clone()) {
        v.insert(0, if own.starts_with('/') { own } else { format!("!{own}") });
    }
    v
}

/// things dropped somewhere: moved (Ctrl: copied, Ctrl+Shift: linked); dragged with the right
/// button, a menu asks which
fn drop_files(ui: &Ui, sh: &mut Sh, sources: Vec<PathBuf>, dest: PathBuf) {
    let m = ui.input(|i| i.modifiers);
    sh.drop_taken = true;
    // (from outside: moved or copied as the other app and the compositor agreed (its own keys))
    if let Some(moving) = sh.drop_moving.take() {
        // (from another drive: copied, as Thunar and Nautilus do; a move would empty that drive.
        // Each one by its own drive (a link by itself, not what it points to): a mix from a
        // search went all by the first one's (#120))
        use std::os::unix::fs::MetadataExt;
        let here = std::fs::metadata(&dest).map(|m| m.dev()).ok();
        let (near, far): (Vec<PathBuf>, Vec<PathBuf>) = sources.into_iter().partition(|f| moving && std::fs::symlink_metadata(f).map(|m| m.dev()).ok() == here && here.is_some());
        if !near.is_empty() {
            sh.act(Action::Transfer { sources: near, dest: dest.clone(), moving: true });
        }
        if !far.is_empty() {
            sh.act(Action::Transfer { sources: far, dest, moving: false });
        }
        return;
    }
    if sh.drag_secondary {
        let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or_default();
        sh.drop_ask = Some((sources, dest, at));
    } else if m.command && m.shift {
        sh.act(Action::MakeLinks(sources, dest));
    } else {
        sh.act(Action::Transfer { sources, dest, moving: !m.command });
    }
}

/// the small things on a thing's picture: its emblems (bottom right), its git state (bottom
/// left), shared (a folder shared on the network)
/// the colour a difference from the other side is marked in
fn diff_colour(t: &Theme, d: crate::compare::Diff) -> Color32 {
    // (colours of their own, not the accent: it may be white or grey)
    let _ = t;
    match d {
        crate::compare::Diff::Only => Color32::from_rgb(66, 165, 245),
        crate::compare::Diff::Size => Color32::from_rgb(255, 167, 38),
        crate::compare::Diff::Inside => Color32::from_rgb(240, 98, 146),
        crate::compare::Diff::Unsure => Color32::from_gray(176),
    }
}

/// side by side and compared: what differs from the other side, marked on its picture (a word
/// where there's room, else a dot in its colour)
fn diff_badge(ui: &Ui, t: &Theme, d: Option<&crate::compare::Diff>, pic: Rect) {
    let Some(&d) = d else { return };
    let c = diff_colour(t, d);
    if pic.width() >= 48.0 {
        // (dark words: the three colours are light)
        let ink = Color32::from_gray(18);
        let g = ui.painter().layout_no_wrap(d.said().to_string(), FontId::proportional(10.5), ink);
        let r = Rect::from_min_size(pos2(pic.center().x - g.size().x / 2.0 - 6.0, pic.top() - 4.0), g.size() + vec2(12.0, 4.0));
        ui.painter().rect_filled(r, round(t, r.height()), c);
        ui.painter().galley(r.min + vec2(6.0, 2.0), g, ink);
    } else {
        ui.painter().circle(pic.right_top() + vec2(-2.0, 2.0), 4.5, c, Stroke::new(1.5, t.bg));
    }
}

fn badges(ui: &Ui, sh: &mut Sh, pane_dir: Option<&Path>, e: &Entry, pic: Rect) {
    let side = (pic.width() * 0.42).clamp(10.0, 32.0);
    let mut names: Vec<String> = sh.marks.get(&e.path).map(|m| m.emblems.clone()).unwrap_or_default();
    if e.is_dir && sh.shares.iter().any(|s| s.path == e.path) {
        names.insert(0, "emblem-shared".into());
    }
    // (a link's badge always in sight, first: behind three of your own it wasn't shown (#382))
    if e.link {
        names.insert(0, if e.broken { "emblem-unreadable".into() } else { "emblem-symbolic-link".into() });
    }
    for (k, n) in names.iter().take(3).enumerate() {
        let r = Rect::from_min_size(pic.right_bottom() - vec2(side * (k as f32 + 1.0) - side * 0.2, side * 0.85), vec2(side, side));
        icon(ui, sh, &[n.clone(), "emblem-default".into()], r, Color32::WHITE);
    }
    if let Some(st) = pane_dir.and_then(|d| sh.repos.state(d, &e.path)).or_else(|| e.path.parent().and_then(|d| sh.repos.state(d, &e.path))) {
        let r = (pic.width() * 0.14).clamp(4.5, 9.0);
        let c = pic.left_bottom() + vec2(r * 0.9, -r * 0.9);
        ui.painter().circle(c, r, st.colour(), Stroke::new(1.5, sh.theme.bg));
        if r >= 7.0 {
            ui.painter().text(c, Align2::CENTER_CENTER, st.letter(), FontId::proportional(r * 1.3), Color32::WHITE);
        }
    }
}

/// a toolbar button: a glyph from the icon set
fn glyph(ui: &mut Ui, sh: &mut Sh, names: &[&str], tip: &str, enabled: bool, lit: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let t = &sh.theme;
    let r = round(t, 30.0);
    let on = fade(ui, resp.id.with("lit"), lit);
    let over = fade(ui, resp.id.with("hover"), enabled && resp.hovered());
    if on > 0.0 {
        ui.painter().rect_filled(rect, r, alpha(t.accent, 0.22 * on));
    }
    if over > 0.0 {
        let down = resp.is_pointer_button_down_on();
        ui.painter().rect_filled(rect, r, alpha(t.text, if down { 0.15 } else { 0.08 } * over));
    }
    let px = (16.0 * ui.ctx().pixels_per_point()).round() as u32;
    if let Some(id) = sh.icons.glyph(ui.ctx(), names, px) {
        ui.painter().image(id, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), UV, if enabled { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.35) });
    }
    // (the hand over one that can be pressed, as over the shell's own buttons)
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.on_hover_text(tip)
}

fn sort_menu(ui: &mut Ui, sh: &mut Sh) {
    ui.set_min_width(170.0);
    for by in SortBy::ALL {
        if menu::radio(ui, sh, sh.settings.sort == by, by.name()).clicked() {
            sh.settings.sort = by;
            sh.act(Action::Resort);
        }
    }
    menu::sep(ui);
    if menu::check(ui, sh, sh.settings.descending, tr("Backwards")).clicked() {
        sh.settings.descending = !sh.settings.descending;
        sh.act(Action::Resort);
    }
    if menu::check(ui, sh, sh.settings.folders_first, tr("Folders first")).clicked() {
        sh.settings.folders_first = !sh.settings.folders_first;
        sh.act(Action::Resort);
    }
}

fn quality_menu(ui: &mut Ui, sh: &mut Sh) {
    menu::sub(ui, sh, ic::NONE, tr("Quality"), |ui, sh| {
        ui.set_min_width(160.0);
        for (q, name) in [(0u8, tr("Smaller files")), (1, tr("Balanced")), (2, tr("Best quality"))] {
            if menu::radio(ui, sh, sh.settings.quality == q, name).clicked() {
                sh.settings.quality = q;
                sh.act(Action::Save);
            }
        }
    });
}

fn target_button(ui: &mut Ui, sh: &mut Sh, t: &Target) -> bool {
    match &t.missing {
        None => {
            let b = menu::item(ui, sh, ic::NONE, &t.label);
            match t.how.note() {
                Some(n) => b.on_hover_text(n).clicked(),
                None => b.clicked(),
            }
        }
        // (RAR without its program: not only greyed, pressed it says how to get it (#82))
        Some(why) if t.ext == "rar" => {
            if menu::Item::new(ic::NONE, &t.label).wants(tr("Get it…")).show(ui, sh).on_hover_text(why).clicked() {
                sh.act(Action::RarAsk);
                ui.close();
            }
            false
        }
        Some(why) => {
            // (greyed, and it says why when pointed at: the menu stays narrow)
            menu::Item::new(ic::NONE, &t.label).on(false).show(ui, sh).on_disabled_hover_text(why);
            false
        }
    }
}

fn kind_words(kind: Kind, n: usize) -> String {
    let (one, more) = match kind {
        Kind::Audio => (words!("{} sound file"), words!("{} sound files")),
        Kind::Video => (words!("{} video"), words!("{} videos")),
        Kind::Image => (words!("{} picture"), words!("{} pictures")),
        _ => (words!("{} document"), words!("{} documents")),
    };
    crate::i18n::count(n, one, more)
}

/// Properties → Rights: who may read and change them (owner, group, everyone else), the group,
/// running a file as a program, and the same for everything inside a folder
fn props_rights(ui: &mut Ui, t: &Theme, e: &[Entry], rights: &crate::app::RightsShared, asked: &mut bool, act: &mut Option<Action>) {
    // (a link: its rights are the rights of what it points to, which can be anywhere: a link put in a
    // shared folder to your ~/.ssh, its rights "changed" here, opened your keys to everyone. Looked
    // at before what it points to: a broken one left the tab blank (#489))
    if let Some(link) = e.iter().find(|x| x.link) {
        let to = std::fs::read_link(&link.path).map(|p| p.display().to_string()).unwrap_or_default();
        let gone = if std::fs::metadata(&link.path).is_err() { tr(" (which isn't there)") } else { "" };
        ui.label(egui::RichText::new(trf("“{}” is a link to {}{}: its rights are that one's. Open that to change them.", &[&link.name, &to, &gone])).color(t.dim));
        return;
    }
    // (every one of them looked at, not the first only (#487, #488); looked at once, on a worker,
    // and again after a change: each frame, a big selection froze the window (#492))
    let things: Vec<(PathBuf, String, bool)> = e.iter().map(|x| (x.path.clone(), x.name.clone(), x.is_dir)).collect();
    if !*asked {
        *asked = true;
        let (into, ctx, things) = (rights.clone(), ui.ctx().clone(), things.clone());
        std::thread::spawn(move || {
            *into.lock().unwrap() = Some(crate::app::look_at_rights(&things));
            ctx.request_repaint();
        });
    }
    let mut guard = rights.lock().unwrap();
    let Some(seen) = guard.as_ref() else {
        ui.horizontal(|ui| {
            loading(ui);
            ui.label(egui::RichText::new(tr("Looking at their rights…")).color(t.dim));
        });
        return;
    };
    let items = &seen.items;
    let Some(m) = items.first() else { return };
    let mode = m.mode;
    let me = unsafe { libc::geteuid() };
    let not_mine: Vec<&str> = items.iter().filter(|x| me != 0 && x.uid != me).map(|x| x.name.as_str()).collect();
    let mine = not_mine.is_empty();
    let dirs = items.iter().all(|x| x.is_dir);
    let any_dir = items.iter().any(|x| x.is_dir);
    let owners: std::collections::BTreeSet<u32> = items.iter().map(|x| x.uid).collect();
    let owner = if owners.len() == 1 { seen.users.get(&m.uid).cloned().unwrap_or_else(|| m.uid.to_string()) } else { tr("several people").into() };
    let note = match not_mine.as_slice() {
        [] => String::new(),
        [_] if items.len() == 1 => format!("  ({})", tr("not you: only they can change this")),
        [one] => format!("  ({})", trf("“{}” is not yours: only its owner can change it", &[one])),
        [one, ..] => format!("  ({})", trf("“{}” and {} more are not yours: only their owners can change them", &[one, &(not_mine.len() - 1)])),
    };
    ui.label(egui::RichText::new(trf("Owner: {}{}", &[&owner, &note])).color(t.dim));
    // (0 none, 1 read, 2 read and change, 3 something the menu can't say, as only change (#490))
    let level_of = |mode: u32, shift: u32| -> usize {
        let b = (mode >> shift) & 7;
        match (b & 4 != 0, b & 2 != 0) {
            (true, true) => 2,
            (false, true) => 3,
            (true, false) => 1,
            (false, false) => 0,
        }
    };
    let words: [&str; 3] = if dirs { [tr("Nothing"), tr("See what is in it"), tr("See and change what is in it")] } else { [tr("Nothing"), tr("Read it"), tr("Read and change it")] };
    // (each one that isn't as chosen, changed in a job with its progress; an error names the one,
    // and says how many were done)
    let mut change: Option<Vec<(PathBuf, String, Option<u32>, Option<u32>)>> = None;
    let set_all = |shift: u32, lvl: usize| -> Vec<(PathBuf, String, Option<u32>, Option<u32>)> {
        items
            .iter()
            .filter(|x| level_of(x.mode, shift) != lvl)
            .map(|x| {
                let bits: u32 = match (lvl, x.is_dir) {
                    (0, _) => 0,
                    (1, false) => 4,
                    (2, false) => 6,
                    (1, true) => 5,
                    _ => 7,
                };
                let keep_x = if x.is_dir { 0 } else { (x.mode >> shift) & 1 };
                (x.path.clone(), x.name.clone(), Some((x.mode & !(7 << shift)) | ((bits | keep_x) << shift)), None)
            })
            .collect()
    };
    let mut recurse = None;
    ui.add_enabled_ui(mine, |ui| {
        egui::Grid::new("rights").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            for (label, shift) in [(tr("The owner"), 6u32), (tr("The group"), 3), (tr("Everyone else"), 0)] {
                ui.label(egui::RichText::new(label).color(t.dim));
                let levels: std::collections::BTreeSet<usize> = items.iter().map(|x| level_of(x.mode, shift)).collect();
                let now = if levels.len() == 1 { levels.first().copied() } else { None };
                let shown = match now {
                    Some(3) => trf("Only change it ({})", &[&(0..3).map(|i| if (mode >> shift) & (4 >> i) != 0 { ['r', 'w', 'x'][i] } else { '-' }).collect::<String>()]),
                    Some(k) => words[k].to_string(),
                    None => tr("Not the same for all").into(),
                };
                egui::ComboBox::from_id_salt(("right", shift)).width(220.0).selected_text(shown).show_ui(ui, |ui| {
                    for (k, w) in words.iter().enumerate() {
                        if ui.selectable_label(now == Some(k), *w).clicked() && now != Some(k) {
                            change = Some(set_all(shift, k));
                        }
                    }
                });
                ui.end_row();
            }
            ui.label(egui::RichText::new(tr("Which group")).color(t.dim));
            let gids: std::collections::BTreeSet<u32> = items.iter().map(|x| x.gid).collect();
            let gid = (gids.len() == 1).then_some(m.gid);
            let gid_name = gid.map(|g| seen.groups.get(&g).cloned().unwrap_or_else(|| g.to_string()));
            egui::ComboBox::from_id_salt("group").width(220.0).selected_text(gid_name.unwrap_or_else(|| tr("Not the same for all").into())).show_ui(ui, |ui| {
                for (g, name) in &seen.mine {
                    if ui.selectable_label(gid == Some(*g), name).clicked() && gid != Some(*g) {
                        change = Some(items.iter().filter(|x| x.gid != *g).map(|x| (x.path.clone(), x.name.clone(), None, Some(*g))).collect());
                    }
                }
            });
            ui.end_row();
        });
        if !any_dir {
            let execs: std::collections::BTreeSet<bool> = items.iter().map(|x| x.mode & 0o100 != 0).collect();
            let mut exec = execs.contains(&true);
            if ui.add(egui::Checkbox::new(&mut exec, tr("Can be run as a program")).indeterminate(execs.len() > 1)).changed() {
                change = Some(
                    items
                        .iter()
                        .filter_map(|x| {
                            let new = if exec { x.mode | ((x.mode & 0o444) >> 2) | 0o100 } else { x.mode & !0o111 };
                            (new != x.mode).then(|| (x.path.clone(), x.name.clone(), Some(new), None))
                        })
                        .collect(),
                );
            }
        }
        if any_dir {
            ui.add_space(4.0);
            // (the folders only, and as the first folder is: a file picked beside them gave its
            // rights to all, or was changed with them (#491))
            let folders: Vec<&crate::app::RightsItem> = items.iter().filter(|x| x.is_dir).collect();
            let first = folders.first().map(|x| x.mode).unwrap_or(mode);
            let tip = if folders.len() == 1 { trf("Everything in “{}” gets its rights: files read/change as set (programs stay programs); folders can also be opened", &[&folders[0].name]) } else { trf("Everything in the {} folders gets the rights of the first: files read/change as set (programs stay programs); folders can also be opened", &[&folders.len()]) };
            if ui.button(tr("The same for everything inside")).on_hover_text(tip).clicked() {
                let lv = |shift: u32| level_of(first, shift).min(2);
                let f = |shift: u32| -> u32 { (match lv(shift) { 0 => 0, 1 => 4, _ => 6 }) << shift };
                let d = |shift: u32| -> u32 { (match lv(shift) { 0 => 0, 1 => 5, _ => 7 }) << shift };
                let files = f(6) | f(3) | f(0);
                let dirs = d(6) | d(3) | d(0);
                recurse = Some(Action::SetRights(folders.iter().map(|x| x.path.clone()).collect(), files, dirs, true));
            }
        }
    });
    let bits: String = (0..9).map(|i| if mode & (0o400 >> i) != 0 { ['r', 'w', 'x'][i % 3] } else { '-' }).collect();
    ui.label(egui::RichText::new(format!("{bits}  ({:o})", mode & 0o777)).size(12.0).color(t.dim).monospace());
    if let Some(c) = change.filter(|c| !c.is_empty()) {
        // (looked at again once the job is done; meanwhile it says it is looking)
        *guard = None;
        *act = Some(Action::ChangeRights(c, rights.clone(), things));
    } else if let Some(r) = recurse {
        // (the folders' own rights as they come out of the walk)
        *guard = None;
        *asked = false;
        *act = Some(r);
    }
}

/// a command's keys, for beside it in a menu
fn hint(sh: &Sh, name: &str) -> String {
    crate::keys::hint(&sh.settings.keys, name)
}

/// sharing is offered for your own folders (where Samba isn't there, it says what is missing)
fn share_wanted(sh: &Sh, dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    !sh.admin && std::fs::metadata(dir).is_ok_and(|m| m.uid() == unsafe { libc::geteuid() })
}

/// "Send to": the desktop (a link), the drives plugged in (a copy), mail, Bluetooth
fn send_menu(ui: &mut Ui, sh: &mut Sh, paths: &[PathBuf]) {
    menu::sub(ui, sh, ic::SEND, tr("Send to"), |ui, sh| {
        ui.set_min_width(190.0);
        let desk = places::user_dir("DESKTOP", "Desktop"); // (not words)
        if desk.is_dir() && menu::item(ui, sh, ic::DESKTOP, tr("Desktop (as a link)")).clicked() {
            sh.act(Action::MakeLinks(paths.to_vec(), desk));
            ui.close();
        }
        let drives: Vec<(String, PathBuf)> = sh.drives.iter().filter(|d| d.removable).filter_map(|d| Some((d.name.clone(), d.mount.clone()?))).collect();
        for (name, at) in drives {
            if menu::item(ui, sh, ic::DRIVE, &trf("{} (a copy)", &[&name])).clicked() {
                sh.act(Action::Transfer { sources: paths.to_vec(), dest: at, moving: false });
                ui.close();
            }
        }
        let files_only = paths.iter().all(|p| p.is_file());
        if util::has("xdg-email") && menu::Item::new(ic::MAIL, tr("Mail…")).on(files_only).show(ui, sh).on_disabled_hover_text(tr("Only files can go by mail")).clicked() {
            sh.act(Action::SendMail(paths.to_vec()));
            ui.close();
        }
        if ["blueman-sendto", "bluetooth-sendto"].iter().any(|t| util::has(t)) && menu::Item::new(ic::BLUETOOTH, tr("Bluetooth device…")).on(files_only).show(ui, sh).clicked() {
            sh.act(Action::SendBluetooth(paths.to_vec()));
            ui.close();
        }
    });
}

/// a highlight colour: their icons drawn in it
fn highlight_menu(ui: &mut Ui, sh: &mut Sh, paths: &[PathBuf]) {
    // (the ring only when they all have that colour; No highlight while any has one (#380))
    let colours: Vec<Option<String>> = paths.iter().map(|p| sh.marks.get(p).and_then(|m| m.colour.clone())).collect();
    let now = colours.first().cloned().flatten().filter(|c| colours.iter().all(|x| x.as_deref() == Some(c.as_str())));
    let any = colours.iter().any(|c| c.is_some());
    menu::sub(ui, sh, ic::HIGHLIGHT, tr("Highlight"), |ui, sh| {
        // (the colours: four to a line, each in a square as tall as a row)
        menu::lead(ui, sh);
        let all = crate::marks::COLOURS;
        let (grid, _) = ui.allocate_at_least(vec2(4.0 * menu::ROW + 8.0, all.len().div_ceil(4) as f32 * menu::ROW + 4.0), Sense::hover());
        let left = grid.center().x - 2.0 * menu::ROW;
        for (k, (name, [r, g, b])) in all.into_iter().enumerate() {
            let c = Color32::from_rgb(r, g, b);
            let rect = Rect::from_min_size(pos2(left + (k % 4) as f32 * menu::ROW, grid.top() + 2.0 + (k / 4) as f32 * menu::ROW), vec2(menu::ROW, menu::ROW));
            let resp = ui.interact(rect, ui.scope_id().with(("highlight", k)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(name)));
            let over = fade(ui, resp.id.with("hover"), resp.hovered() || resp.has_focus());
            ui.painter().circle_filled(rect.center(), 8.5 + 1.5 * over, c);
            if now.as_deref() == Some(name) {
                ui.painter().circle_stroke(rect.center(), 12.0, Stroke::new(1.6, sh.theme.text));
            }
            if resp.on_hover_text(tr(name)).clicked() {
                sh.act(Action::Highlight(paths.to_vec(), Some(name.to_string())));
                ui.close();
            }
        }
        menu::sep(ui);
        if menu::Item::new(ic::CLEAR, tr("No highlight")).on(any).show(ui, sh).clicked() {
            sh.act(Action::Highlight(paths.to_vec(), None));
            ui.close();
        }
    });
}

/// your own menu items that are for these
fn custom_items(ui: &mut Ui, sh: &mut Sh, sel: &[Entry], dir: &Path) {
    // (one not filled in yet (being made in Settings) isn't a blank button (#445))
    let fit: Vec<(usize, String)> = sh.customs.iter().enumerate().filter(|(_, c)| !c.name.trim().is_empty() && !c.command.trim().is_empty() && c.fits(sel)).map(|(i, c)| (i, c.name.clone())).collect();
    if fit.is_empty() {
        return;
    }
    let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
    for (i, name) in fit {
        if menu::item(ui, sh, ic::OWN, &name).clicked() {
            sh.act(Action::Custom(i, paths.clone(), dir.to_path_buf()));
            ui.close();
        }
    }
}

/// the git commands, in a folder kept in git (`paths`: the things selected; none: the folder)
fn git_menu(ui: &mut Ui, sh: &mut Sh, dir: &Path, paths: &[PathBuf]) {
    let Some(repo) = sh.repos.of(dir).cloned() else { return };
    let root = repo.root.clone();
    let changed: Vec<PathBuf> = paths.iter().filter(|p| repo.states.contains_key(*p)).cloned().collect();
    menu::sub(ui, sh, ic::GIT, &trf("Git ({})", &[&repo.branch]), |ui, sh| {
        ui.set_min_width(200.0);
        if !paths.is_empty() {
            let any = !changed.is_empty();
            if menu::Item::new(ic::ADD, tr("Add to the next commit")).on(any).show(ui, sh).clicked() {
                sh.act(Action::Git(root.clone(), crate::git::Cmd::Add(changed.clone())));
                ui.close();
            }
            if menu::Item::new(ic::FIND, tr("Show the changes")).on(any).show(ui, sh).clicked() {
                let files: Vec<String> = changed.iter().map(|p| util::shell_quote(&p.strip_prefix(&root).unwrap_or(p).to_string_lossy())).collect();
                sh.act(Action::GitTerminal(root.clone(), format!("--no-pager diff HEAD -- {}", files.join(" "))));
                ui.close();
            }
            if menu::item(ui, sh, ic::HISTORY, tr("History of these")).clicked() {
                let files: Vec<String> = paths.iter().map(|p| util::shell_quote(&p.strip_prefix(&root).unwrap_or(p).to_string_lossy())).collect();
                sh.act(Action::GitTerminal(root.clone(), format!("log --stat -n 30 -- {}", files.join(" "))));
                ui.close();
            }
            if menu::Item::new(ic::BACK, tr("Take the changes back…")).on(any).danger().show(ui, sh).clicked() {
                sh.act(Action::GitRestoreAsk(root.clone(), changed.clone()));
                ui.close();
            }
            menu::sep(ui);
        }
        if menu::Item::new(ic::COMMIT, tr("Commit…")).on(repo.changed > 0).show(ui, sh).clicked() {
            sh.act(Action::GitCommitAsk(root.clone()));
            ui.close();
        }
        if menu::item(ui, sh, ic::DOWN, tr("Pull")).clicked() {
            sh.act(Action::Git(root.clone(), crate::git::Cmd::Pull));
            ui.close();
        }
        if menu::item(ui, sh, ic::UP, tr("Push")).clicked() {
            sh.act(Action::Git(root.clone(), crate::git::Cmd::Push));
            ui.close();
        }
        menu::sep(ui);
        if menu::item(ui, sh, ic::INFO, tr("Status")).clicked() {
            sh.act(Action::GitTerminal(root.clone(), "status".into()));
            ui.close();
        }
        if menu::item(ui, sh, ic::HISTORY, tr("History")).clicked() {
            sh.act(Action::GitTerminal(root.clone(), "log --oneline --graph --decorate -n 60".into()));
            ui.close();
        }
    });
}

/// "New from a template": the files in ~/Templates (its folders as their own menus)
fn templates_menu(ui: &mut Ui, sh: &mut Sh, id: PaneId) {
    let dir = places::user_dir("TEMPLATES", "Templates"); // (not words)
    fn list(d: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect()).unwrap_or_default();
        v.sort_by(|a, b| util::natural_cmp(&a.file_name().unwrap_or_default().to_string_lossy(), &b.file_name().unwrap_or_default().to_string_lossy()));
        v
    }
    fn items(ui: &mut Ui, sh: &mut Sh, id: PaneId, d: &Path, depth: u32) {
        let all = list(d);
        let stems: Vec<String> = all.iter().map(|p| util::split_ext(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).0.to_string()).collect();
        // (many: the menu scrolls, as every menu too long for the window does; none left out
        // past the 60th (#450). Each with the icon of its kind)
        for (p, stem) in all.iter().zip(&stems) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if p.is_dir() {
                // (deep down: the folder opened in a tab, never copied whole by a click meant to
                // go into it (#451))
                if depth < 3 {
                    menu::sub_of(ui, sh, menu::Item::new(ic::NONE, &name).pic(places::folder_icons(p)), |ui, sh| items(ui, sh, id, p, depth + 1));
                } else if menu::Item::new(ic::NONE, &trf("{} (open the folder)", &[&name])).pic(places::folder_icons(p)).show(ui, sh).clicked() {
                    sh.act(Action::NewTab(Place::Dir(p.clone())));
                    ui.close();
                }
            // (two with the same name, Letter.odt and Letter.docx: their endings shown (#449))
            } else if menu::Item::new(ic::NONE, if stems.iter().filter(|s| *s == stem).count() > 1 { name.as_str() } else { stem.as_str() }).pic(mime::db().icon_names(mime::db().of_name(&name))).show(ui, sh).clicked() {
                sh.act(Action::FromTemplate(id, p.clone()));
                ui.close();
            }
        }
    }
    menu::sub(ui, sh, ic::TEMPLATE, tr("New from a template"), |ui, sh| {
        ui.set_min_width(180.0);
        if list(&dir).is_empty() {
            menu::note(ui, sh, &trf("No templates yet: files put in {} show here", &[&(util::tilde(&dir))]));
            if dir.is_dir() && menu::item(ui, sh, ic::FOLDER_OPEN, tr("Open the templates folder")).clicked() {
                sh.act(Action::NewTab(Place::Dir(dir.clone())));
                ui.close();
            }
        } else {
            items(ui, sh, id, &dir, 0);
        }
    });
}

/// the menu on what is selected: opening it, the clipboard, keeping it in order (its name, a
/// copy, a link, away with it), what can be made of it, its marks, and last what it is
fn item_menu(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let sel = pane.selection();
    if sel.is_empty() {
        return;
    }
    ui.set_min_width(if sh.other.is_some() { 270.0 } else { 230.0 });
    let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
    let one = sel.len() == 1;
    if pane.place == Place::Trash {
        if menu::item(ui, sh, ic::BACK, tr("Put back")).clicked() {
            sh.act(Action::Restore(sel.clone()));
            ui.close();
        }
        if menu::danger(ui, sh, ic::DELETE, tr("Delete for good…"), "").clicked() {
            sh.act(Action::PurgeAsk(sel.clone()));
            ui.close();
        }
        menu::sep(ui);
        if menu::item(ui, sh, ic::PROPERTIES, tr("Properties")).clicked() {
            sh.act(Action::Properties(sel));
            ui.close();
        }
        return;
    }
    // (from all over (Recent, Starred, a search below): what is made goes beside the first)
    let mixed = pane.mixed();
    let Some(dir) = pane.place.dir().map(Path::to_path_buf).filter(|_| !mixed).or_else(|| paths[0].parent().map(Path::to_path_buf)) else { return };
    let folder = one && sel[0].is_dir;

    // opening it
    if menu::item_keys(ui, sh, ic::OPEN, tr("Open"), "open").clicked() {
        sh.act(Action::Open(id, sel.clone()));
        ui.close();
    }
    let (apps, mime_type, targets, wallpaper) = {
        let m = sh.menu_for(&sel);
        (m.apps.clone(), m.mime.clone(), m.targets.clone(), m.wallpaper)
    };
    if !mime_type.is_empty() {
        menu::sub(ui, sh, ic::OPEN_WITH, tr("Open with"), |ui, sh| {
            ui.set_min_width(190.0);
            for a in &apps {
                if menu::Item::new(ic::NONE, &a.name).pic(vec![a.icon.clone(), "application-x-executable".into()]).show(ui, sh).clicked() {
                    sh.act(Action::OpenWith(a.id.clone(), paths.clone()));
                    ui.close();
                }
            }
            menu::sep(ui);
            if menu::item(ui, sh, ic::OPEN_WITH, tr("Another app…")).clicked() {
                sh.act(Action::OpenWithAsk(paths.clone(), mime_type.clone()));
                ui.close();
            }
        });
    }
    if folder && menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
        sh.act(Action::NewTab(Place::Dir(paths[0].clone())));
        ui.close();
    }
    if one && sel[0].kind == Kind::Archive && !sel[0].is_dir && menu::item(ui, sh, ic::FOLDER_OPEN, tr("Open as a folder")).clicked() {
        sh.act(Action::OpenArchive(id, paths[0].clone()));
        ui.close();
    }
    if one && mixed && menu::item(ui, sh, ic::FOLDER_OPEN, tr("Open the folder it's in")).clicked() {
        sh.act(Action::Reveal(id, paths[0].clone()));
        ui.close();
    }
    if one && sel[0].exec && !sel[0].is_dir && menu::item(ui, sh, ic::RUN, tr("Run")).clicked() {
        sh.act(Action::Run(paths[0].clone()));
        ui.close();
    }
    if one && menu::item_keys(ui, sh, ic::LOOK, tr("Quick look"), "look").clicked() {
        sh.act(Action::Look(id));
        ui.close();
    }
    // (only with Monolith here: the wallpaper is its own (#81))
    if wallpaper && menu::item(ui, sh, ic::WALLPAPER, tr("Use as wallpaper")).clicked() {
        sh.act(Action::Wallpaper(paths[0].clone()));
        ui.close();
    }

    // the clipboard
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::CUT, tr("Cut"), "cut").clicked() {
        sh.act(Action::Copy(paths.clone(), true));
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::COPY, tr("Copy"), "copy").clicked() {
        sh.act(Action::Copy(paths.clone(), false));
        ui.close();
    }
    if folder && menu::item(ui, sh, ic::PASTE, tr("Paste into it")).clicked() {
        sh.act(Action::Paste(paths[0].clone()));
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::PATH, if one { tr("Copy path") } else { tr("Copy paths") }, "copy_path").clicked() {
        sh.act(Action::CopyText(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n"), crate::app::paths_said(paths.len())));
        ui.close();
    }

    // keeping it in order
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::RENAME, if one { tr("Rename") } else { tr("Rename them…") }, "rename").clicked() {
        sh.act(if one { Action::Rename(id, paths[0].clone()) } else { Action::RenameMany(id, paths.clone()) });
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::DUPLICATE, tr("Duplicate"), "duplicate").clicked() {
        sh.act(Action::Duplicate(paths.clone()));
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::LINK, if one { tr("Make a link") } else { tr("Make links") }, "link").on_hover_text(tr("A link to it beside it: opening the link opens it")).clicked() {
        for (d, group) in crate::app::beside_each(&paths) {
            sh.act(Action::MakeLinks(group, d));
        }
        ui.close();
    }
    // (two folders side by side: straight into the other one, asked first; what was copied stays copied)
    if let Some((_, other)) = sh.other.clone() {
        let dest = other.dir().map(Path::to_path_buf);
        let same = dest.as_ref().is_some_and(|d| pane.place.dir() == Some(d.as_path()) || paths.iter().all(|p| p.parent() == Some(d.as_path())));
        let why = match &dest {
            None => tr("The other side isn't a folder").to_string(),
            Some(_) if same => tr("The other side is this same folder").to_string(),
            Some(d) => trf("Into {}", &[&(util::tilde(d))]),
        };
        let ok = dest.is_some() && !same;
        for (words, cmd, moving) in [(tr("Copy to the other side…"), "copy_over", false), (tr("Move to the other side…"), "move_over", true)] {
            let b = menu::Item::new(if moving { ic::MOVE } else { ic::COPY }, words).keys(sh, cmd).on(ok).show(ui, sh);
            let b = if ok { b.on_hover_text(&why) } else { b.on_disabled_hover_text(&why) };
            if b.clicked() {
                sh.act(Action::SendOver(id, moving));
                ui.close();
            }
        }
    }
    send_menu(ui, sh, &paths);
    if menu::danger(ui, sh, ic::TRASH, tr("Move to the trash"), "trash").clicked() {
        sh.act(Action::Trash(paths.clone()));
        ui.close();
    }
    if menu::danger(ui, sh, ic::DELETE, tr("Delete for good…"), "delete").clicked() {
        sh.act(Action::DeleteAsk(paths.clone()));
        ui.close();
    }

    // what can be made of it: turned, trimmed, another format, an archive…
    menu::sep(ui);
    let edits = convert::edits_for(&sel);
    if !edits.is_empty() {
        menu::sub(ui, sh, ic::EDIT, tr("Edit"), |ui, sh| {
            menu::bare(ui);
            for t in &edits {
                if target_button(ui, sh, t) {
                    if matches!(t.how, How::Trim(..)) {
                        sh.act(Action::TrimAsk(paths[0].clone(), t.clone()));
                    } else {
                        sh.act(Action::Convert(paths.clone(), t.clone(), dir.clone()));
                    }
                    ui.close();
                }
            }
        });
    }
    let conv: Vec<&Target> = targets.iter().filter(|t| t.how != How::Pack).collect();
    let pack: Vec<&Target> = targets.iter().filter(|t| t.how == How::Pack).collect();
    if !conv.is_empty() {
        menu::sub(ui, sh, ic::CONVERT, tr("Convert to"), |ui, sh| {
            menu::bare(ui);
            ui.set_min_width(150.0);
            let mut last = None;
            for t in &conv {
                if last != Some(t.group) {
                    last = Some(t.group);
                    menu::sep(ui);
                    menu::title(ui, sh, t.group.title());
                }
                if target_button(ui, sh, t) {
                    sh.act(Action::Convert(paths.clone(), (*t).clone(), dir.clone()));
                    ui.close();
                }
            }
            menu::sep(ui);
            quality_menu(ui, sh);
        });
    }
    if sel.iter().all(|e| e.is_dir) {
        menu::sub(ui, sh, ic::CONVERT, tr("Convert what is inside"), |ui, sh| {
            menu::bare(ui);
            let found = sh.inside_of(&paths, ui.ctx()).cloned();
            match found {
                None => menu::note(ui, sh, tr("Looking inside…")),
                Some((f, capped)) if f.is_empty() => menu::note(ui, sh, if capped { tr("Nothing to convert in the first 20 000 files (there are more)") } else { tr("Nothing inside to convert") }),
                Some((f, capped)) => {
                    // (looked through only so far: the counts are "at least" (#133))
                    if capped {
                        menu::note(ui, sh, tr("Counted in the first 20 000 files: there are more"));
                    }
                    for (kind, n, exts) in &f {
                        menu::sub(ui, sh, ic::NONE, &trf(if capped { "At least {} to" } else { "{} to" }, &[&kind_words(*kind, *n)]), |ui, sh| {
                            menu::bare(ui);
                            ui.set_min_width(130.0);
                            for t in convert::targets_of_kind(*kind, exts).iter().filter(|t| *kind == Kind::Video || t.group != convert::Group::Audio || *kind == Kind::Audio) {
                                if target_button(ui, sh, t) {
                                    sh.act(Action::ConvertInside(paths.clone(), *kind, t.clone()));
                                    ui.close();
                                }
                            }
                        });
                    }
                    menu::sep(ui);
                    if menu::check(ui, sh, sh.settings.rest, tr("Bring the other files along")).clicked() {
                        sh.settings.rest = !sh.settings.rest;
                        sh.act(Action::Save);
                    }
                    quality_menu(ui, sh);
                }
            }
        });
    }
    // (the files themselves smaller, not put in an archive)
    let small: Vec<Entry> = sel.iter().filter(|e| crate::smaller::takes(e)).cloned().collect();
    if !small.is_empty() {
        let name = if small.len() > 1 { tr("Compress these files…") } else {
            match small[0].kind {
                Kind::Video => tr("Compress this video…"),
                Kind::Audio => tr("Compress this sound…"),
                _ => tr("Compress this picture…"),
            }
        };
        match crate::smaller::missing(&small) {
            Some(why) => { menu::Item::new(ic::COMPRESS, name).on(false).show(ui, sh).on_disabled_hover_text(why); }
            None => if menu::Item::new(ic::COMPRESS, name).accent(sh.settings.pack_colour).show(ui, sh).on_hover_text(tr("Takes less room, or fits a size you choose")).clicked() {
                sh.act(Action::CompressAsk(small, dir.clone()));
                ui.close();
            }
        }
    }
    if !pack.is_empty() {
        menu::sub_of(ui, sh, menu::Item::new(ic::COMPRESS, tr("Compress to")).accent(sh.settings.pack_colour), |ui, sh| {
            menu::bare(ui);
            ui.set_min_width(130.0);
            for t in &pack {
                if target_button(ui, sh, t) {
                    sh.act(Action::Convert(paths.clone(), (*t).clone(), dir.clone()));
                    ui.close();
                }
            }
            menu::sep(ui);
            quality_menu(ui, sh);
        });
    }
    if sel.iter().all(|e| e.kind == Kind::Archive && !e.is_dir) && menu::Item::new(ic::EXTRACT, tr("Extract here")).accent(sh.settings.pack_colour).show(ui, sh).clicked() {
        sh.act(Action::Extract(paths.clone(), dir.clone()));
        ui.close();
    }
    // (fonts: into your fonts folder, for the apps; not shown when they're all there already)
    if sel.iter().all(|e| !e.is_dir && crate::fonts::is_font(&e.path)) && !sel.iter().all(|e| crate::fonts::installed(&e.path)) {
        if menu::item(ui, sh, ic::FONT, if one { tr("Install font") } else { tr("Install fonts") }).clicked() {
            sh.act(Action::InstallFonts(paths.clone()));
            ui.close();
        }
    }
    if folder && sel[0].origin.is_none() {
        folder_tools(ui, sh, id, &paths[0]);
    }
    custom_items(ui, sh, &sel, &dir);
    git_menu(ui, sh, &dir, &paths);
    if folder {
        folder_more(ui, sh, &paths[0], false);
    }

    // its marks
    menu::sep(ui);
    highlight_menu(ui, sh, &paths);
    let all_starred = paths.iter().all(|p| crate::recent::is_starred(&sh.stars, p));
    if menu::item(ui, sh, if all_starred { ic::UNSTAR } else { ic::STAR }, if all_starred { tr("Unstar") } else { tr("Star") }).clicked() {
        sh.act(Action::Star(paths.clone(), !all_starred));
        ui.close();
    }
    // (all of them in the collection: taken out of it; else put in)
    let inside = !sh.collected.is_empty() && {
        let all: std::collections::HashSet<&PathBuf> = sh.collected.iter().collect();
        paths.iter().all(|p| all.contains(p))
    };
    if menu::item_keys(ui, sh, if inside { ic::UNCOLLECT } else { ic::ADD }, if inside { tr("Take out of the collection") } else { tr("Put in the collection") }, "collect").on_hover_text(tr("Files from different folders put together, to copy or compress them in one go. They stay where they are")).clicked() {
        sh.act(Action::Collect(paths.clone(), !inside));
        ui.close();
    }
    // (not for a folder the side bar has anyway (Documents, Music…): the bookmark was made, but
    // never shown, so it couldn't be taken out again (#319))
    if folder && !sh.spots.iter().any(|b| b.place == Place::Dir(paths[0].clone())) {
        let marked = sh.bookmarks.iter().any(|b| b.place == Place::Dir(paths[0].clone()));
        if menu::item(ui, sh, if marked { ic::UNBOOKMARK } else { ic::BOOKMARK }, if marked { tr("Take out of the side bar") } else { tr("Add to the side bar") }).clicked() {
            sh.act(Action::Bookmark(paths[0].clone(), !marked));
            ui.close();
        }
    }
    if pane.place == Place::Recent && menu::item(ui, sh, ic::RECENT, tr("Take out of Recent")).clicked() {
        sh.act(Action::ForgetRecent(paths.clone()));
        ui.close();
    }

    // what it is
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::PROPERTIES, tr("Properties"), "properties").clicked() {
        sh.act(Action::Properties(sel));
        ui.close();
    }
}

/// a folder's own tools, in its menu and in the menu on its empty part: what fills it, its copies
fn folder_tools(ui: &mut Ui, sh: &mut Sh, id: PaneId, dir: &Path) {
    if menu::item(ui, sh, ic::FILLS, tr("What fills it")).on_hover_text(tr("A map of what takes the room in this folder, all the way down")).clicked() {
        sh.act(Action::WhatFills(id, dir.to_path_buf()));
        ui.close();
    }
    if menu::item(ui, sh, ic::FIND, tr("Find copies")).on_hover_text(tr("Files that are here more than once, all the way down")).clicked() {
        sh.act(Action::FindCopies(dir.to_path_buf()));
        ui.close();
    }
}

/// a folder's seldom used commands, in a "More" menu of their own (the long menu the calmer for
/// it): sharing it on the network, opening it as administrator (`here`: said of the folder shown)
fn folder_more(ui: &mut Ui, sh: &mut Sh, dir: &Path, here: bool) {
    let (shares, admin) = (share_wanted(sh, dir), !sh.admin);
    if !shares && !admin {
        return;
    }
    menu::sub(ui, sh, ic::MORE, tr("More"), |ui, sh| {
        ui.set_min_width(200.0);
        if shares && menu::item(ui, sh, ic::SHARE, if sh.shares.iter().any(|s| s.path == dir) { tr("Sharing…") } else if here { tr("Share this folder on the network…") } else { tr("Share on the network…") }).clicked() {
            sh.act(Action::ShareAsk(dir.to_path_buf()));
            ui.close();
        }
        if admin && menu::item(ui, sh, ic::ADMIN, tr("Open as administrator")).on_hover_text(tr("Asks for the password: the window opened can change anything")).clicked() {
            sh.act(Action::OpenAsAdmin(dir.to_path_buf()));
            ui.close();
        }
    });
}

/// a drive's menu in the side bar: open it, mount it or let it go, take the whole drive out
/// safely, and what it is
fn drive_menu(ui: &mut Ui, sh: &mut Sh, id: PaneId, d: &places::Drive, can_eject: bool, busy: bool) {
    ui.set_min_width(210.0);
    let phone = places::is_phone(&d.device);
    // (how full it is, over the rows)
    match &d.mount {
        Some(m) => {
            if let Some((free, whole)) = places::space_soon(m, ui.ctx()) {
                menu::title(ui, sh, &trf("{} free of {}", &[&(util::size_text(free)), &(util::size_text(whole))]));
            }
        }
        None if phone => {}
        None => menu::title(ui, sh, tr("Not mounted")),
    }
    match &d.mount {
        Some(m) => {
            if menu::item(ui, sh, ic::OPEN, tr("Open")).clicked() {
                sh.act(Action::Go(id, Place::Dir(m.clone())));
                ui.close();
            }
            if menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
                sh.act(Action::NewTab(Place::Dir(m.clone())));
                ui.close();
            }
            if menu::item(ui, sh, ic::WINDOW, tr("Open in a new window")).clicked() {
                sh.act(Action::WindowAt(m.clone()));
                ui.close();
            }
            menu::sep(ui);
            if menu::item(ui, sh, ic::TERMINAL, tr("Open a terminal here")).clicked() {
                sh.act(Action::Terminal(m.clone()));
                ui.close();
            }
            if menu::item(ui, sh, ic::PATH, tr("Copy path")).clicked() {
                sh.act(Action::CopyText(m.to_string_lossy().into_owned(), crate::app::paths_said(1)));
                ui.close();
            }
        }
        None => {
            // (a phone is opened, not mounted, in the words its row's tip has)
            if menu::Item::new(ic::OPEN, if phone { tr("Open") } else { tr("Mount") }).on(!busy).show(ui, sh).clicked() {
                sh.act(Action::Mount(d.device.clone()));
                ui.close();
            }
        }
    }
    // (the system's own drive stays where it is: nothing to let go of)
    let removable = d.removable && !phone && !d.device.is_empty() && d.mount.as_deref() != Some(Path::new("/"));
    if can_eject || removable {
        menu::sep(ui);
    }
    if can_eject && menu::Item::new(ic::EJECT, tr("Unmount")).on(!busy).show(ui, sh).clicked() {
        sh.act(Action::Unmount(d.device.clone()));
        ui.close();
    }
    if removable && menu::Item::new(ic::DRIVE, tr("Safely remove")).on(!busy).show(ui, sh).on_hover_text(tr("Lets go of every part of the drive and switches it off, so it can be pulled out")).clicked() {
        sh.act(Action::Remove(d.device.clone()));
        ui.close();
    }
    if let Some(m) = &d.mount {
        menu::sep(ui);
        if menu::item(ui, sh, ic::PROPERTIES, tr("Properties")).clicked() {
            if let Some(e) = crate::dir::entry_of(m) {
                sh.act(Action::Properties(vec![e]));
            }
            ui.close();
        }
    }
}

/// what can be done with all of the collection: in its menu in the side bar and on its empty part
fn collection_menu(ui: &mut Ui, sh: &mut Sh) {
    if menu::item(ui, sh, ic::COPY, tr("Copy all of it to…")).clicked() {
        sh.act(Action::CollectionAsk(false));
        ui.close();
    }
    if menu::Item::new(ic::COMPRESS, tr("Compress all of it…")).accent(sh.settings.pack_colour).show(ui, sh).clicked() {
        sh.act(Action::CollectionAsk(true));
        ui.close();
    }
    if menu::item(ui, sh, ic::CLEAR, tr("Empty the collection…")).clicked() {
        sh.act(Action::EmptyCollectionAsk);
        ui.close();
    }
    menu::sep(ui);
}

/// how much is in the collection, and from how many folders
fn collection_said(entries: &[Entry]) -> String {
    let dirs = entries.iter().filter(|e| e.is_dir).count();
    let files = entries.len() - dirs;
    let bytes: u64 = entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    let from = entries.iter().filter_map(|e| e.path.parent()).collect::<std::collections::HashSet<_>>().len();
    let files_said = trf(if files == 1 { "{} file ({})" } else { "{} files ({})" }, &[&files, &util::size_text(bytes)]);
    let dirs_said = crate::i18n::count(dirs, "{} folder", "{} folders");
    let said = match (files > 0, dirs > 0) {
        (true, true) => trf("{} and {}", &[&files_said, &dirs_said]),
        (true, false) => files_said,
        _ => dirs_said,
    };
    trf("{} from {}", &[&said, &(if from == 1 { tr("one place").to_string() } else { trf("{} places", &[&from]) })])
}

/// the menu on the empty part of a folder: new things, the clipboard and picking, how it is
/// shown, its tools, and last what it is
fn background_menu(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    ui.set_min_width(230.0);
    if pane.place == Place::Trash {
        if menu::Item::new(ic::EMPTY, tr("Empty the trash…")).on(!pane.entries.is_empty()).danger().show(ui, sh).clicked() {
            sh.act(Action::EmptyTrashAsk);
            ui.close();
        }
        return;
    }
    if matches!(pane.place, Place::Recent | Place::Starred | Place::Collection) {
        if pane.place == Place::Collection && !pane.entries.is_empty() {
            collection_menu(ui, sh);
        }
        if menu::item(ui, sh, ic::SELECT_ALL, tr("Select everything")).clicked() {
            pane.select_all();
            ui.close();
        }
        if pane.place == Place::Recent && menu::Item::new(ic::CLEAR, tr("Clear Recent…")).on(!pane.entries.is_empty()).show(ui, sh).clicked() {
            sh.act(Action::ClearRecentAsk);
            ui.close();
        }
        return;
    }
    let Some(dir) = pane.place.dir().map(Path::to_path_buf) else { return };

    // new things
    if menu::item_keys(ui, sh, ic::NEW_FOLDER, tr("New folder"), "new_folder").clicked() {
        sh.act(Action::NewFolder(id));
        ui.close();
    }
    if menu::item(ui, sh, ic::NEW_FILE, tr("New file")).clicked() {
        sh.act(Action::NewFile(id));
        ui.close();
    }
    templates_menu(ui, sh, id);

    // the clipboard and picking
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::PASTE, tr("Paste"), "paste").clicked() {
        sh.act(Action::Paste(dir.clone()));
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::PATH, tr("Copy this folder's path"), "copy_path").clicked() {
        sh.act(Action::CopyText(dir.to_string_lossy().into_owned(), tr("Copied the folder's path").into()));
        ui.close();
    }
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::SELECT_ALL, tr("Select everything"), "select_all").clicked() {
        pane.select_all();
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::SELECT, tr("Select by pattern…"), "select_pattern").clicked() {
        sh.act(Action::SelectPatternAsk(id));
        ui.close();
    }
    if menu::item_keys(ui, sh, ic::INVERT, tr("Invert the selection"), "invert").clicked() {
        sh.act(Action::Invert(id));
        ui.close();
    }

    // how it is shown
    menu::sep(ui);
    menu::sub(ui, sh, ic::SORT, tr("Sort by"), sort_menu);
    if menu::check(ui, sh, sh.settings.hidden, tr("Show hidden files")).clicked() {
        sh.settings.hidden = !sh.settings.hidden;
        sh.act(Action::Resort);
        ui.close();
    }
    // (the icons placed anywhere, as on a desktop)
    if sh.settings.view == View::Icons && !pane.mixed() {
        let free = sh.folders.get(&dir).is_some_and(|f| f.free);
        // (over 3000 things on show the grid is used: said, not a switch that seems to do nothing (#385))
        let many = pane.shown.len() > 3000;
        let label = if many && free { tr("Arrange freely (off while over 3000 show)") } else { tr("Arrange freely") };
        if menu::check_if(ui, sh, !many || free, free, label).on_hover_text(tr("Drag the icons anywhere in this folder; they stay where they are put")).on_disabled_hover_text(tr("Only in folders of up to 3000 things")).clicked() {
            sh.act(Action::Arrange(dir.clone(), !free));
        }
        if free && menu::item(ui, sh, ic::GRID, tr("Line them up again")).clicked() {
            sh.act(Action::LineUp(dir.clone()));
            ui.close();
        }
    }

    // its tools
    menu::sep(ui);
    if menu::item_keys(ui, sh, ic::TERMINAL, tr("Open a terminal here"), "terminal").clicked() {
        sh.act(Action::Terminal(dir.clone()));
        ui.close();
    }
    folder_tools(ui, sh, id, &dir);
    if let Some(e) = crate::dir::entry_of(&dir) {
        custom_items(ui, sh, &[e], &dir);
    }
    git_menu(ui, sh, &dir, &[]);
    folder_more(ui, sh, &dir, true);

    // what it is
    menu::sep(ui);
    if menu::item(ui, sh, ic::PROPERTIES, tr("Properties")).clicked() {
        if let Some(e) = crate::dir::entry_of(&dir) {
            sh.act(Action::Properties(vec![e]));
        }
        ui.close();
    }
}

/// what clicking, dragging and dropping on one thing does
fn item_events(ui: &Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, i: usize, e: &Entry, resp: &Response) {
    let mods = ui.input(|x| x.modifiers);
    let trash = pane.place == Place::Trash;
    if resp.clicked() {
        sh.act(Action::Focus(id));
        if mods.command {
            pane.toggle(i);
        } else if mods.shift {
            pane.range_to(i);
        } else {
            pane.select_only(i);
            if sh.settings.single_click {
                sh.act(Action::Open(id, vec![e.clone()]));
            }
        }
    }
    if resp.double_clicked() && !mods.command && !mods.shift && !sh.settings.single_click {
        sh.act(Action::Open(id, pane.selection()));
    }
    if resp.middle_clicked() && e.is_dir && !trash {
        sh.act(Action::NewTab(Place::Dir(e.path.clone())));
    }
    if resp.secondary_clicked() && !pane.selected.contains(&e.path) {
        pane.select_only(i);
        sh.act(Action::Focus(id));
    }
    // (dragged with the right button: where it is dropped, a menu asks what to do)
    let secondary = resp.drag_started_by(PointerButton::Secondary);
    if resp.drag_started_by(PointerButton::Primary) || secondary {
        if !pane.selected.contains(&e.path) {
            pane.select_only(i);
        }
        if !trash {
            sh.drag_secondary = secondary;
            resp.dnd_set_drag_payload(DragFiles(pane.selection().into_iter().map(|e| e.path).collect()));
        }
    }
    if e.is_dir && !trash {
        if let Some(p) = resp.dnd_release_payload::<DragFiles>() {
            if !p.0.contains(&e.path) {
                drop_files(ui, sh, p.0.clone(), e.path.clone());
            }
        }
    }
    menu::on(resp, sh, |ui, sh| item_menu(ui, pane, sh, id));
}

/// the name being typed over, in place
fn rename_field(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, rect: Rect, center: bool, is_dir: bool) {
    let Some(r) = pane.rename.as_mut() else { return };
    let edit_id = Id::unique(("rename", id));
    // (in the middle only while it fits: egui doesn't scroll a centred text along with its cursor, which left
    // the box in the second half of a long name)
    let font = FontId::proportional(13.0);
    let fits = ui.painter().layout_no_wrap(r.text.clone(), font.clone(), Color32::WHITE).size().x < rect.width() - 10.0;
    let align = if center && fits { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
    let out = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::centered_and_justified(egui::Direction::TopDown)), |ui| {
        egui::TextEdit::singleline(&mut r.text).id(edit_id).desired_width(rect.width()).margin(vec2(4.0, 2.0)).font(font).align(align).show(ui)
    }).inner;
    #[cfg(test)]
    if let Some(c) = out.cursor_range {
        let x = out.galley_pos.x - out.galley.rect.left() + out.galley.pos_from_cursor(c.primary).min.x;
        ui.data_mut(|d| d.insert_temp(Id::unique("rename-seen"), (x, out.text_clip_rect.left(), out.text_clip_rect.right())));
    }
    let resp = out.response.response;
    if r.fresh {
        r.fresh = false;
        resp.request_focus();
        // (the name without its ending is what is typed over)
        let stem = if is_dir { r.text.chars().count() } else { util::split_ext(&r.text).0.chars().count() };
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(stem))));
        st.store(ui.ctx(), edit_id);
    } else if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            sh.act(Action::RenameDone(id, r.path.clone(), r.text.clone()));
        }
        pane.rename = None;
    } else if !resp.has_focus() {
        resp.request_focus();
    }
}

struct Look {
    selected: bool,
    faded: bool,
    drop: bool,
}

fn look_of(pane: &Pane, sh: &Sh, e: &Entry, resp: &Response) -> Look {
    let drop = e.is_dir && pane.place != Place::Trash && resp.dnd_hover_payload::<DragFiles>().is_some_and(|p| !p.0.contains(&e.path));
    Look { selected: pane.selected.contains(&e.path), faded: e.hidden || (sh.clip.cut && sh.clip.paths.contains(&e.path)), drop }
}

/// a thing's back: pointed at, selected (both fade in and out), something dragged over it
fn paint_back(ui: &Ui, sh: &Sh, rect: Rect, look: &Look, hovered: bool, id: Id) {
    let t = &sh.theme;
    let r = round(t, rect.height());
    let sel = fade(ui, id.with("selected"), look.selected);
    let over = fade(ui, id.with("hover"), hovered);
    if over > 0.0 {
        ui.painter().rect_filled(rect, r, alpha(t.text, 0.06 * over * (1.0 - sel)));
    }
    if sel > 0.0 {
        ui.painter().rect_filled(rect, r, alpha(t.accent, if t.dark { 0.26 } else { 0.20 } * sel));
    }
    if look.drop {
        ui.painter().rect_stroke(rect, r, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
}

/// a small star (on a starred thing's picture): drawn, so it is the accent's colour in any icon set
fn star_shape(painter: &egui::Painter, c: Pos2, r: f32, fill: Color32, ring: Color32) {
    painter.circle_filled(c, r * 1.25, ring);
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(c, fill);
    for k in 0..=10 {
        let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
        let rr = if k % 2 == 0 { r } else { r * 0.45 };
        mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * rr, fill);
    }
    for k in 1..=10u32 {
        mesh.add_triangle(0, k, k + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn star_badge(ui: &Ui, sh: &Sh, e: &Entry, pic: Rect) {
    if crate::recent::is_starred(&sh.stars, &e.path) {
        let r = (pic.width() * 0.13).clamp(4.5, 13.0);
        star_shape(ui.painter(), pic.right_top() + vec2(-r * 0.6, r * 0.9), r, sh.theme.accent, sh.theme.bg);
    }
}

/// the picture for a thing: its preview when it has one, else its icon
fn paint_picture(ui: &Ui, sh: &mut Sh, e: &Entry, rect: Rect, faded: bool) {
    let tint = if faded { Color32::WHITE.gamma_multiply(0.45) } else { Color32::WHITE };
    let colour = highlight_of(sh, e);
    // (an icon of its own chosen for it comes before its preview: it showed only while the
    // preview faded in (#379))
    let own = sh.marks.get(&e.path).is_some_and(|m| m.icon.is_some());
    if sh.settings.previews && !sh.presenting && !own {
        // (a preview fades in over the icon when it is ready)
        let id = Id::unique(("preview", &e.path));
        if let Some((tex, size)) = sh.thumbs.get(ui.ctx(), e) {
            let shown = ui.ctx().ease_bool(id, true, 0.25);
            if shown < 1.0 {
                icon_in(ui, sh, &entry_icons(sh, e), rect, tint.gamma_multiply(1.0 - shown), colour);
            }
            let k = (rect.width() / size.x).min(rect.height() / size.y);
            let r = Rect::from_center_size(rect.center(), size * k);
            let corner = CornerRadius::same((sh.theme.radius * 0.6).min(r.width().min(r.height()) / 4.0).min(12.0).round() as u8);
            ui.painter().add(egui::epaint::RectShape::filled(r, corner, tint.gamma_multiply(shown)).with_texture(tex, UV));
            // (a highlighted picture: a preview can't change colour, so a frame in it)
            if let Some(c) = colour {
                ui.painter().rect_stroke(r.expand(1.5), corner, Stroke::new(3.0, c.gamma_multiply(shown)), egui::StrokeKind::Outside);
            }
            return;
        }
        if matches!(e.kind, Kind::Image | Kind::Video) {
            ui.ctx().ease_bool(id, false, 0.25);
        }
    }
    icon_in(ui, sh, &entry_icons(sh, e), rect, tint, colour);
}

/// the rubber band and clicks on the empty part: `cell` gives a thing's place (content coordinates)
fn background(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, origin: Pos2, size: egui::Vec2, n: usize, cell: &dyn Fn(usize) -> Rect) -> Response {
    let rect = Rect::from_min_size(origin, size);
    let bg = ui.interact(rect, ui.scope_id().with("background"), Sense::click_and_drag());
    if bg.clicked() {
        pane.selected.clear();
        sh.act(Action::Focus(id));
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    if bg.drag_started_by(PointerButton::Primary) {
        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            pane.band = Some((p - origin).to_pos2());
            sh.act(Action::Focus(id));
        }
    }
    if bg.dragged_by(PointerButton::Primary) {
        if let (Some(start), Some(p)) = (pane.band, pointer) {
            let band = Rect::from_two_pos(start, (p - origin).to_pos2());
            pane.selected.clear();
            for i in 0..n {
                if cell(i).intersects(band) {
                    pane.selected.insert(pane.entry(i).path.clone());
                }
            }
            pane.band_last = Some(band);
            // (near the top or bottom edge: the list moves along)
            let clip = ui.clip_rect();
            if p.y < clip.top() + 24.0 {
                ui.scroll_with_delta(vec2(0.0, 18.0));
            } else if p.y > clip.bottom() - 24.0 {
                ui.scroll_with_delta(vec2(0.0, -18.0));
            }
            ui.ctx().request_repaint();
        }
    }
    if bg.drag_stopped() {
        pane.band = None;
    }
    // (the band fades in as the drag starts and out where it was let go, not there and gone at once)
    let held = pane.band.is_some() && bg.dragged_by(PointerButton::Primary);
    let k = ui.ctx().ease_bool(ui.scope_id().with("band-fade"), held, 0.14);
    if let Some(band) = pane.band_last.filter(|_| k > 0.0) {
        let t = &sh.theme;
        let on_screen = band.translate(origin.to_vec2());
        // (over the icons, on a layer of its own, cut to the pane: drawn under them, pictures hid
        // its edges (#117))
        let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, Id::unique(("band", pane.uid)))).with_clip_rect(ui.clip_rect());
        over.rect(on_screen, (t.radius * 0.5).min(8.0), alpha(t.accent, 0.14 * k), Stroke::new(1.0, alpha(t.accent, k)), StrokeKind::Inside);
    } else if !held {
        pane.band_last = None;
    }
    bg
}

/// things dropped on the empty part go into this folder
fn background_drop(ui: &Ui, pane: &Pane, sh: &mut Sh, bg: &Response) {
    if pane.place == Place::Collection {
        if let Some(p) = bg.dnd_release_payload::<DragFiles>() {
            sh.drop_taken = true;
            sh.act(Action::Collect(p.0.clone(), true));
        }
        return;
    }
    let Some(dir) = pane.place.dir() else { return };
    if let Some(p) = bg.dnd_release_payload::<DragFiles>() {
        drop_files(ui, sh, p.0.clone(), dir.to_path_buf());
    }
}

fn no_drag_scroll() -> egui::scroll_area::ScrollSource {
    egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..egui::scroll_area::ScrollSource::ALL }
}

fn icons_view(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let n = pane.shown.len();
    // (a new size grows or shrinks to it)
    // (each pane its own: side by side with two zooms, each kept pulling the other's along (#387))
    let z = ui.ctx().ease_value(Id::unique(("zoom", pane.uid)), sh.settings.zoom, 0.12);
    let avail = ui.available_size();
    let width = avail.x - 12.0;
    let cols = ((width / (z + 40.0).max(96.0)).floor() as usize).max(1);
    let cw = width / cols as f32;
    let line_h = 17.0;
    let ch = z + 12.0 + 3.0 * line_h + 6.0;
    let rows = n.div_ceil(cols);
    pane.cols = cols;
    pane.page = ((avail.y / ch).floor() as usize).max(1);
    // (arranged freely: each where it was put, the rest in the free places of the grid)
    let dir = pane.place.dir().map(Path::to_path_buf);
    let free = !pane.mixed() && n <= 3000 && dir.as_ref().and_then(|d| sh.folders.get(d)).is_some_and(|f| f.free);
    let grid = |i: usize| Rect::from_min_size(pos2((i % cols) as f32 * cw, (i / cols) as f32 * ch), vec2(cw, ch)).shrink(2.0);
    let slots: Vec<Rect> = if free {
        let at = dir.as_ref().and_then(|d| sh.folders.get(d)).map(|f| f.at.clone()).unwrap_or_default();
        // (kept inside the pane as it is now: put by the right edge of a wider window, it was out
        // of reach once narrower; the place kept is still the one it was put at (#383))
        let right = (width - cw).max(0.0);
        // (by the name's bytes: two names alike but for a byte that is no letter shared a place (#969))
        free_slots(n, &|i| at.get(&*crate::marks::name_key(&pane.entry(i).path)).map(|&(x, y)| (x.min(right), y)), &grid, vec2(cw, ch))
    } else {
        Vec::new()
    };
    pane.slots = slots.clone();
    let total = if free { slots.iter().map(|r| r.bottom()).fold(0.0, f32::max) + 12.0 } else { rows as f32 * ch + 12.0 };
    let mut area = egui::ScrollArea::vertical().id_salt(("icons", id)).auto_shrink([false, false]).scroll_source(no_drag_scroll());
    if std::mem::take(&mut pane.to_top) {
        area = area.vertical_scroll_offset(0.0);
    }
    // (a tab opened again: back where it was, once what it holds is there)
    if !pane.loading && !pane.entries.is_empty() {
        if let Some(at) = pane.scroll_to.take() {
            area = area.scroll_offset(at);
        }
    }
    let shown = area.show_viewport(ui, |ui, vp| {
        ui.set_height(total.max(vp.height()));
        ui.set_width(width);
        let origin = ui.max_rect().min + vec2(6.0, 6.0);
        let cell = |i: usize| if free { slots[i] } else { grid(i) };
        let bg = background(ui, pane, sh, id, ui.max_rect().min, vec2(avail.x, total.max(vp.height())), n, &|i| { let c = cell(i).translate(vec2(6.0, 6.0)); Rect::from_min_size(pos2(c.center().x - z / 2.0 - 8.0, c.top()), vec2(z + 16.0, z + 34.0)) });
        if let Some(i) = pane.reveal.take().filter(|i| *i < n) {
            ui.scroll_to_rect(cell(i).translate(origin.to_vec2()).expand(6.0), None);
        }
        let first = ((vp.min.y - 6.0) / ch).floor().max(0.0) as usize;
        let last = (((vp.max.y) / ch).ceil() as usize).min(rows);
        let todo: Vec<usize> = if free { (0..n).filter(|&i| cell(i).intersects(vp.expand(ch))).collect() } else { ((first * cols)..(last * cols).min(n)).collect() };
        for i in todo {
            let e = pane.entry(i).clone();
            let whole = cell(i).translate(origin.to_vec2());
            let renaming = pane.rename.as_ref().is_some_and(|r| r.path == e.path);
            let faded = e.hidden || (sh.clip.cut && sh.clip.paths.contains(&e.path));
            let color = if faded { sh.theme.dim } else { sh.theme.text };
            // (from all over: two lines of name, and the folder it is in under them)
            let mixed = pane.mixed();
            let g = ui.painter().layout_job(text_job(&e.name, 13.0, color, whole.width() - 10.0, if mixed { 2 } else { 3 }, true));
            let wg = mixed.then(|| ui.painter().layout_job(text_job(&e.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()), 11.5, sh.theme.dim, whole.width() - 10.0, 1, true)));
            // (a thing is its picture and its name: the room between things belongs to the folder,
            // so a rubber band can start there)
            let w = (g.size().x + 14.0).max(z + 16.0).min(whole.width());
            let h = (6.0 + z + 5.0 + g.size().y.max(line_h) + wg.as_ref().map_or(0.0, |w| w.size().y + 1.0) + 6.0).min(whole.height());
            let rect = Rect::from_min_size(pos2(whole.center().x - w / 2.0, whole.top()), vec2(w, h));
            let resp = ui.interact(rect, ui.scope_id().with(&e.path), Sense::click_and_drag());
            let look = look_of(pane, sh, &e, &resp);
            paint_back(ui, sh, rect, &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.center().x, rect.top() + 6.0 + z / 2.0), vec2(z, z));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, dir.as_deref(), &e, pic);
            diff_badge(ui, &sh.theme, pane.diffs.get(&e.path), pic);
            let text_top = pic.bottom() + 5.0;
            if renaming {
                rename_field(ui, pane, sh, id, Rect::from_min_size(pos2(whole.left() + 2.0, text_top - 2.0), vec2(whole.width() - 4.0, 22.0)), true, e.is_dir);
            } else {
                let gh = g.size().y;
                ui.painter().galley(pos2(rect.center().x, text_top), g, color);
                if let Some(w) = wg {
                    ui.painter().galley(pos2(rect.center().x, text_top + gh + 1.0), w, sh.theme.dim);
                }
            }
            item_events(ui, pane, sh, id, i, &e, &resp);
            if e.link && resp.hovered() {
                resp.on_hover_text(if e.broken { tr("A link to something that is gone").to_string() } else { trf("A link to {}", &[&std::fs::read_link(&e.path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()]) });
            } else if pane.mixed() && resp.hovered() {
                resp.on_hover_text(trf("In {}", &[&e.path.parent().map(util::tilde).unwrap_or_default()]));
            }
        }
        // (arranged freely: what is dragged from here and let go here is put there. Only a drag
        // started in this window: one let go here from another window showing this folder was
        // taken for one, moved by a press from before (#687))
        let placed = free && sh.drop_moving.is_none() && dir.as_ref().is_some_and(|d| {
            bg.dnd_hover_payload::<DragFiles>().is_some_and(|p| p.0.iter().all(|s| s.parent() == Some(d.as_path())))
        }) && !ui.input(|i| i.modifiers.command);
        // (where the drag started: gone from the input by the time it is let go)
        let press_key = Id::unique(("free-press", id));
        if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
            ui.data_mut(|d| d.insert_temp(press_key, o));
        }
        if placed {
            if let (Some(p), Some(d)) = (bg.dnd_release_payload::<DragFiles>(), dir.as_ref()) {
                let start = ui.data(|d| d.get_temp::<Pos2>(press_key));
                let mut delta = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos())).zip(start).map(|(a, b)| a - b).unwrap_or_default();
                // (the group held at an edge as one: each held there by itself, they landed on
                // top of each other (#384))
                let picked: Vec<usize> = (0..n).filter(|&i| p.0.contains(&pane.entry(i).path)).collect();
                let rects: Vec<Rect> = picked.iter().map(|&i| cell(i).expand(2.0)).collect();
                if !rects.is_empty() {
                    let (l, r, t) = rects.iter().fold((f32::MAX, f32::MIN, f32::MAX), |(l, r, t), x| (l.min(x.left()), r.max(x.left()), t.min(x.top())));
                    delta.x = delta.x.max(-l).min(((width - cw).max(0.0) - r).max(-l));
                    delta.y = delta.y.max(-t);
                }
                let moved: Vec<(String, (f32, f32))> = picked.iter().zip(&rects).map(|(&i, r)| (crate::marks::name_key(&pane.entry(i).path).into_owned(), (r.left() + delta.x, r.top() + delta.y))).collect();
                if !moved.is_empty() {
                    // (the rest stay where they are now: nothing slides into the place left)
                    let fixed = sh.folders.get(d).map(|f| f.at.clone()).unwrap_or_default();
                    let mut all: Vec<(String, (f32, f32))> = (0..n).filter(|&i| !p.0.contains(&pane.entry(i).path) && !fixed.contains_key(&*crate::marks::name_key(&pane.entry(i).path))).map(|i| {
                        let r = cell(i).expand(2.0);
                        (crate::marks::name_key(&pane.entry(i).path).into_owned(), (r.left(), r.top()))
                    }).collect();
                    all.extend(moved);
                    sh.act(Action::Place(d.clone(), all));
                }
            }
        } else {
            background_drop(ui, pane, sh, &bg);
        }
        menu::on(&bg, sh, |ui, sh| background_menu(ui, pane, sh, id));
    });
    pane.scroll = shown.state.clamped_offset();
}

/// where things go in a folder arranged freely: the ones put somewhere there, the rest in the
/// first places of the grid that nothing covers
fn free_slots(n: usize, put: &dyn Fn(usize) -> Option<(f32, f32)>, grid: &dyn Fn(usize) -> Rect, size: egui::Vec2) -> Vec<Rect> {
    let mut out = vec![Rect::NOTHING; n];
    let mut taken: Vec<Rect> = Vec::new();
    let mut rest = Vec::new();
    for (i, o) in out.iter_mut().enumerate() {
        match put(i) {
            Some((x, y)) => {
                *o = Rect::from_min_size(pos2(x, y), size).shrink(2.0);
                taken.push(o.shrink(size.x.min(size.y) * 0.2));
            }
            None => rest.push(i),
        }
    }
    let mut k = 0;
    for i in rest {
        loop {
            let r = grid(k);
            k += 1;
            if !taken.iter().any(|t| t.intersects(r)) {
                out[i] = r;
                break;
            }
        }
    }
    out
}

/// the compact view: small icons, the names beside them, in columns that go across
fn compact_view(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let n = pane.shown.len();
    let t = sh.theme.clone();
    let z = ui.ctx().ease_value(Id::unique(("zoom", pane.uid)), sh.settings.zoom, 0.12);
    let row_h = (24.0 + (z - 32.0) / 224.0 * 16.0).round();
    let ico = row_h - 6.0;
    let avail = ui.available_size();
    let col_w: f32 = (180.0 + (z - 32.0) * 0.5).clamp(170.0, 300.0);
    let rows = (((avail.y - 16.0) / row_h).floor() as usize).max(1);
    let cols = n.div_ceil(rows);
    pane.cols = 1;
    pane.rows = rows;
    pane.page = rows;
    let dir = pane.place.dir().map(Path::to_path_buf);
    let mut area = egui::ScrollArea::horizontal().id_salt(("compact", id)).auto_shrink([false, false]).scroll_source(no_drag_scroll());
    if std::mem::take(&mut pane.to_top) {
        area = area.horizontal_scroll_offset(0.0);
    }
    // (a tab opened again: back where it was, once what it holds is there)
    if !pane.loading && !pane.entries.is_empty() {
        if let Some(at) = pane.scroll_to.take() {
            area = area.scroll_offset(at);
        }
    }
    let shown = area.show_viewport(ui, |ui, vp| {
        let total = cols as f32 * col_w + 12.0;
        ui.set_width(total.max(vp.width()));
        ui.set_height(avail.y - 8.0);
        let top = ui.max_rect().min;
        let origin = top + vec2(6.0, 6.0);
        let cell = |i: usize| Rect::from_min_size(pos2((i / rows) as f32 * col_w, (i % rows) as f32 * row_h), vec2(col_w - 6.0, row_h));
        let bg = background(ui, pane, sh, id, top, vec2(total.max(vp.width()), avail.y - 8.0), n, &|i| cell(i).translate(vec2(6.0, 6.0)));
        if let Some(i) = pane.reveal.take().filter(|i| *i < n) {
            ui.scroll_to_rect(cell(i).translate(origin.to_vec2()), None);
        }
        let first = ((vp.min.x - 6.0) / col_w).floor().max(0.0) as usize;
        let last = ((vp.max.x / col_w).ceil() as usize + 1).min(cols);
        for i in (first * rows)..(last * rows).min(n) {
            let e = pane.entry(i).clone();
            let rect = cell(i).translate(origin.to_vec2());
            let resp = ui.interact(rect, ui.scope_id().with(&e.path), Sense::click_and_drag());
            let look = look_of(pane, sh, &e, &resp);
            paint_back(ui, sh, rect.shrink2(vec2(0.0, 1.0)), &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.left() + 6.0 + ico / 2.0, rect.center().y), vec2(ico, ico));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, dir.as_deref(), &e, pic);
            diff_badge(ui, &sh.theme, pane.diffs.get(&e.path), pic);
            let name_x = pic.right() + 7.0;
            let color = if look.faded { t.dim } else { t.text };
            if pane.rename.as_ref().is_some_and(|r| r.path == e.path) {
                rename_field(ui, pane, sh, id, Rect::from_min_size(pos2(name_x - 4.0, rect.center().y - 11.0), vec2((rect.right() - name_x).max(80.0), 22.0)), false, e.is_dir);
            } else {
                line(ui, pos2(name_x, rect.center().y), &e.name, 13.0, color, rect.right() - name_x - 4.0, Align2::LEFT_CENTER);
            }
            item_events(ui, pane, sh, id, i, &e, &resp);
        }
        // (the wheel goes across here)
        if ui.rect_contains_pointer(ui.clip_rect()) {
            let d = ui.input(|i| if i.modifiers.command { 0.0 } else { i.smooth_scroll_delta.y });
            if d != 0.0 {
                ui.scroll_with_delta(vec2(d, 0.0));
            }
        }
        background_drop(ui, pane, sh, &bg);
        menu::on(&bg, sh, |ui, sh| background_menu(ui, pane, sh, id));
    });
    pane.scroll = shown.state.clamped_offset();
}

fn list_view(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let n = pane.shown.len();
    let t = sh.theme.clone();
    let trash = pane.place == Place::Trash;
    let mixed = pane.mixed();
    let recent = pane.place == Place::Recent;
    let z = ui.ctx().ease_value(Id::unique(("zoom", pane.uid)), sh.settings.zoom, 0.12);
    let row_h = (26.0 + (z - 32.0) / 224.0 * 24.0).round();
    let ico = row_h - 8.0;
    let avail = ui.available_size();
    let width = avail.x - 12.0;
    let (size_w, date_w) = (92.0, 148.0);
    // (from all over: where each is, instead of its type)
    let type_w = if mixed { if width > 480.0 { (width * 0.28).clamp(150.0, 320.0) } else { 0.0 } } else if width > 620.0 { 170.0 } else { 0.0 };
    let name_w = width - size_w - date_w - type_w - 12.0;
    // the headings: a click sorts by one, another click turns it round
    let (head, _) = ui.allocate_exact_size(vec2(avail.x, 26.0), Sense::hover());
    let mut x = head.left() + 6.0;
    for (by, label, w, right) in [(SortBy::Name, tr("Name"), name_w + 12.0, false), (SortBy::Size, tr("Size"), size_w, true), (SortBy::Modified, if trash { tr("Deleted") } else if recent { tr("Opened") } else { tr("Modified") }, date_w, false), (SortBy::Type, if trash { tr("Was in") } else if mixed { tr("In") } else { tr("Type") }, type_w, false)] {
        if w <= 0.0 {
            continue;
        }
        let r = Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
        // (Recent is always newest first: its headings say so, and aren't buttons that do
        // nothing (#203))
        let resp = ui.interact(r, ui.scope_id().with(("head", label)), if recent { Sense::hover() } else { Sense::click() });
        let on = if recent { by == SortBy::Modified } else { sh.settings.sort == by };
        let text = if on { format!("{label} {}", if sh.settings.descending || recent { "↓" } else { "↑" }) } else { label.to_string() };
        let color = if on || (resp.hovered() && !recent) { t.text } else { t.dim };
        if right {
            line(ui, pos2(r.right() - 10.0, r.center().y), &text, 12.0, color, w, Align2::RIGHT_CENTER);
        } else {
            line(ui, pos2(r.left() + if by == SortBy::Name { ico + 14.0 } else { 6.0 }, r.center().y), &text, 12.0, color, w, Align2::LEFT_CENTER);
        }
        if resp.clicked() {
            if on {
                sh.settings.descending = !sh.settings.descending;
            } else {
                sh.settings.sort = by;
                sh.settings.descending = false;
            }
            sh.act(Action::Resort);
        }
        x += w;
    }
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, alpha(t.outline, 0.6)));
    let avail = ui.available_size();
    pane.cols = 1;
    pane.page = ((avail.y / row_h).floor() as usize).max(1);
    let mut area = egui::ScrollArea::vertical().id_salt(("list", id)).auto_shrink([false, false]).scroll_source(no_drag_scroll());
    if std::mem::take(&mut pane.to_top) {
        area = area.vertical_scroll_offset(0.0);
    }
    // (a tab opened again: back where it was, once what it holds is there)
    if !pane.loading && !pane.entries.is_empty() {
        if let Some(at) = pane.scroll_to.take() {
            area = area.scroll_offset(at);
        }
    }
    let shown = area.show_viewport(ui, |ui, vp| {
        let total = n as f32 * row_h + 8.0;
        ui.set_height(total.max(vp.height()));
        ui.set_width(width);
        let top = ui.max_rect().min;
        let origin = top + vec2(6.0, 4.0);
        let cell = |i: usize| Rect::from_min_size(pos2(0.0, i as f32 * row_h), vec2(width, row_h));
        let bg = background(ui, pane, sh, id, top, vec2(avail.x, total.max(vp.height())), n, &|i| cell(i).translate(vec2(6.0, 4.0)));
        if let Some(i) = pane.reveal.take().filter(|i| *i < n) {
            ui.scroll_to_rect(cell(i).translate(origin.to_vec2()), None);
        }
        let first = ((vp.min.y - 4.0) / row_h).floor().max(0.0) as usize;
        let last = ((vp.max.y / row_h).ceil() as usize + 1).min(n);
        for i in first..last {
            let e = pane.entry(i).clone();
            let rect = cell(i).translate(origin.to_vec2());
            let resp = ui.interact(rect, ui.scope_id().with(&e.path), Sense::click_and_drag());
            let look = look_of(pane, sh, &e, &resp);
            paint_back(ui, sh, rect.shrink2(vec2(0.0, 1.0)), &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.left() + 8.0 + ico / 2.0, rect.center().y), vec2(ico, ico));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, pane.place.dir(), &e, pic);
            diff_badge(ui, &sh.theme, pane.diffs.get(&e.path), pic);
            let cy = rect.center().y;
            let name_x = pic.right() + 8.0;
            let color = if look.faded { t.dim } else { t.text };
            if pane.rename.as_ref().is_some_and(|r| r.path == e.path) {
                rename_field(ui, pane, sh, id, Rect::from_min_size(pos2(name_x - 4.0, cy - 11.0), vec2((name_w - ico - 8.0).max(80.0), 22.0)), false, e.is_dir);
            } else {
                line(ui, pos2(name_x, cy), &e.name, 13.0, color, name_w - ico - 10.0, Align2::LEFT_CENTER);
            }
            let mut x = rect.left() + name_w + 12.0;
            let things = |c: u32| crate::i18n::count(c as usize, "{} thing", "{} things");
            // (a folder: how much it holds all the way down, once it is added up)
            let total = (e.is_dir && !trash && sh.settings.folder_sizes).then(|| sh.sizes.get(&e.path, e.mtime)).flatten();
            let size = match (e.is_dir, total) {
                // (some of it unreadable: "more than", not a size said as sure (#205))
                (true, Some(t)) => format!("{}{}", if t.more || t.missed { "> " } else { "" }, util::size_text(t.bytes)),
                (true, None) => e.count.map(things).unwrap_or_default(),
                (false, _) => util::size_text(e.size),
            };
            line(ui, pos2(x + size_w - 10.0, cy), &size, 12.5, t.dim, size_w, Align2::RIGHT_CENTER);
            x += size_w;
            line(ui, pos2(x + 6.0, cy), &util::time_text(if recent && e.used > 0 { e.used / 1000 } else { e.mtime }), 12.5, t.dim, date_w - 8.0, Align2::LEFT_CENTER);
            x += date_w;
            if type_w > 0.0 {
                let said = if trash { e.origin.as_ref().and_then(|o| o.parent()).map(util::tilde).unwrap_or_default() } else if mixed { e.path.parent().map(util::tilde).unwrap_or_default() } else if e.is_dir { tr("Folder").to_string() } else { mime::db().describe(&e.mime, &e.name) };
                line(ui, pos2(x + 6.0, cy), &said, 12.5, t.dim, type_w - 10.0, Align2::LEFT_CENTER);
            }
            item_events(ui, pane, sh, id, i, &e, &resp);
        }
        background_drop(ui, pane, sh, &bg);
        menu::on(&bg, sh, |ui, sh| background_menu(ui, pane, sh, id));
    });
    pane.scroll = shown.state.clamped_offset();
}

/// one pane: its things, or why there are none
fn pane_ui(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let t = sh.theme.clone();
    if pane.shown.is_empty() {
        let said = if let Some(e) = &pane.error {
            e.clone()
        } else if pane.loading {
            String::new()
        } else if pane.search.as_ref().is_some_and(|x| !x.done) || pane.search_due.is_some() {
            tr("Looking…").into()
        } else if let Some(sr) = &pane.search {
            // (some of it couldn't be read: not said as sure (#174))
            let d = crate::search::describe(&pane.filter, &pane.filters).to_lowercase();
            if sr.skipped > 0 {
                trf(if sr.skipped == 1 { "Nothing found that is {}, but {} folder or file couldn't be read" } else { "Nothing found that is {}, but {} folders or files couldn't be read" }, &[&d, &sr.skipped])
            } else {
                trf("Nothing here or in its folders is {}", &[&d])
            }
        } else if !pane.filter.is_empty() || pane.filters.any() {
            trf("Nothing here is {}", &[&(crate::search::describe(&pane.filter, &pane.filters).to_lowercase())])
        } else if pane.place == Place::Trash {
            tr("The trash is empty").into()
        } else if pane.place == Place::Recent {
            tr("Nothing was opened lately").into()
        } else if pane.place == Place::Starred {
            tr("Nothing is starred yet: right-click a file or folder, then Star").into()
        } else if pane.place == Place::Collection {
            let k = crate::keys::hint(&sh.settings.keys, "collect");
            trf("Nothing in the collection: right-click files in any folder, then Put in the collection{}", &[&(if k.is_empty() { String::new() } else { format!(" ({k})") })])
        } else if !pane.entries.is_empty() {
            tr("Only hidden files here (Ctrl+H shows them)").into()
        } else {
            tr("This folder is empty").into()
        };
        let rect = ui.available_rect_before_wrap();
        let bg = ui.interact(rect, ui.scope_id().with(("empty", id)), Sense::click());
        if bg.clicked() {
            sh.act(Action::Focus(id));
        }
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, said, FontId::proportional(14.0), t.dim);
        background_drop(ui, pane, sh, &bg);
        if pane.error.is_none() {
            menu::on(&bg, sh, |ui, sh| background_menu(ui, pane, sh, id));
        }
        return;
    }
    match sh.settings.view {
        View::Icons => icons_view(ui, pane, sh, id),
        View::List => list_view(ui, pane, sh, id),
        View::Compact => compact_view(ui, pane, sh, id),
    }
}

/// the top bar dragged where nothing is on it moves the window, as an app's own title bar does (#64).
/// Dragged: moved with the button held, not pressed (`r` must sense clicks too: one that senses
/// drags alone is dragged from the press on, also from the press of a button lying on it. Back and
/// Forward had the desktop pick the window up, smaller and see-through, and put it back)
fn moves_window(ui: &Ui, r: &egui::Response) {
    let held = Id::unique("window-pressed-bare");
    let (pressed, from, now) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.press_origin(), i.pointer.latest_pos()));
    if pressed && r.contains_pointer() {
        // (on the bar itself, or on something lying on it that is pressed by itself)
        let under: Vec<Id> = ui.ctx().interaction_snapshot(|s| s.hovered.iter().copied().filter(|w| *w != r.id).collect());
        let bare = !under.into_iter().any(|w| ui.ctx().read_response(w).is_some_and(|o| o.sense.interactive()));
        ui.data_mut(|d| d.insert_temp(held, bare.then_some(r.id)));
    }
    let far = from.zip(now).is_some_and(|(a, b)| a.distance(b) > 6.0);
    if r.dragged_by(egui::PointerButton::Primary) && far && ui.data(|d| d.get_temp::<Option<Id>>(held)).flatten() == Some(r.id) {
        ui.data_mut(|d| d.remove_temp::<Option<Id>>(held));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("window-moved"), true));
        ui.ctx().request_repaint();
    }
}

/// the path as steps to click (a click beside them: type a path)
fn path_bar(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, rect: Rect) {
    let t = sh.theme.clone();
    let r = round(&t, rect.height());
    let typing = pane.edit_path.is_some();
    let edge = if typing { Stroke::new(t.frame.max(1.0), alpha(t.accent, 0.8)) } else if t.frame > 0.0 || t.glass.is_some() { card_stroke(&t) } else { Stroke::NONE };
    ui.painter().rect(rect, r, if typing { t.raised } else { card_fill(&t) }, edge, StrokeKind::Inside);
    // (Tab pressed in it: the folder being typed completed (App::raw_input took the key))
    let complete = std::mem::take(&mut pane.complete);
    if let Some((text, fresh)) = pane.edit_path.as_mut() {
        let fid = Id::unique(("path", id));
        if complete {
            let (done, found) = util::complete_folder(text, sh.settings.hidden);
            *text = done;
            pane.completions = if found.len() > 1 { found } else { Vec::new() };
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), fid).unwrap_or_default();
            let end = text.chars().count();
            st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(end))));
            st.store(ui.ctx(), fid);
        }
        let resp = ui.put(rect.shrink2(vec2(12.0, 3.0)), egui::TextEdit::singleline(text).id(fid).frame(egui::Frame::NONE).desired_width(rect.width() - 24.0).hint_text(tr("A folder: ~/Music, /mnt/games… (Tab completes, Escape goes back)")));
        if resp.changed() {
            pane.completions.clear();
        }
        if *fresh {
            *fresh = false;
            resp.request_focus();
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), resp.id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), resp.id);
        } else if resp.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
                let typed = text.trim();
                let p = util::path_of_uri(typed).unwrap_or_else(|| util::expand(typed));
                let here = pane.place.dir().map(Path::to_path_buf).unwrap_or_else(util::home);
                sh.act(Action::Go(id, Place::Dir(util::absolute_in(&here, &p))));
            }
            pane.edit_path = None;
            pane.completions.clear();
        }
        // (Tab found more than one: they're listed under it, to type on until one is left)
        if !pane.completions.is_empty() && pane.edit_path.is_some() {
            let names = &pane.completions;
            egui::Area::new(Id::unique(("path-found", id))).order(egui::Order::Foreground).fixed_pos(rect.left_bottom() + vec2(8.0, 4.0)).interactable(false).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(170.0);
                    ui.set_max_width((rect.width() - 16.0).max(170.0));
                    for n in names.iter().take(12) {
                        ui.label(egui::RichText::new(format!("{n}/")).size(13.0).color(t.text));
                    }
                    if names.len() > 12 {
                        ui.label(egui::RichText::new(trf("and {} more", &[&(names.len() - 12)])).size(12.0).color(t.dim));
                    }
                });
            });
        }
        return;
    }
    let back = ui.interact(rect, Id::unique(("pathbar", id)), Sense::click_and_drag());
    moves_window(ui, &back);
    // the steps: Home › Music › Album, or / › mnt › games
    let mut steps: Vec<(String, Option<PathBuf>)> = Vec::new();
    match &pane.place {
        Place::Trash | Place::Recent | Place::Starred | Place::Collection => steps.push((pane.place.title(), None)),
        Place::Dir(d) => {
            // (inside an archive opened like a folder: where the archive is, then the archive, then inside it)
            let inner = crate::inside::source_of(d);
            let real = inner.as_ref().and_then(|(a, _)| a.parent().map(Path::to_path_buf));
            let d = real.as_ref().unwrap_or(d);
            let home = util::home();
            let (mut at, rest) = match d.strip_prefix(&home) {
                Ok(r) if !home.as_os_str().is_empty() => {
                    steps.push((tr("Home").into(), Some(home.clone())));
                    (home, r.to_path_buf())
                }
                _ => {
                    steps.push(("/".into(), Some(PathBuf::from("/"))));
                    (PathBuf::from("/"), d.strip_prefix("/").unwrap_or(d).to_path_buf())
                }
            };
            for c in rest.components() {
                at = at.join(c);
                steps.push((c.as_os_str().to_string_lossy().into_owned(), Some(at.clone())));
            }
            if let (Some((archive, top)), Place::Dir(here)) = (&inner, &pane.place) {
                steps.push((archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), Some(top.clone())));
                let mut at = top.clone();
                for c in here.strip_prefix(top).unwrap_or(Path::new("")).components() {
                    at = at.join(c);
                    steps.push((c.as_os_str().to_string_lossy().into_owned(), Some(at.clone())));
                }
            }
        }
    }
    let font = FontId::proportional(13.5);
    let widths: Vec<f32> = steps.iter().map(|s| ui.painter().layout_no_wrap(s.0.clone(), font.clone(), t.text).size().x + 16.0).collect();
    let sep = 12.0;
    // (too long: the first steps make way)
    let mut from = 0;
    let room = rect.width() - 40.0;
    while from + 1 < steps.len() && widths[from..].iter().sum::<f32>() + sep * (steps.len() - from) as f32 > room {
        from += 1;
    }
    let mut x = rect.left() + 6.0;
    if from > 0 {
        // (the folders that made way: a click lists them, to go to one)
        let er = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(24.0, rect.height() - 6.0));
        let more = ui.interact(er, Id::unique(("crumb-more", id)), Sense::click()).on_hover_text(tr("The folders above"));
        more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("The folders above")));
        let over = fade(ui, more.id.with("hover"), more.hovered());
        if over > 0.0 {
            ui.painter().rect_filled(er, round(&t, er.height()), alpha(t.text, 0.09 * over));
        }
        ui.painter().text(er.center(), Align2::CENTER_CENTER, "…", font.clone(), t.dim);
        menu::under(&more, sh, |ui, sh| {
            ui.set_min_width(180.0);
            for (name, path) in steps[..from].iter().rev() {
                let Some(p) = path else { continue };
                let b = menu::Item::new(ic::NONE, name).pic(places::folder_icons(p)).show(ui, sh).on_hover_text(util::tilde(p));
                if b.clicked() {
                    sh.act(Action::Go(id, Place::Dir(p.clone())));
                    ui.close();
                }
                if b.middle_clicked() {
                    sh.act(Action::NewTab(Place::Dir(p.clone())));
                    ui.close();
                }
            }
        });
        x += 28.0;
    }
    let last = steps.len() - 1;
    for (i, (name, path)) in steps.iter().enumerate().skip(from) {
        let w = widths[i].min(room.max(60.0));
        let r2 = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(w, rect.height() - 6.0));
        let resp = ui.interact(r2, Id::unique(("crumb", id, i)), Sense::click());
        // (what a screen reader says: a link to the folder)
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name.as_str()));
        let dropping = path.is_some() && resp.dnd_hover_payload::<DragFiles>().is_some();
        let over = fade(ui, resp.id.with("hover"), resp.hovered() || dropping);
        if over > 0.0 {
            ui.painter().rect_filled(r2, round(&t, r2.height()), if dropping { alpha(t.accent, 0.3) } else { alpha(t.text, 0.09 * over) });
        }
        line(ui, pos2(r2.left() + 8.0, r2.center().y), name, 13.5, if i == last { t.text } else { t.dim }, w - 14.0, Align2::LEFT_CENTER);
        if let Some(p) = path {
            if resp.clicked() {
                sh.act(Action::Go(id, Place::Dir(p.clone())));
            }
            if resp.middle_clicked() {
                sh.act(Action::NewTab(Place::Dir(p.clone())));
            }
            if let Some(d) = resp.dnd_release_payload::<DragFiles>() {
                drop_files(ui, sh, d.0.clone(), p.clone());
            }
            // (right-click: its path copied without going there)
            menu::on(&resp, sh, |ui, sh| crumb_menu(ui, sh, id, name, p, i == last));
        }
        x += w;
        if i != last {
            ui.painter().text(pos2(x + sep / 2.0, rect.center().y), Align2::CENTER_CENTER, "›", font.clone(), alpha(t.dim, 0.7));
            x += sep;
        }
    }
    if back.clicked() {
        pane.edit_path = Some((pane.place.dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(), true));
    }
    back.on_hover_cursor(egui::CursorIcon::Text);
}

/// one name in the conflict question: the one coming beside the one there (a picture of each,
/// their sizes and dates), and its own answer
fn clash_row(ui: &mut Ui, sh: &mut Sh, t: &Theme, i: usize, c: &mut crate::app::Clash, w: f32) {
    ui.set_max_width(w);
    let name = c.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    ui.label(egui::RichText::new(&name).size(13.5).strong());
    let half = (w - 12.0) / 2.0;
    ui.horizontal(|ui| {
        for (k, (said, e, other)) in [(tr("Coming"), &c.from, &c.there), (tr("There now"), &c.there, &c.from)].into_iter().enumerate() {
            if k == 1 {
                ui.add_space(12.0);
            }
            let (r, _) = ui.allocate_exact_size(vec2(half, 60.0), Sense::hover());
            ui.painter().rect_filled(r, round(t, 16.0), mix(t.bg, t.text, 0.05));
            let pic = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(48.0, 48.0));
            let x = pic.right() + 10.0;
            line(ui, pos2(x, r.top() + 14.0), said, 12.0, t.dim, r.right() - x - 6.0, Align2::LEFT_CENTER);
            match e {
                Some(e) => {
                    paint_picture(ui, sh, e, pic, false);
                    let mut size = if e.is_dir { tr("Folder").to_string() } else { util::size_text(e.size) };
                    let mut date = util::time_text(e.mtime);
                    if let Some(o) = other {
                        if !e.is_dir && !o.is_dir && e.size != o.size {
                            size.push_str(if e.size > o.size { " (bigger)" } else { " (smaller)" });
                        }
                        if e.mtime != o.mtime {
                            date.push_str(if e.mtime > o.mtime { " (newer)" } else { " (older)" });
                        }
                    }
                    line(ui, pos2(x, r.top() + 31.0), &size, 12.5, t.text, r.right() - x - 6.0, Align2::LEFT_CENTER);
                    line(ui, pos2(x, r.top() + 47.0), &date, 12.0, t.dim, r.right() - x - 6.0, Align2::LEFT_CENTER);
                }
                None => {
                    line(ui, pos2(x, r.top() + 34.0), tr("Can't be read"), 12.5, t.error, r.right() - x - 6.0, Align2::LEFT_CENTER);
                }
            }
        }
    });
    let now = match c.choice {
        Conflict::KeepBoth => 0,
        Conflict::Skip => 1,
        Conflict::Replace => 2,
    };
    if let Some(k) = segments(ui, t, Id::unique(("clash", i)), &[tr("Keep both"), tr("Skip"), tr("Replace")], now) {
        c.choice = [Conflict::KeepBoth, Conflict::Skip, Conflict::Replace][k];
    }
    let (said, colour) = match c.choice {
        Conflict::KeepBoth => (trf("The one coming is named “{}”", &[&c.both_name]), t.dim),
        Conflict::Skip => (tr("The one coming is left where it is").to_string(), t.dim),
        Conflict::Replace if c.there.as_ref().is_some_and(|e| e.is_dir && !e.link) && c.from.as_ref().is_some_and(|e| e.is_dir && !e.link) => (tr("The folders are joined: files with the same name are replaced for good (only once each new one is whole)").to_string(), t.error),
        Conflict::Replace if !c.trash => (tr("There is no trash on that drive: the one there is deleted for good once the new one is in").to_string(), t.error),
        Conflict::Replace => (tr("The one there goes to the trash once the new one is in").to_string(), t.error),
    };
    ui.label(egui::RichText::new(said).size(12.0).color(colour));
}

/// the tab menu's (and the window menu's) way back to closed tabs
fn closed_tab_items(ui: &mut Ui, sh: &mut Sh) {
    let n = sh.closed;
    let b = menu::Item::new(ic::BACK, tr("Open the closed tab again")).keys(sh, "reopen_tab").on(n > 0).show(ui, sh);
    if b.on_disabled_hover_text(tr("No tab was closed in this window")).clicked() {
        sh.act(Action::ReopenTab);
        ui.close();
    }
    if n > 0 && menu::item(ui, sh, ic::CLEAR, &if n == 1 { tr("Forget the closed tab").to_string() } else { trf("Forget the {} closed tabs", &[&n]) }).clicked() {
        sh.act(Action::ForgetClosed);
        ui.close();
    }
}

/// a path cut to fit: its end kept (the folders that tell it apart), "…/" where it begins
fn path_end(ui: &Ui, path: &str, size: f32, width: f32) -> String {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE).size().x <= width;
    if fits(path) {
        return path.to_string();
    }
    let mut rest = path;
    while let Some(i) = rest.trim_start_matches('/').find('/') {
        rest = &rest.trim_start_matches('/')[i..];
        let cut = format!("…{rest}");
        if fits(&cut) {
            return cut;
        }
    }
    format!("…{rest}")
}

/// a part of a window that slides open and shut: as tall as `k` (0 to 1) of what is in it, the
/// rest cut off, fading with it. What is in it is drawn (and measured) while any of it shows
fn unfold(ui: &mut Ui, id: Id, k: f32, add: impl FnOnce(&mut Ui)) {
    if k <= 0.0 {
        return;
    }
    if k >= 1.0 {
        let r = ui.scope(add).response.rect;
        ui.data_mut(|d| d.insert_temp(id, r.height()));
        return;
    }
    // (how tall it is whole: known from the last time it was drawn)
    let full = ui.data(|d| d.get_temp::<f32>(id));
    let gap = ui.spacing().item_spacing.y;
    let at = ui.cursor().min;
    let w = ui.available_width();
    let h = full.unwrap_or(0.0) * k;
    let shown = Rect::from_min_size(at, vec2(w, h));
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(Rect::from_min_size(at, vec2(w, f32::INFINITY))).layout(*ui.layout()));
    child.set_clip_rect(shown.intersect(ui.clip_rect()));
    child.multiply_opacity(k);
    add(&mut child);
    let whole = child.min_rect().height();
    child.data_mut(|d| d.insert_temp(id, whole));
    ui.allocate_rect(shown, Sense::hover());
    // (the space after it comes with it)
    ui.add_space(-gap * (1.0 - k));
    if full.is_none() {
        ui.ctx().request_discard("a part measured as it opens"); // (not words)
    }
}

/// one job going on, in the progress window: what it is doing, from where to where, the file it
/// is on, how far, how fast, what is left and about how long, and its own Pause and Cancel. With
/// `more`, how its speed went along the way, and its places in full
fn job_card(ui: &mut Ui, t: &Theme, j: &crate::ops::JobRef, more: bool, alone: bool) {
    use crate::ops::Unit;
    let open = tween(ui.ctx(), Id::unique("job-more"), if more { 1.0 } else { 0.0 }, 0.22, OUT_CUBIC);
    let paused = j.paused.load(Ordering::Relaxed);
    let w = ui.available_width();
    let ink = if paused { t.dim } else { t.accent };
    let (r, _) = ui.allocate_exact_size(vec2(w, 19.0), Sense::hover());
    line(ui, pos2(r.left(), r.center().y), &j.headline(), 13.5, t.text, w, Align2::LEFT_CENTER);
    // (the file it is on, and how far along the whole is)
    let f = j.fraction();
    let note = j.note.lock().unwrap().clone();
    let (r, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    // (one job alone: the window's own first line says how far it is)
    let pw = match f {
        Some(f) if !alone => line(ui, pos2(r.right(), r.center().y), &format!("{:.0}%", (f * 100.0).floor()), 12.5, t.text, 60.0, Align2::RIGHT_CENTER),
        _ => 0.0,
    };
    line(ui, pos2(r.left(), r.center().y), &note, 12.0, t.dim, w - pw - 12.0, Align2::LEFT_CENTER);
    let unit = j.unit();
    let (total, done) = (j.total.load(Ordering::Relaxed), j.done.load(Ordering::Relaxed));
    let speed = j.speed();
    let speed_said = speed.map(|v| match unit {
        Unit::Items => trf("{} items/s", &[&(crate::pace::count_text(v.round() as u64))]),
        _ => format!("{}/s", util::size_text(v as u64)),
    });
    // (how far: a bar; with more details, how fast it went along the way, as far as it is)
    let pace = j.pace.lock().unwrap().clone();
    // (the bar grows into it and back as the details open and shut; so it does when there is
    // first enough to draw it from)
    let graph = f.is_some() && unit != Unit::Parts && pace.graph.len() >= 2 && pace.top() > 0.0;
    let g = open * tween(ui.ctx(), Id::unique(("job-graph", j.id)), if graph { 1.0 } else { 0.0 }, 0.22, OUT_CUBIC);
    let (space, _) = ui.allocate_exact_size(vec2(w, 8.0 + 50.0 * g), Sense::hover());
    if graph && g > 0.0 {
        let plot = space;
        let r = t.corner(40.0).min(6.0);
        let mut p = ui.painter().with_clip_rect(plot);
        p.multiply_opacity(g);
        p.rect_filled(plot, r, mix(t.panel, t.text, 0.06));
        let f = f.unwrap_or(0.0);
        let top = pace.top() * 1.25;
        let at = |x: f32, v: f32| pos2(plot.left() + plot.width() * x.clamp(0.0, 1.0), plot.bottom() - (plot.height() - 4.0) * (v / top).clamp(0.0, 1.0));
        // (what is done, lightly; under the line, more)
        p.rect_filled(Rect::from_min_max(plot.min, pos2(plot.left() + plot.width() * f, plot.bottom())), egui::CornerRadius { nw: r as u8, sw: r as u8, ne: 0, se: 0 }, alpha(ink, 0.10));
        let mut pts: Vec<Pos2> = Vec::with_capacity(pace.graph.len() + 2);
        pts.push(at(0.0, pace.graph[0].1));
        pts.extend(pace.graph.iter().map(|(x, v)| at(*x, *v)));
        pts.push(at(f, pace.graph.last().map_or(0.0, |g| g.1)));
        let mut mesh = egui::Mesh::default();
        let fill = alpha(ink, 0.30);
        for (k, q) in pts.iter().enumerate() {
            mesh.colored_vertex(*q, fill);
            mesh.colored_vertex(pos2(q.x, plot.bottom()), fill);
            if k > 0 {
                let b = (k as u32 - 1) * 2;
                mesh.add_triangle(b, b + 1, b + 2);
                mesh.add_triangle(b + 1, b + 3, b + 2);
            }
        }
        p.add(egui::Shape::mesh(mesh));
        p.add(egui::Shape::line(pts, Stroke::new(1.5, ink)));
        // (the speed now: a line across, said at its end)
        if let (Some(v), Some(said)) = (speed, &speed_said) {
            let y = at(0.0, v as f32).y;
            p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, alpha(t.text, 0.35)));
            let above = y - plot.top() > 20.0;
            if g > 0.6 {
                line(ui, pos2(plot.right() - 8.0, if above { y - 9.0 } else { y + 10.0 }), &trf("Speed: {}", &[&said]), 11.5, t.text, plot.width() - 16.0, Align2::RIGHT_CENTER);
            }
        }
    }
    if g < 1.0 {
        let bar = Rect::from_min_size(space.min, vec2(w, 8.0));
        let mut p = ui.painter().clone();
        p.multiply_opacity(1.0 - g);
        p.rect_filled(bar, pill(t, 8.0), mix(t.panel, t.text, 0.10));
        match f {
            Some(f) => {
                // (it moves along smoothly, not in jumps)
                let f = ui.ctx().ease_value(Id::unique(("job-bar", j.id)), f, 0.25);
                p.rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * f).max(if f > 0.0 { bar.height() } else { 0.0 }), bar.height())), pill(t, 8.0), ink);
            }
            None => {
                // (no telling how far: a piece that goes back and forth; still while it is paused)
                let k = if paused { 0.5 } else { to_and_fro(ui) };
                p.rect_filled(Rect::from_min_size(pos2(bar.left() + (bar.width() - 60.0) * k, bar.top()), vec2(60.0, bar.height())), pill(t, 8.0), ink);
            }
        }
    }
    // (about how long, and how fast; then what is left, beside its buttons)
    let graphed = graph && g > 0.5;
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let first = if paused {
        tr("Paused").to_string()
    } else {
        match j.left() {
            Some(d) => crate::pace::left_text(d),
            // (not enough to go on yet; where there is no telling how far, nothing is promised)
            None if f.is_some_and(|f| f < 1.0) || j.ran() < 3.0 => tr("Working out…").to_string(),
            None => String::new(),
        }
    };
    let fw = line(ui, pos2(r.left(), r.center().y), &first, 12.5, t.text, w, Align2::LEFT_CENTER);
    if let Some(v) = speed_said.filter(|_| !paused && !graphed) {
        line(ui, pos2(r.left() + fw, r.center().y), &if first.is_empty() { v } else { format!("  ·  {v}") }, 12.0, t.dim, w - fw, Align2::LEFT_CENTER);
    }
    let mut said: Vec<String> = Vec::new();
    let (items, items_done) = (j.items.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed));
    let many = |n: u64| trf(if n == 1 { "{} item" } else { "{} items" }, &[&crate::pace::count_text(n)]);
    let size_left = (unit == Unit::Bytes && total > 0).then(|| {
        let left = util::size_text(total.saturating_sub(done));
        if more { trf("{} of {}", &[&left, &(util::size_text(total))]) } else { left }
    });
    match (items > 0, size_left) {
        (true, Some(size)) => said.push(trf("{} left ({})", &[&(many(items.saturating_sub(items_done))), &size])),
        (true, None) => said.push(trf("{} left", &[&(many(items.saturating_sub(items_done)))])),
        (false, Some(size)) if items_done > 0 => said.push(trf("{} done, {} left", &[&(many(items_done)), &size])),
        (false, Some(size)) => said.push(trf("{} left", &[&size])),
        (false, None) if items_done > 0 => said.push(trf("{} done", &[&(many(items_done))])),
        _ => {}
    }
    let route = j.route.lock().unwrap().clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let moving = route.as_ref().is_some_and(|r| r.moving);
            let stops = match (&route, unit) {
                (Some(_), _) if moving => tr("Stops the move. What is moved already stays where it went (Undo brings it back); the rest stays where it is, and nothing is left half-moved"),
                (Some(_), _) => tr("Stops the copy. What is copied already stays (Undo takes it away); the file it is on is not left half-written"),
                (None, Unit::Items) => tr("Stops deleting. What is deleted already is gone; the rest stays"),
                _ => tr("Stops it. Nothing half-made is left"),
            };
            if ui.add(egui::Button::new(egui::RichText::new(tr("Cancel")).size(12.5)).min_size(vec2(66.0, 24.0))).on_hover_text(stops).clicked() {
                j.cancel.store(true, Ordering::Relaxed);
                j.paused.store(false, Ordering::Relaxed);
            }
            if ui.add(egui::Button::new(egui::RichText::new(if paused { tr("Resume") } else { tr("Pause") }).size(12.5)).min_size(vec2(66.0, 24.0))).on_hover_text(if paused { tr("Goes on from where it was held") } else { tr("Holds it where it is, until you let it go on") }).clicked() {
                j.paused.store(!paused, Ordering::Relaxed);
            }
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
            line(ui, pos2(r.left(), r.center().y), &said.join("  ·  "), 12.0, t.dim, w - 6.0, Align2::LEFT_CENTER);
        });
    });
    unfold(ui, Id::unique(("job-places", j.id)), open, |ui| {
        // (its places in full: the end of each, where the names that tell them apart are)
        let places = j.what.lock().unwrap().as_ref().map(|wh| (wh.from.clone(), wh.to.clone())).unwrap_or_default();
        let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        match places {
            (Some(a), Some(b)) if a != b => {
                let half = (w - 34.0) / 2.0;
                let aw = line(ui, pos2(r.left(), r.center().y), &path_end(ui, &util::tilde(&a), 12.0, half), 12.0, t.dim, half, Align2::LEFT_CENTER);
                let arrow = line(ui, pos2(r.left() + aw + 8.0, r.center().y), "→", 12.0, t.dim, 18.0, Align2::LEFT_CENTER);
                line(ui, pos2(r.left() + aw + arrow + 16.0, r.center().y), &path_end(ui, &util::tilde(&b), 12.0, w - aw - arrow - 16.0), 12.0, t.dim, w - aw - arrow - 16.0, Align2::LEFT_CENTER);
            }
            (Some(a), _) | (None, Some(a)) => {
                line(ui, pos2(r.left(), r.center().y), &path_end(ui, &util::tilde(&a), 12.0, w), 12.0, t.dim, w, Align2::LEFT_CENTER);
            }
            _ => {}
        }
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
}

/// a step of the path, right-clicked: go there, or copy its path or its file address
fn crumb_menu(ui: &mut Ui, sh: &mut Sh, id: PaneId, name: &str, p: &Path, here: bool) {
    ui.set_min_width(210.0);
    if !here && menu::item(ui, sh, ic::OPEN, tr("Open")).clicked() {
        sh.act(Action::Go(id, Place::Dir(p.to_path_buf())));
        ui.close();
    }
    if menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
        sh.act(Action::NewTab(Place::Dir(p.to_path_buf())));
        ui.close();
    }
    menu::sep(ui);
    if menu::item(ui, sh, ic::PATH, tr("Copy path")).on_hover_text(p.to_string_lossy()).clicked() {
        sh.act(Action::CopyText(p.to_string_lossy().into_owned(), trf("Copied the path of “{}”", &[&name])));
        ui.close();
    }
    let uri = util::uri_of(p);
    if menu::item(ui, sh, ic::LINK, tr("Copy its file address")).on_hover_text(trf("{} (for a browser or a document)", &[&uri])).clicked() {
        sh.act(Action::CopyText(uri, trf("Copied the file address of “{}”", &[&name])));
        ui.close();
    }
}

const SIDE_ROW: f32 = 32.0;

/// one folder in the side bar's tree, and (opened) the folders in it
#[allow(clippy::too_many_arguments)]
fn tree_ui(ui: &mut Ui, sh: &mut Sh, id: PaneId, here: Option<&Path>, dir: &Path, name: &str, icons: &[String], depth: usize, here_row: &mut Option<Rect>) {
    let t = sh.theme.clone();
    let open = sh.tree.open.contains(dir);
    let on = here == Some(dir);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let dropping = resp.dnd_hover_payload::<DragFiles>().is_some();
    let over = tween(ui.ctx(), resp.id.with("hover"), ((resp.hovered() && !on) || dropping) as u8 as f32, 0.16, OUT_CUBIC);
    if over > 0.003 {
        ui.painter().rect_filled(rect, round(&t, rect.height()), if dropping { alpha(t.accent, 0.3 * over) } else { alpha(t.text, 0.07 * over) });
    }
    if on {
        *here_row = Some(rect);
    }
    let x = rect.left() + 6.0 + depth as f32 * 14.0;
    // (the arrow: opens or closes it)
    let arrow = Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(16.0, 22.0));
    let kids = sh.tree.kids.get(dir).map(|k| !k.is_empty());
    if kids != Some(false) {
        let c = arrow.center();
        let pts = if open { vec![c + vec2(-3.5, -1.5), c + vec2(3.5, -1.5), c + vec2(0.0, 2.5)] } else { vec![c + vec2(-1.5, -3.5), c + vec2(2.5, 0.0), c + vec2(-1.5, 3.5)] };
        ui.painter().add(egui::Shape::convex_polygon(pts, t.dim, Stroke::NONE));
    }
    let pic = Rect::from_center_size(pos2(x + 26.0, rect.center().y), vec2(16.0, 16.0));
    let mut names_all = icons.to_vec();
    if names_all.is_empty() {
        names_all = places::folder_icons(dir);
    }
    let what = if dir == Path::new("/") { What::Computer } else { side_icons::of_folder(dir) };
    side_icon(ui, sh, what, &names_all, pic, false);
    line(ui, pos2(pic.right() + 8.0, rect.center().y), name, 13.0, t.text, (rect.right() - pic.right() - 12.0).max(10.0), Align2::LEFT_CENTER);
    let on_arrow = resp.interact_pointer_pos().is_some_and(|p| p.x < arrow.right() + 2.0);
    if resp.clicked() {
        if on_arrow {
            if open {
                sh.tree.open.remove(dir);
            } else {
                sh.tree.open.insert(dir.to_path_buf());
                sh.tree.refresh(dir, ui.ctx());
            }
        } else {
            sh.act(Action::Go(id, Place::Dir(dir.to_path_buf())));
        }
    }
    if resp.double_clicked() && !on_arrow {
        if open {
            sh.tree.open.remove(dir);
        } else {
            sh.tree.open.insert(dir.to_path_buf());
            sh.tree.refresh(dir, ui.ctx());
        }
    }
    if resp.middle_clicked() {
        sh.act(Action::NewTab(Place::Dir(dir.to_path_buf())));
    }
    if let Some(d) = resp.dnd_release_payload::<DragFiles>() {
        if !d.0.iter().any(|p| p == dir) {
            drop_files(ui, sh, d.0.clone(), dir.to_path_buf());
        }
    }
    let d2 = dir.to_path_buf();
    menu::on(&resp.on_hover_text(util::tilde(dir)), sh, |ui, sh| {
        if menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
            sh.act(Action::NewTab(Place::Dir(d2.clone())));
            ui.close();
        }
    });
    if open && depth < 16 {
        let hidden = sh.settings.hidden;
        let ctx = ui.ctx().clone();
        match sh.tree.kids_of(dir, hidden, &ctx) {
            Some(v) => {
                // (the first 400, the one the shown folder is in too; the rest said, and a click
                // away: they were left out without a word (#263))
                let on_way = v.iter().skip(400).find(|k| here.is_some_and(|h| h.starts_with(k))).cloned();
                for k in v.iter().take(400).chain(on_way.iter()) {
                    let n = k.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    tree_ui(ui, sh, id, here, k, &n, &[], depth + 1, here_row);
                }
                if v.len() > 400 {
                    let more = v.len() - 400 - usize::from(on_way.is_some());
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    ui.painter().text(pos2(r.left() + 6.0 + (depth + 1) as f32 * 14.0 + 20.0, r.center().y), Align2::LEFT_CENTER, trf("{} more folders: open it to see them", &[&more]), egui::FontId::proportional(12.0), t.dim);
                    if resp.clicked() {
                        sh.act(Action::Go(id, Place::Dir(dir.to_path_buf())));
                    }
                }
            }
            None => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                spinner(ui, 12.0, t.dim, Rect::from_center_size(pos2(r.left() + 6.0 + (depth + 1) as f32 * 14.0 + 26.0, r.center().y), vec2(12.0, 12.0)));
            }
        }
    }
}

/// a side bar row's picture: the icon set's, or the style's own drawing in the words' colour (#73)
fn side_icon(ui: &Ui, sh: &mut Sh, what: What, icons: &[String], pic: Rect, dim: bool) {
    let px = (pic.width() * ui.ctx().pixels_per_point()).round() as u32;
    match sh.icons.own_drawing(ui.ctx(), sh.settings.side_icons, what, px) {
        Some(id) => {
            ui.painter().image(id, pic, UV, if dim { sh.theme.dim } else { sh.theme.text });
        }
        None => icon(ui, sh, icons, pic, if dim { Color32::WHITE.gamma_multiply(0.5) } else { Color32::WHITE }),
    }
}

fn side_row(ui: &mut Ui, sh: &mut Sh, what: What, icons: &[String], name: &str, active: bool, dim: bool) -> Response {
    let t = sh.theme.clone();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), SIDE_ROW), Sense::click());
    // (read out by its name, as a link)
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
    let r = round(&t, rect.height());
    let dropping = resp.dnd_hover_payload::<DragFiles>().is_some();
    // (as Settings' list: the hover's tint comes in over 160 ms, easing out, and the row's words
    // and icon lean 3 px in)
    let over = tween(ui.ctx(), resp.id.with("hover"), ((resp.hovered() && !active) || dropping) as u8 as f32, 0.16, OUT_CUBIC);
    if over > 0.003 {
        ui.painter().rect_filled(rect, r, if dropping { alpha(t.accent, 0.3 * over) } else { alpha(t.text, 0.07 * over) });
    }
    let rect = rect.translate(vec2(3.0 * over, 0.0));
    let pic = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(18.0, 18.0));
    side_icon(ui, sh, what, icons, pic, dim);
    line(ui, pos2(pic.right() + 10.0, rect.center().y), name, 13.5, if dim { t.dim } else { t.text }, rect.right() - pic.right() - 18.0, Align2::LEFT_CENTER);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// the tabs' marker of the open one, moving as the side bar's (and Settings' list): its pill
/// glides to the tab picked (520 ms, a touch past and back), and an accent line under it
/// stretches on the way, its head there first (260 ms, easing out), its tail catching up
fn tab_marker(ui: &Ui, key: Id, slot: egui::layers::ShapeIdx, origin: Pos2, on: Option<Rect>, fill: Color32, mark: Color32, r: CornerRadius) {
    let rel = match on {
        Some(rect) => {
            let rel = rect.translate(-origin.to_vec2());
            ui.data_mut(|d| d.insert_temp(key, rel));
            rel
        }
        None => match ui.data(|d| d.get_temp::<Rect>(key)) {
            Some(r) => r,
            None => return,
        },
    };
    let ctx = ui.ctx();
    let x = tween(ctx, key.with("x"), rel.left(), 0.52, SPRING);
    let w = tween(ctx, key.with("w"), rel.width(), 0.52, SPRING);
    let mid = rel.center().x;
    let head = tween(ctx, key.with("head"), mid, 0.26, OUT_CUBIC);
    let tail = tween(ctx, key.with("tail"), mid, 0.52, SPRING);
    let shown = tween(ctx, key.with("on"), on.is_some() as u8 as f32, 0.16, OUT_CUBIC);
    if shown <= 0.003 {
        ui.painter().set(slot, egui::Shape::Noop);
        return;
    }
    let pill = Rect::from_min_size(origin + vec2(x, rel.top()), vec2(w, rel.height()));
    let half = 12.0;
    let line = Rect::from_min_max(origin + vec2(head.min(tail) - half, rel.bottom() - 3.0), origin + vec2(head.max(tail) + half, rel.bottom()));
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(pill, r, fill.gamma_multiply(shown)),
            egui::Shape::rect_filled(line, if r == CornerRadius::ZERO { r } else { CornerRadius::same(2) }, mark.gamma_multiply(shown)),
        ]),
    );
}

/// the side bar's marker of where you are, moving as Monolith's Settings list does: the
/// highlight glides to the row picked (520 ms, a touch past and back), and an accent mark at its
/// left stretches on the way, its head there first (260 ms, easing out), its tail catching up
fn side_marker(ui: &Ui, key: Id, slot: egui::layers::ShapeIdx, origin: Pos2, on: Option<Rect>, fill: Color32, mark: Color32, r: CornerRadius) {
    let rel = match on {
        Some(rect) => {
            let rel = rect.translate(-origin.to_vec2());
            ui.data_mut(|d| d.insert_temp(key, rel));
            rel
        }
        None => match ui.data(|d| d.get_temp::<Rect>(key)) {
            Some(r) => r,
            None => return,
        },
    };
    let ctx = ui.ctx();
    let head = tween(ctx, key.with("head"), rel.top(), 0.26, OUT_CUBIC);
    let tail = tween(ctx, key.with("tail"), rel.top(), 0.52, SPRING);
    let x = tween(ctx, key.with("x"), rel.left(), 0.52, SPRING);
    let w = tween(ctx, key.with("w"), rel.width(), 0.52, SPRING);
    let shown = tween(ctx, key.with("on"), on.is_some() as u8 as f32, 0.16, OUT_CUBIC);
    if shown <= 0.003 {
        ui.painter().set(slot, egui::Shape::Noop);
        return;
    }
    let h = rel.height();
    let pill = Rect::from_min_size(origin + vec2(x, tail), vec2(w, h));
    let mh = 18.0 + (head - tail).abs();
    let mark_rect = Rect::from_min_size(origin + vec2(x - 7.0, head.min(tail) + (h - 18.0) / 2.0), vec2(4.0, mh));
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(pill, r, fill.gamma_multiply(shown)),
            egui::Shape::rect_filled(mark_rect, if r == CornerRadius::ZERO { r } else { CornerRadius::same(2) }, mark.gamma_multiply(shown)),
        ]),
    );
}

// ---- Settings ------------------------------------------------------------------------------

/// a switch: the whole row is clicked, the knob slides across its pill
/// Settings → Drives: a tick for each drive (plugged in now, or picked before and out now)
fn pick_drives(ui: &mut Ui, t: &Theme, s: &mut crate::settings::Settings, here: &[crate::udisks::Pickable], acts: &mut Vec<Action>) {
    let mut rows: Vec<(String, String, String)> = here
        .iter()
        .map(|d| {
            let kind = if d.removable { tr("plugged in") } else { tr("inside the computer") };
            let about = if d.at.is_empty() { kind.to_string() } else { trf("{} · mounted at {}", &[&kind, &d.at]) };
            (d.id.clone(), d.name.clone(), about)
        })
        .collect();
    for (id, name) in &s.automount_only {
        if !rows.iter().any(|r| &r.0 == id) {
            rows.push((id.clone(), name.clone(), tr("not plugged in now").into()));
        }
    }
    ui.indent("pick-drives", |ui| {
        if rows.is_empty() {
            ui.label(egui::RichText::new(tr("No drives to pick: plug one in and it shows here.")).size(12.0).color(t.dim));
        }
        for (id, name, about) in rows {
            let mut on = s.automount_only.contains_key(&id);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, egui::RichText::new(&name).size(13.0).color(t.text)).changed() {
                    if on {
                        s.automount_only.insert(id.clone(), name.clone());
                    } else {
                        s.automount_only.remove(&id);
                    }
                    acts.push(Action::Save);
                }
                ui.label(egui::RichText::new(about).size(11.5).color(t.dim));
            });
        }
        if s.automount && !s.automount_internal && here.iter().any(|d| !d.removable) {
            ui.label(egui::RichText::new(tr("Drives inside the computer also need \"Mount the computer's other drives at login\".")).size(11.5).color(t.dim));
        }
    });
    ui.add_space(4.0);
}

fn switch(ui: &mut Ui, t: &Theme, on: &mut bool, title: &str, about: &str, enabled: bool) -> bool {
    let w = ui.available_width();
    let text_w = w - 66.0;
    let dim = if enabled { 1.0 } else { 0.45 };
    let tg = ui.painter().layout_job(text_job(title, 13.5, t.text.gamma_multiply(dim), text_w, 2, false));
    let ag = (!about.is_empty()).then(|| ui.painter().layout_job(text_job(about, 12.0, t.dim.gamma_multiply(dim), text_w, 4, false)));
    let h = (tg.size().y + ag.as_ref().map_or(0.0, |g| g.size().y + 2.0) + 14.0).max(38.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    // (what a screen reader says: a checkbox, its words, on or off)
    let now = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, now, title));
    let over = fade(ui, resp.id.with("hover"), enabled && resp.hovered());
    if over > 0.0 {
        ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), round(t, 40.0), alpha(t.text, 0.05 * over));
    }
    let k = ease(ui.ctx().ease_bool(resp.id.with("on"), *on, 0.18));
    let track = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(42.0, 24.0));
    let off_fill = mix(t.bg, t.text, if t.dark { 0.18 } else { 0.22 });
    ui.painter().rect_filled(track, pill(t, 24.0), mix(off_fill, t.accent, k).gamma_multiply(dim));
    let x = egui::lerp(track.left() + 12.0..=track.right() - 12.0, k);
    let knob = mix(mix(t.text, t.bg, 0.1), t.on_accent, k).gamma_multiply(dim);
    // (pressed: the knob stretches a little, as switches do)
    let stretch = if resp.is_pointer_button_down_on() { 4.0 } else { 0.0 };
    let kr = Rect::from_center_size(pos2(x, track.center().y), vec2(17.0 + stretch, 17.0));
    ui.painter().rect_filled(kr, pill(t, 17.0), knob);
    let top = rect.top() + 7.0;
    let th = tg.size().y;
    ui.painter().galley(pos2(rect.left(), top), tg, t.text);
    if let Some(g) = ag {
        ui.painter().galley(pos2(rect.left(), top + th + 2.0), g, t.dim);
    }
    changed
}

/// a choice of a few, side by side in a pill: the marker glides to the one picked
fn segments(ui: &mut Ui, t: &Theme, id: Id, names: &[&str], now: usize) -> Option<usize> {
    let w = ui.available_width();
    let h = 32.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter().rect_filled(rect, round(t, h), mix(t.bg, t.text, 0.07));
    let seg = w / names.len() as f32;
    let x = ui.ctx().ease_value(id.with("x"), now as f32 * seg, 0.2);
    let pill = Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(seg, h)).shrink(3.0);
    ui.painter().rect_filled(pill, round(t, pill.height()), alpha(t.accent, if t.dark { 0.34 } else { 0.24 }));
    let mut picked = None;
    for (i, n) in names.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * seg, rect.top()), vec2(seg, h));
        let resp = ui.interact(r, id.with(i), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == now, *n));
        if resp.clicked() && i != now {
            picked = Some(i);
        }
        let near = 1.0 - ((x - i as f32 * seg).abs() / seg).min(1.0);
        let c = mix(if resp.hovered() { t.text } else { t.dim }, t.text, near);
        // (words too long for their part, in another language: smaller, then cut short (#63))
        let room = seg - 12.0;
        let mut g = ui.painter().layout_job(text_job(n, 13.0, c, f32::INFINITY, 1, false));
        if g.size().x > room {
            g = ui.painter().layout_job(text_job(n, (13.0 * room / g.size().x).max(11.0), c, room, 1, false));
        }
        ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    }
    picked
}

/// the side bar's icon styles as cards, some of each one's icons on it: as many to a row as fit,
/// so another style is one more card (#73)
fn style_cards(ui: &mut Ui, t: &Theme, icons: &mut crate::icons::Icons, now: side_icons::Style) -> Option<side_icons::Style> {
    let (gap, h) = (10.0, 70.0);
    let w = ui.available_width();
    let per = (((w + gap) / (190.0 + gap)).floor() as usize).clamp(1, side_icons::Style::ALL.len());
    let cw = (w - gap * (per as f32 - 1.0)) / per as f32;
    let mut picked = None;
    for row in side_icons::Style::ALL.chunks(per) {
        let (line_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        for (i, st) in row.iter().enumerate() {
            let r = Rect::from_min_size(line_rect.min + vec2(i as f32 * (cw + gap), 0.0), vec2(cw, h));
            let resp = ui.interact(r, Id::unique(("side-style", st.key())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *st == now, st.name()));
            if resp.clicked() && *st != now {
                picked = Some(*st);
            }
            let on = fade(ui, resp.id.with("on"), *st == now);
            let over = fade(ui, resp.id.with("hover"), resp.hovered());
            let cr = round(t, 40.0);
            ui.painter().rect(r, cr, mix(mix(t.bg, t.text, 0.07 + 0.05 * over), t.accent, 0.22 * on), Stroke::new(1.5, alpha(t.accent, on)), StrokeKind::Inside);
            let step = ((cw - 24.0) / side_icons::SAMPLE.len() as f32).min(30.0);
            let left = r.center().x - step * side_icons::SAMPLE.len() as f32 / 2.0;
            for (k, what) in side_icons::SAMPLE.iter().enumerate() {
                let pic = Rect::from_center_size(pos2(left + (k as f32 + 0.5) * step, r.top() + 25.0), vec2(18.0, 18.0));
                let px = (18.0 * ui.ctx().pixels_per_point()).round() as u32;
                match icons.own_drawing(ui.ctx(), *st, *what, px) {
                    Some(id) => { ui.painter().image(id, pic, UV, t.text); }
                    None => if let Some(id) = icons.get_in(ui.ctx(), what.set_names(), px, None) { ui.painter().image(id, pic, UV, Color32::WHITE); },
                }
            }
            let g = ui.painter().layout_job(text_job(st.name(), 13.0, mix(t.dim, t.text, on.max(over)), cw - 20.0, 1, false));
            ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 12.0 - g.size().y), g, t.text);
        }
    }
    picked
}

/// a number picked along a line, none at the left: dragged, clicked, or the arrow keys; what it
/// is now said at the right
fn slide(ui: &mut Ui, t: &Theme, id: Id, title: &str, v: &mut f32, max: f32, said: &str) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let said_w = 96.0;
    let grip = 18.0;
    let reach = Rect::from_min_max(rect.min, pos2(rect.right() - said_w, rect.bottom()));
    let track = Rect::from_min_max(pos2(reach.left() + grip / 2.0, rect.center().y - 3.0), pos2(reach.right() - grip / 2.0, rect.center().y + 3.0));
    let resp = ui.interact(reach, id, Sense::click_and_drag());
    let was = *v;
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) {
        *v = (((p.x - track.left()) / track.width()).clamp(0.0, 1.0) * max).round();
    }
    if resp.has_focus() {
        let step = ui.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32) as f32;
        *v = (*v + step).clamp(0.0, max);
    }
    let now = *v;
    resp.widget_info(|| egui::WidgetInfo::slider(true, now as f64, title));
    let over = fade(ui, id.with("hover"), resp.hovered() || resp.is_pointer_button_down_on() || resp.has_focus());
    let x = egui::lerp(track.left()..=track.right(), (now / max).clamp(0.0, 1.0));
    ui.painter().rect_filled(track, pill(t, track.height()), mix(t.bg, t.text, if t.dark { 0.18 } else { 0.22 }));
    ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), pill(t, track.height()), t.accent);
    let knob = Rect::from_center_size(pos2(x, track.center().y), vec2(grip, grip));
    if over > 0.0 {
        ui.painter().rect_filled(knob.expand(5.0 * over), pill(t, grip + 10.0 * over), alpha(t.accent, 0.18 * over));
    }
    ui.painter().rect(knob, pill(t, grip), t.accent, Stroke::new(2.0, mix(t.panel, t.text, 0.04)), StrokeKind::Inside);
    line(ui, pos2(rect.right(), rect.center().y), said, 13.0, t.dim, said_w - 12.0, Align2::RIGHT_CENTER);
    *v != was
}

/// a group of settings: its name, then its rows on a rounded card
fn section(ui: &mut Ui, t: &Theme, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).size(12.0).strong().color(t.accent));
    });
    egui::Frame::new()
        .fill(mix(t.panel, t.text, 0.04))
        .stroke(if t.frame > 0.0 { Stroke::new(t.frame.min(2.0), t.frame_colour) } else { Stroke::NONE })
        .corner_radius(if t.square() { 0 } else { (t.radius + 4.0).min(24.0).round() as u8 })
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            body(ui);
        });
}

/// a label on the left, what changes it on the right
fn labelled(ui: &mut Ui, label: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// a setting's name and what it does, above the control that changes it (as a switch has them)
fn titled(ui: &mut Ui, t: &Theme, title: &str, about: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).size(13.5).color(t.text));
    if !about.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(about).size(12.0).color(t.dim)).wrap());
    }
}

/// Settings' pages, in the list at the left
pub(crate) const SETTING_PAGES: [&str; 10] = [words!("Look"), words!("Icons"), words!("Panels"), words!("Files"), words!("Status bar"), words!("Toolbar"), words!("Conversion"), words!("Drives"), words!("Menu items"), words!("Keys")];

/// Settings (the menu, Ctrl+,): a list of pages at the left, the one picked at the right
fn settings_page(ui: &mut Ui, sh: &mut Sh) {
    let t = sh.theme.clone();
    let page_id = Id::unique("strata-settings-page");
    let mut page: usize = ui.ctx().data(|d| d.get_temp(page_id)).unwrap_or(0).min(SETTING_PAGES.len() - 1);
    ui.label(egui::RichText::new(tr("Settings")).size(20.0));
    ui.add_space(4.0);
    // (the same height on every page: the window doesn't jump as pages change)
    let tall = (ui.ctx().content_rect().height() * 0.72).clamp(320.0, 640.0);
    ui.horizontal_top(|ui| {
        // ── the pages ──
        ui.vertical(|ui| {
            ui.set_width(168.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, name) in SETTING_PAGES.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(168.0, 34.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, i == page, tr(name)));
                if resp.clicked() {
                    page = i;
                }
                let k = ease(ui.ctx().ease_bool(resp.id.with("on"), i == page, 0.15));
                let over = fade(ui, resp.id.with("hover"), resp.hovered());
                if k > 0.0 {
                    ui.painter().rect_filled(r, round(&t, 34.0), alpha(t.accent, (if t.dark { 0.30 } else { 0.20 }) * k));
                } else if over > 0.0 {
                    ui.painter().rect_filled(r, round(&t, 34.0), alpha(t.text, 0.06 * over));
                }
                line(ui, pos2(r.left() + 14.0, r.center().y), tr(name), 13.5, mix(t.dim, t.text, k.max(over * 0.6)), r.width() - 24.0, Align2::LEFT_CENTER);
            }
        });
        ui.add_space(10.0);
        let (line, _) = ui.allocate_exact_size(vec2(1.0, tall), Sense::hover());
        ui.painter().rect_filled(line, 0.0, alpha(t.text, 0.08));
        ui.add_space(10.0);
        // ── the page picked ──
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().id_salt(("settings-page", page)).max_height(tall).min_scrolled_height(tall).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                settings_body(ui, sh, &t, page);
            });
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(page_id, page));
}

/// one page of Settings
fn settings_body(ui: &mut Ui, sh: &mut Sh, t: &Theme, page: usize) {
    let t = t.clone();
    let s = &mut sh.settings;
    let mut acts: Vec<Action> = Vec::new();
    match SETTING_PAGES[page] {
        "Look" => {
            section(ui, &t, tr("Colours"), |ui| {
                labelled(ui, tr("Colours"), |ui| {
                    egui::ComboBox::from_id_salt("colours").selected_text(s.colours.name()).show_ui(ui, |ui| {
                        for c in Colours::ALL {
                            if ui.selectable_label(s.colours == c, c.name()).clicked() {
                                acts.push(Action::Colours(c));
                            }
                        }
                    });
                });
                ui.label(egui::RichText::new(trf("Now: {}", &[&t.from])).size(12.0).color(t.dim));
            });
            section(ui, &t, tr("Corners"), |ui| {
                titled(ui, &t, tr("Roundness"), tr("How round rows, buttons, cards, menus and windows like this one are"));
                if let Some(shell) = &t.shell {
                    if let Some(i) = segments(ui, &t, Id::unique("set-round"), &[tr("Follow Monolith"), tr("Strata's own")], if s.round_follow { 0 } else { 1 }) {
                        // (its own starts at the roundness it has now: nothing jumps, then it is yours to change)
                        acts.push(Action::Corners(i == 0, if i == 1 { t.radius.min(crate::theme::ROUND_MAX).round() } else { s.roundness }));
                    }
                    if s.round_follow {
                        let now = if shell.radius < 0.5 { trf("Now: square, as Monolith's {} style", &[&shell.style]) } else { trf("Now: Monolith's Roundness {} in its {} style", &[&shell.setting, &shell.style]) };
                        ui.label(egui::RichText::new(now).size(12.0).color(t.dim));
                    }
                }
                if t.shell.is_none() || !s.round_follow {
                    let mut v = s.roundness;
                    let said = if v < 0.5 { tr("Square").to_string() } else if v > crate::theme::ROUND_MAX - 0.5 { tr("Fully round").to_string() } else { format!("{v:.0}") };
                    if slide(ui, &t, Id::unique("set-round-own"), tr("Roundness"), &mut v, crate::theme::ROUND_MAX, &said) {
                        acts.push(Action::Corners(s.round_follow, v));
                    }
                }
            });
            section(ui, &t, tr("Folders"), |ui| {
                titled(ui, &t, tr("Show folders as"), tr("How the files in a folder are laid out"));
                let now = match s.view { View::Icons => 0, View::List => 1, View::Compact => 2 };
                if let Some(i) = segments(ui, &t, Id::unique("set-view"), &[tr("Icons"), tr("A list"), tr("Compact")], now) {
                    s.view = [View::Icons, View::List, View::Compact][i];
                    acts.push(Action::Save);
                }
                ui.add_space(2.0);
                if switch(ui, &t, &mut s.per_folder, tr("Each folder remembers its own view"), tr("Icons or a list, the size and the order, as last shown in it (the one above is for the rest)"), true)
                    | switch(ui, &t, &mut s.previews, tr("Previews"), if sh.presenting { tr("Pictures and videos show what is in them (never in this window: it is for presenting)") } else { tr("Pictures and videos show what is in them") }, true)
                {
                    acts.push(Action::Save);
                }
                if ui.button(tr("Open a window for presenting")).on_hover_text(tr("For when others see your screen: starts in your home folder, not your last tabs, and shows no previews. This window and your settings stay as they are")).clicked() {
                    acts.push(Action::Present);
                }
            });
            section(ui, &t, tr("Dates"), |ui| {
                titled(ui, &t, tr("How dates are written"), tr("In the list, the details panel and the status bar"));
                let now = crate::util::now();
                let shown: Vec<String> = (0..4u8).map(|k| {
                    let was = crate::util::DATE_STYLE.swap(k, Ordering::Relaxed);
                    let x = util::time_text(now - 3 * 86400);
                    crate::util::DATE_STYLE.store(was, Ordering::Relaxed);
                    x
                }).collect();
                for (k, kind) in [tr("Short"), "ISO", tr("Long"), tr("Your language's")].iter().enumerate() {
                    if ui.radio(s.date_style.min(3) as usize == k, format!("{kind}:  {}", shown[k])).clicked() {
                        s.date_style = k as u8;
                        acts.push(Action::Save);
                    }
                }
            });
        }
        "Icons" => {
            section(ui, &t, tr("Theme colour"), |ui| {
                let mut on = s.icon_tint > 0;
                if switch(ui, &t, &mut on, tr("Icons in the theme's colour"), tr("Folder and file icons take the theme's accent colour, their shading kept. Off: your icon set's own colours"), true) {
                    s.icon_tint = if on { 2 } else { 0 };
                    acts.push(Action::Save);
                }
                if on {
                    titled(ui, &t, tr("Which icons"), tr("Only folders, or every folder and file"));
                    if let Some(i) = segments(ui, &t, Id::unique("set-tint"), &[tr("Folders"), tr("Folders and files")], (s.icon_tint.clamp(1, 2) - 1) as usize) {
                        s.icon_tint = i as u8 + 1;
                        acts.push(Action::Save);
                    }
                }
                ui.add_space(2.0);
                ui.label(egui::RichText::new(tr("A colour you give a file (right-click → Highlight) is used for it either way.")).size(12.0).color(t.dim));
            });
            section(ui, &t, tr("Side bar icons"), |ui| {
                titled(ui, &t, tr("Style"), tr("Original: your icon set's own pictures. Lines: simple drawings in the colour of the text"));
                if let Some(st) = style_cards(ui, &t, &mut sh.icons, s.side_icons) {
                    s.side_icons = st;
                    acts.push(Action::Save);
                }
            });
            section(ui, &t, tr("Icon set"), |ui| {
                labelled(ui, tr("Icons from"), |ui| {
                    ui.label(egui::RichText::new(&sh.icons.theme).color(t.dim));
                });
                ui.label(egui::RichText::new(tr("The icon set your desktop is set to use.")).size(12.0).color(t.dim));
            });
        }
        "Panels" => {
            section(ui, &t, tr("Around the files"), |ui| {
                if switch(ui, &t, &mut s.sidebar_shown, &trf("Side bar{}", &[&(paren(&crate::keys::hint(&s.keys, "sidebar")))]), tr("Places, bookmarks and drives"), true)
                    | switch(ui, &t, &mut s.side_tree, tr("Folder tree in the side bar"), tr("A Folders part under the places: every folder, opened one inside another"), true)
                    | switch(ui, &t, &mut s.info, &trf("Details panel{}", &[&(paren(&crate::keys::hint(&s.keys, "details")))]), tr("What is selected, at the right"), true)
                {
                    acts.push(Action::Save);
                }
            });
            section(ui, &t, tr("Starting"), |ui| {
                if switch(ui, &t, &mut s.restore_tabs, tr("Open the tabs from last time"), tr("Starting Strata on its own opens the folders that were open when it closed"), true) {
                    acts.push(Action::Save);
                }
            });
        }
        "Files" => {
            section(ui, &t, tr("Other apps"), |ui| {
                let id = Id::unique("set-chooser");
                // (on or off, what to say, and whether some of it isn't there)
                let (mut on, mut said, mut part): (bool, String, bool) = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_else(|| {
                    let m = crate::chosen::missing();
                    (crate::chosen::is_on(), m.clone().unwrap_or_default(), m.is_some())
                });
                let mut set = switch(ui, &t, &mut on, tr("Apps open and save files in Strata"), tr("The window a browser asks in where to save a download, or which file to send, is Strata. If it can't open, the usual one does. Sets Firefox and its family to use it too"), true);
                if !said.is_empty() {
                    ui.label(egui::RichText::new(&said).size(12.0).color(if part { t.error } else { t.accent }));
                }
                // (set up in part only: not shown as just on (#821))
                set |= part && on && ui.button(tr("Set up the rest")).clicked();
                if set {
                    let r = crate::chosen::set(on);
                    part = r.is_err();
                    said = match r {
                        Ok(more) if more.is_empty() => tr("From your next login (a browser: once it's started again)").into(),
                        Ok(more) => trf("From your next login (a browser: once it's started again). {}", &[&more]),
                        Err(e) => e,
                    };
                    on = crate::chosen::is_on();
                    ui.ctx().request_repaint();
                }
                ui.ctx().data_mut(|d| d.insert_temp(id, (on, said, part)));
            });
            section(ui, &t, tr("Order"), |ui| {
                labelled(ui, tr("Sort by"), |ui| {
                    egui::ComboBox::from_id_salt("sort").selected_text(s.sort.name()).show_ui(ui, |ui| {
                        for by in SortBy::ALL {
                            if ui.selectable_label(s.sort == by, by.name()).clicked() {
                                s.sort = by;
                                acts.push(Action::Resort);
                            }
                        }
                    });
                });
                if switch(ui, &t, &mut s.descending, tr("Backwards"), tr("Z to A, biggest or newest first"), true)
                    | switch(ui, &t, &mut s.folders_first, tr("Folders first"), tr("Folders before files, whatever the order"), true)
                    | switch(ui, &t, &mut s.hidden, tr("Show hidden files"), tr("The ones whose names start with a dot (Ctrl+H)"), true)
                {
                    acts.push(Action::Resort);
                }
            });
            section(ui, &t, tr("Opening and finding"), |ui| {
                if switch(ui, &t, &mut s.single_click, tr("One click opens"), tr("Instead of two"), true)
                    | switch(ui, &t, &mut s.deep_search, tr("Search the folders inside too"), tr("Ctrl+F finds what is in the folders below as well, not only in the one open"), true)
                    | switch(ui, &t, &mut s.folder_sizes, tr("Folder sizes in the list"), tr("How much each folder holds, all the way down (added up in the background)"), true)
                    | switch(ui, &t, &mut s.archives_as_folders, tr("Open archives like folders"), tr("A zip, 7z or tar opens inside Strata, to look in and drag files out of. Off: in the app set for it"), true)
                {
                    acts.push(Action::Save);
                }
            });
            section(ui, &t, tr("Quick look (Space)"), |ui| {
                if switch(ui, &t, &mut s.look_checker, tr("Checks behind see-through pictures"), tr("Shows which parts of a PNG or WebP are see-through (B in the quick look)"), true)
                    | switch(ui, &t, &mut s.look_keep_zoom, tr("Keep the zoom from photo to photo"), tr("The arrows show the next one as close up as the last. Off: each one fits in"), true)
                {
                    acts.push(Action::Save);
                }
            });
        }
        "Status bar" => {
            section(ui, &t, tr("Shown at the bottom"), |ui| {
                if switch(ui, &t, &mut s.status_size, tr("Size"), tr("Of what is selected"), true)
                    | switch(ui, &t, &mut s.status_bytes, tr("The size in bytes too"), tr("1.2 MB (1 234 567 bytes)"), s.status_size)
                    | switch(ui, &t, &mut s.status_type, tr("Type"), tr("What kind of file it is"), true)
                    | switch(ui, &t, &mut s.status_date, tr("Date"), tr("When it was changed"), true)
                    | switch(ui, &t, &mut s.status_folder, tr("The open folder's size"), tr("Everything in it, all the way down. A big folder takes a moment to add up"), s.status_size)
                {
                    acts.push(Action::Save);
                }
            });
        }
        "Toolbar" => {
            section(ui, &t, tr("Window"), |ui| {
                if switch(ui, &t, &mut s.close_button, tr("Close button"), tr("An X at the far right of the toolbar that closes the window"), true) {
                    acts.push(Action::Save);
                }
            });
            section(ui, &t, tr("Buttons"), |ui| {
                ui.label(egui::RichText::new(tr("The buttons beside the path (going places at the left, the rest at the right). The arrows change their order.")).size(12.0).color(t.dim));
                let mut order: Vec<&str> = s.tools.iter().filter_map(|x| crate::settings::TOOLS.iter().find(|(k, _)| k == x).map(|(k, _)| *k)).collect();
                for (k, _) in crate::settings::TOOLS {
                    if !order.contains(&k) {
                        order.push(k);
                    }
                }
                let mut changed: Option<Vec<String>> = None;
                for key in order.iter() {
                    let label = crate::settings::TOOLS.iter().find(|(k, _)| k == key).map(|(_, l)| tr(l)).unwrap_or(key);
                    let mut on = s.tools.iter().any(|x| x == key);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut on, label).changed() {
                            let mut v = s.tools.clone();
                            if on { v.push(key.to_string()) } else { v.retain(|x| x != key) }
                            changed = Some(v);
                        }
                        if on {
                            let at = s.tools.iter().position(|x| x == key).unwrap_or(0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(at + 1 < s.tools.len(), egui::Button::new("↓").small()).clicked() {
                                    let mut v = s.tools.clone();
                                    v.swap(at, at + 1);
                                    changed = Some(v);
                                }
                                if ui.add_enabled(at > 0, egui::Button::new("↑").small()).clicked() {
                                    let mut v = s.tools.clone();
                                    v.swap(at, at - 1);
                                    changed = Some(v);
                                }
                            });
                        }
                    });
                }
                if let Some(v) = changed {
                    s.tools = v;
                    acts.push(Action::Save);
                }
                if ui.button(tr("As they were")).clicked() {
                    s.tools = crate::settings::TOOLS_SHOWN.iter().map(|x| x.to_string()).collect();
                    acts.push(Action::Save);
                }
            });
        }
        "Conversion" => {
            section(ui, &t, tr("Converting files"), |ui| {
                titled(ui, &t, tr("Quality"), tr("Pictures, sound and videos converted from the right-click menu"));
                if let Some(q) = segments(ui, &t, Id::unique("set-quality"), &[tr("Smaller files"), tr("Balanced"), tr("Best")], s.quality as usize) {
                    s.quality = q as u8;
                    acts.push(Action::Save);
                }
                ui.add_space(2.0);
                if switch(ui, &t, &mut s.rest, tr("Bring the other files along"), tr("Converting what is inside a folder: the files that aren't converted are copied too"), true) {
                    acts.push(Action::Save);
                }
            });
        }
        "Drives" => {
            let ok = sh.udisks.unwrap_or(false);
            section(ui, &t, tr("Mounting"), |ui| {
                if !ok {
                    ui.label(egui::RichText::new(tr("Mounting needs udisks (udisks2), which isn't here.")).color(t.error).size(12.5));
                }
                if switch(ui, &t, &mut s.automount, tr("Mount drives when they're plugged in"), tr("USB sticks, memory cards and other drives, as they come, and the ones in already when you log in"), ok)
                    | switch(ui, &t, &mut s.automount_internal, tr("Mount the computer's other drives at login"), tr("The drives inside it that aren't mounted yet. Asks for your password"), ok)
                {
                    acts.push(Action::Automount);
                }
                if switch(ui, &t, &mut s.automount_pick, tr("Only the drives I pick"), tr("The others are left for you to mount"), ok && (s.automount || s.automount_internal)) {
                    acts.push(Action::Save);
                }
                if ok && s.automount_pick && (s.automount || s.automount_internal) {
                    pick_drives(ui, &t, s, &sh.pickable, &mut acts);
                }
            });
            section(ui, &t, tr("When one is plugged in"), |ui| {
                if switch(ui, &t, &mut s.automount_open, tr("Open a window for each drive plugged in"), tr("Shows what is on it"), ok && s.automount)
                    | switch(ui, &t, &mut s.autorun_photos, tr("Offer to copy a camera's photos"), tr("A camera, a phone or its memory card: copied into Pictures when you say so"), ok && s.automount)
                    | switch(ui, &t, &mut s.autorun_video, tr("Play video discs"), tr("A DVD or Blu-ray put in plays in mpv or VLC"), ok && s.automount)
                    | switch(ui, &t, &mut s.autorun_program, tr("Ask about a drive's own program"), tr("A drive with an autorun program: you are asked before it runs (it never runs on its own)"), ok && s.automount)
                {
                    acts.push(Action::Save);
                }
                ui.label(egui::RichText::new(tr("This goes on while you're logged in, with Strata closed too.")).size(12.0).color(t.dim));
            });
        }
        "Menu items" => {
            section(ui, &t, tr("The right-click menu"), |ui| {
                if switch(ui, &t, &mut s.pack_colour, tr("Compress and extract in their own colour"), &trf("“{}” and “{}” in a colour that stands out, easier to spot", &[&tr("Compress to"), &tr("Extract here")]), true) {
                    acts.push(Action::Save);
                }
            });
            section(ui, &t, tr("Your own menu items"), |ui| {
                customs_editor(ui, &t, &mut sh.customs, &mut sh.editing, &mut acts);
            });
        }
        _ => {
            section(ui, &t, tr("Keys"), |ui| {
                keys_editor(ui, &t, &mut sh.settings, &mut sh.recording, &mut acts);
            });
        }
    }
    for a in acts {
        sh.act(a);
    }
}

/// " (keys)" after a name, when there are some
fn paren(k: &str) -> String {
    if k.is_empty() { String::new() } else { format!(" ({k})") }
}

/// Settings → Your own menu items: a name, a command, and what it is for
fn customs_editor(ui: &mut Ui, t: &Theme, all: &mut Vec<crate::actions::Custom>, editing: &mut Option<usize>, acts: &mut Vec<Action>) {
    ui.label(egui::RichText::new(tr("They show in the right-click menu of the things they are for. In the command, %f is the file (%F all of them), %d its folder, %n its name (%N all the names).")).size(12.0).color(t.dim));
    let mut changed = false;
    let mut remove = None;
    for (i, c) in all.iter_mut().enumerate() {
        if *editing == Some(i) {
            egui::Frame::new().fill(t.bg).corner_radius(round(t, 40.0)).inner_margin(10).show(ui, |ui| {
                egui::Grid::new(("custom", i)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new(tr("Name")).color(t.dim));
                    ui.add(egui::TextEdit::singleline(&mut c.name).hint_text(tr("Make a GIF")).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label(egui::RichText::new(tr("Command")).color(t.dim));
                    ui.add(egui::TextEdit::singleline(&mut c.command).hint_text("ffmpeg -i %f %n.gif").desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    ui.end_row();
                    ui.label(egui::RichText::new(tr("Names")).color(t.dim));
                    ui.add(egui::TextEdit::singleline(&mut c.patterns).hint_text(tr("*.mp4; *.mkv   (* is any)")).desired_width(f32::INFINITY));
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(tr("For")).color(t.dim));
                    // ("Text" takes documents and PDFs too: said (#447))
                    for (on, w) in [(&mut c.folders, tr("Folders")), (&mut c.text, tr("Text and documents")), (&mut c.images, tr("Pictures")), (&mut c.audio, tr("Sound")), (&mut c.video, tr("Videos")), (&mut c.other, tr("Other files"))] {
                        ui.checkbox(on, w);
                    }
                });
                // (kept only when Done is clicked, and only whole: the one kept stays as it was while
                // a field is emptied to be typed again (#444); an empty new one is let go (#445))
                let whole = !c.name.trim().is_empty() && !c.command.trim().is_empty();
                let blank = c.name.trim().is_empty() && c.command.trim().is_empty();
                ui.horizontal(|ui| {
                    if ui.add_enabled(whole || blank, egui::Button::new(tr("Done"))).on_disabled_hover_text(tr("It needs a name and a command")).clicked() {
                        *editing = None;
                        if blank {
                            remove = Some(i);
                        } else {
                            changed = true;
                        }
                    }
                    if ui.add(egui::Button::new(egui::RichText::new(tr("Remove")).color(t.error))).clicked() {
                        remove = Some(i);
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(if c.name.is_empty() { tr("(no name)") } else { c.name.as_str() });
                ui.label(egui::RichText::new(&c.command).size(11.5).color(t.dim).monospace());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button(tr("Change")).clicked() {
                        *editing = Some(i);
                    }
                });
            });
        }
    }
    if let Some(i) = remove {
        all.remove(i);
        *editing = None;
        changed = true;
    }
    if ui.button(tr("Add one")).clicked() {
        all.push(crate::actions::Custom { name: String::new(), command: String::new(), ..Default::default() });
        *editing = Some(all.len() - 1);
    }
    if changed {
        let keep: Vec<crate::actions::Custom> = all.iter().filter(|c| !c.name.trim().is_empty() && !c.command.trim().is_empty()).cloned().collect();
        if let Err(e) = crate::actions::save(&keep) {
            acts.push(Action::Toast(e));
        }
    }
}

/// Settings → Keys: each command's keys; click one, then press the new keys
fn keys_editor(ui: &mut Ui, t: &Theme, s: &mut crate::settings::Settings, recording: &mut Option<&'static str>, acts: &mut Vec<Action>) {
    ui.label(egui::RichText::new(tr("Click a command's keys, then press the new ones (Escape: leave them, Backspace: none).")).size(12.0).color(t.dim));
    // (the keys pressed while one is being set)
    if let Some(name) = *recording {
        let got = ui.input_mut(|i| {
            let mut got = None;
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } if got.is_none() => {
                    got = Some((*modifiers, *key));
                    false
                }
                egui::Event::Key { .. } | egui::Event::Text(_) => false,
                _ => true,
            });
            got
        });
        if let Some((m, k)) = got {
            if k == Key::Escape && m.is_none() {
                *recording = None;
            } else if k == Key::Backspace && m.is_none() {
                s.keys.insert(name.to_string(), String::new());
                *recording = None;
                acts.push(Action::Save);
            } else {
                let combo = (egui::Modifiers { command: m.command || m.ctrl, ctrl: false, mac_cmd: false, ..m }, k);
                s.keys.insert(name.to_string(), crate::keys::text_of(&combo));
                *recording = None;
                acts.push(Action::Save);
            }
        }
        ui.ctx().request_repaint();
    }
    let clashes = crate::keys::clashes(&s.keys);
    for (keys, a, b) in &clashes {
        let says = |n: &'static str| -> &'static str { crate::keys::COMMANDS.iter().find(|c| c.0 == n).map(|c| tr(c.1)).unwrap_or(n) };
        ui.label(egui::RichText::new(trf("{} is for both “{}” and “{}”: the first one gets it", &[&(crate::keys::said(keys)), &(says(a)), &(says(b))])).size(12.0).color(t.error));
    }
    egui::Grid::new("keys").num_columns(2).spacing([14.0, 3.0]).striped(true).show(ui, |ui| {
        for (name, says, _) in crate::keys::COMMANDS {
            ui.label(tr(says));
            let now = crate::keys::keys_text(&s.keys, name);
            let on = *recording == Some(*name);
            ui.horizontal(|ui| {
                let label = if on { tr("Press the keys…").to_string() } else if now.is_empty() { tr("(none)").to_string() } else { crate::keys::said(&now) };
                if ui.add(egui::Button::new(egui::RichText::new(label).monospace().size(12.0)).selected(on).min_size(vec2(170.0, 0.0))).clicked() {
                    *recording = if on { None } else { Some(*name) };
                }
                if s.keys.contains_key(*name) && ui.small_button("↺").on_hover_text(tr("As it was")).clicked() {
                    s.keys.remove(*name);
                    acts.push(Action::Save);
                }
                // (keys that can't be read: they do nothing, and it says so (#310))
                let bad = crate::keys::unreadable(&s.keys, name);
                if !bad.is_empty() {
                    ui.label(egui::RichText::new(trf("“{}” isn't a key Strata knows", &[&(bad.join(", "))])).size(12.0).color(t.error));
                }
            });
            ui.end_row();
        }
    });
    if !s.keys.is_empty() && ui.button(tr("All as they were")).clicked() {
        s.keys.clear();
        acts.push(Action::Save);
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

impl App {
    /// a whole frame of the window
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.housekeeping(&ctx);
        self.look_in();
        self.keys(&ctx);
        let mut full = ui.max_rect();
        // (running as root: said all along the top, in the error colour)
        if self.sh.admin {
            let band = Rect::from_min_size(full.min, vec2(full.width(), 24.0));
            full.min.y += 24.0;
            ui.painter().rect_filled(band, 0.0, self.sh.theme.error);
            ui.painter().text(band.center(), Align2::CENTER_CENTER, tr("Administrator: whatever is changed here is changed for everyone"), FontId::proportional(12.5), Color32::WHITE);
        }
        let t = self.sh.theme.clone();
        // (the window is the side bar's and the bars' colour; the folders and the details are
        // rounded cards on it)
        // (in the shell's style: its menus' background, material, effects and all (skin.rs))
        crate::glass::show(t.glass);
        let ppp = ui.ctx().pixels_per_point();
        match t.skin.as_ref().and_then(|src| self.skin.background(ui.ctx(), src, full.width(), full.height(), ppp)) {
            Some(tex) => { ui.painter().image(tex.id(), full, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE); }
            None => { ui.painter().rect_filled(full, 0.0, t.skin.as_ref().map_or(t.panel, |s| s.fill)); }
        }
        let mut rest = full;
        if self.sh.settings.sidebar_shown {
            let w = self.sh.settings.sidebar.min(full.width() * 0.5);
            let side = Rect::from_min_size(rest.min, vec2(w, rest.height()));
            rest.min.x += w;
            self.sidebar(ui, side);
        }
        let bar = Rect::from_min_size(rest.min, vec2(rest.width(), BAR));
        rest.min.y += BAR;
        self.top_bar(ui, bar);
        if self.tabs.len() > 1 {
            let tb = Rect::from_min_size(rest.min, vec2(rest.width(), TABS));
            rest.min.y += TABS;
            self.tab_bar(ui, tb);
        }
        // (picking for another app: its filter, the name to save under, its button (#116))
        if self.pick.is_some() {
            let high = self.pick_high(rest.width());
            let pb = Rect::from_min_max(pos2(rest.left(), rest.bottom() - high), rest.max);
            rest.max.y -= high;
            self.pick_bar(ui, pb);
        }
        let status = Rect::from_min_max(pos2(rest.left(), rest.bottom() - STATUS), rest.max);
        rest.max.y -= STATUS;
        rest.min.x += if self.sh.settings.sidebar_shown { 0.0 } else { 8.0 };
        rest.max.x -= 8.0;
        if self.sh.settings.info && rest.width() > 520.0 {
            let info = Rect::from_min_max(pos2(rest.right() - 230.0, rest.top()), rest.max);
            rest.max.x -= 230.0 + 8.0;
            self.info_panel(ui, info);
        }
        self.panes(ui, rest);
        self.status_bar(ui, status);
        self.jobs_ui(&ctx);
        self.preview_ui(&ctx);
        self.dialogs(&ctx);
        self.toast_ui(&ctx);
        self.drag_badge(&ctx);
        self.drop_ask_ui(&ctx);
        self.pops.frame(&ctx, pace(&ctx));
        for a in std::mem::take(&mut self.sh.actions) {
            self.perform(a, &ctx);
        }
        self.look_out();
        if !ctx.input(|i| i.pointer.any_down()) && egui::DragAndDrop::payload::<DragFiles>(&ctx).is_none() {
            self.sh.drag_secondary = false;
        }
    }

    /// things dropped with the right button: what to do with them
    fn drop_ask_ui(&mut self, ctx: &egui::Context) {
        let Some((sources, dest, at)) = self.sh.drop_ask.clone() else { return };
        let t = self.sh.theme.clone();
        let mut close = false;
        let r = egui::Area::new(Id::unique("drop-ask")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            // (a menu as the others: their shape, their rows)
            menu::look(&t)(ui.style_mut());
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(190.0);
                ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                    let sh = &mut self.sh;
                    let n = sources.len();
                    menu::title(ui, sh, &if n == 1 { tr("1 thing dropped").to_string() } else { trf("{} things dropped", &[&n]) });
                    if menu::item(ui, sh, ic::MOVE, tr("Move here")).clicked() {
                        sh.act(Action::Transfer { sources: sources.clone(), dest: dest.clone(), moving: true });
                        close = true;
                    }
                    if menu::item(ui, sh, ic::COPY, tr("Copy here")).clicked() {
                        sh.act(Action::Transfer { sources: sources.clone(), dest: dest.clone(), moving: false });
                        close = true;
                    }
                    if menu::item(ui, sh, ic::LINK, tr("Link here")).clicked() {
                        sh.act(Action::MakeLinks(sources.clone(), dest.clone()));
                        close = true;
                    }
                    menu::sep(ui);
                    if menu::item(ui, sh, ic::CLOSE, tr("Cancel")).clicked() {
                        close = true;
                    }
                });
            });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p)));
        if close || outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.sh.drop_ask = None;
            self.sh.drag_secondary = false;
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, rect: Rect) {
        // the edge: drag it to make the side bar wider or narrower
        let edge = Rect::from_min_max(pos2(rect.right() - 3.0, rect.top()), pos2(rect.right() + 3.0, rect.bottom()));
        let grip = ui.interact(edge, Id::unique("side-edge"), Sense::drag());
        if grip.dragged() {
            self.sh.settings.sidebar = (self.sh.settings.sidebar + grip.drag_delta().x).clamp(120.0, 420.0);
        }
        if grip.drag_stopped() {
            self.sh.settings.save();
        }
        if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let id = self.active();
        let here = self.pane(id).map(|p| p.place.clone());
        let sh = &mut self.sh;
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 8.0))).layout(Layout::top_down(Align::Min)));
        child.set_clip_rect(rect);
        egui::ScrollArea::vertical().id_salt("side").auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let slot = ui.painter().add(egui::Shape::Noop);
            let origin = ui.min_rect().min;
            let mut here_row: Option<Rect> = None;
            let spots: Vec<places::Spot> = sh.spots.iter().chain(sh.bookmarks.iter()).cloned().collect();
            let fixed = sh.spots.len();
            let marked = here.as_ref().and_then(|h| places::row_of(h, spots.iter(), &sh.drives, &sh.servers));
            for (i, s) in spots.iter().enumerate() {
                if i == fixed {
                    ui.add_space(8.0);
                }
                let on = marked == Some(places::Row::Spot(i));
                let resp = side_row(ui, sh, side_icons::of_place(&s.place), &s.icons, &s.name, on, false);
                if on {
                    here_row = Some(resp.rect);
                }
                if resp.clicked() {
                    sh.act(Action::Go(id, s.place.clone()));
                }
                if resp.middle_clicked() {
                    sh.act(Action::NewTab(s.place.clone()));
                }
                if let Some(d) = resp.dnd_release_payload::<DragFiles>() {
                    match &s.place {
                        // (from an app that lets them only be copied: not taken from it into the
                        // trash (#686))
                        Place::Trash if sh.drop_moving.take() == Some(false) => sh.act(Action::Toast(tr("That app lets them only be copied: they weren't put in the trash").into())),
                        Place::Trash => {
                            sh.drop_taken = true;
                            sh.act(Action::Trash(d.0.clone()));
                        }
                        Place::Dir(p) => drop_files(ui, sh, d.0.clone(), p.clone()),
                        Place::Starred => {
                            sh.drop_taken = true;
                            sh.act(Action::Star(d.0.clone(), true));
                        }
                        Place::Collection => {
                            sh.drop_taken = true;
                            sh.act(Action::Collect(d.0.clone(), true));
                        }
                        Place::Recent => {}
                    }
                }
                menu::on(&resp, sh, |ui, sh| {
                    ui.set_min_width(200.0);
                    if menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
                        sh.act(Action::NewTab(s.place.clone()));
                        ui.close();
                    }
                    menu::sep(ui);
                    if s.place == Place::Trash && menu::Item::new(ic::EMPTY, tr("Empty the trash…")).danger().show(ui, sh).clicked() {
                        sh.act(Action::EmptyTrashAsk);
                        ui.close();
                    }
                    if let (true, Place::Dir(p)) = (s.bookmark, &s.place) {
                        if menu::item(ui, sh, ic::UNBOOKMARK, tr("Take out of the side bar")).clicked() {
                            sh.act(Action::Bookmark(p.clone(), false));
                            ui.close();
                        }
                    }
                });
            }
            // (starred things, once there are any)
            if !sh.stars.is_empty() {
                let on = here == Some(Place::Starred);
                let resp = side_row(ui, sh, What::Starred, &[], tr("Starred"), on, false);
                // (a star drawn: icon sets seldom have one)
                if sh.settings.side_icons == side_icons::Style::Set {
                    let lean = tween(ui.ctx(), resp.id.with("hover"), (resp.hovered() && !on) as u8 as f32, 0.16, OUT_CUBIC);
                    star_shape(ui.painter(), pos2(resp.rect.left() + 20.0 + 3.0 * lean, resp.rect.center().y), 8.0, sh.theme.text, Color32::TRANSPARENT);
                }
                if on {
                    here_row = Some(resp.rect);
                }
                if resp.clicked() {
                    sh.act(Action::Go(id, Place::Starred));
                }
                if resp.middle_clicked() {
                    sh.act(Action::NewTab(Place::Starred));
                }
                if let Some(d) = resp.dnd_release_payload::<DragFiles>() {
                    sh.drop_taken = true;
                    sh.act(Action::Star(d.0.clone(), true));
                }
            }
            // (the collection, once there is something in it)
            if !sh.collected.is_empty() {
                let on = here == Some(Place::Collection);
                let resp = side_row(ui, sh, What::Collection, &names(&["folder-documents", "folder-open", "folder"]), &trf("Collection ({})", &[&(sh.collected.len())]), on, false);
                if on {
                    here_row = Some(resp.rect);
                }
                if resp.clicked() {
                    sh.act(Action::Go(id, Place::Collection));
                }
                if resp.middle_clicked() {
                    sh.act(Action::NewTab(Place::Collection));
                }
                if let Some(d) = resp.dnd_release_payload::<DragFiles>() {
                    sh.drop_taken = true;
                    sh.act(Action::Collect(d.0.clone(), true));
                }
                menu::on(&resp, sh, |ui, sh| {
                    ui.set_min_width(200.0);
                    if menu::item(ui, sh, ic::TAB, tr("Open in a new tab")).clicked() {
                        sh.act(Action::NewTab(Place::Collection));
                        ui.close();
                    }
                    menu::sep(ui);
                    collection_menu(ui, sh);
                });
            }
            // (the searches kept: a click runs one again where it was made)
            if !sh.searches.is_empty() || sh.searches_bad.is_some() {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(tr("Searches")).size(11.5).color(sh.theme.dim));
                });
                // (the file can't be read: said here, not shown as having none (#883))
                if let Some(why) = sh.searches_bad.clone() {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.add(egui::Label::new(egui::RichText::new(tr("They can't be read")).size(12.0).color(sh.theme.error)).truncate()).on_hover_text(why);
                    });
                }
                for (i, x) in sh.searches.clone().iter().enumerate() {
                    let resp = side_row(ui, sh, What::Search, &names(&["edit-find", "system-search", "folder-saved-search"]), &x.name, false, !places::there_soon(&x.dir, ui.ctx()));
                    let resp = resp.on_hover_text(trf(if x.below { "{} in {} and the folders inside" } else { "{} in {}" }, &[&(crate::search::describe(&x.text, &x.filters)), &(util::tilde(&x.dir))]));
                    if resp.clicked() {
                        sh.act(Action::RunSearch(id, i));
                    }
                    menu::on(&resp, sh, |ui, sh| {
                        ui.set_min_width(190.0);
                        if menu::item(ui, sh, ic::FIND, tr("Run it")).clicked() {
                            sh.act(Action::RunSearch(id, i));
                            ui.close();
                        }
                        if menu::item(ui, sh, ic::CLEAR, tr("Forget this search")).clicked() {
                            sh.act(Action::ForgetSearch(i));
                            ui.close();
                        }
                    });
                }
            }
            // (the folder tree: home and the whole computer, opened down to where you are)
            if sh.settings.side_tree {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(tr("Folders")).size(11.5).color(sh.theme.dim));
                });
                let home = util::home();
                let here_dir = here.as_ref().and_then(|h| h.dir()).map(Path::to_path_buf);
                if sh.tree.followed != here_dir {
                    if let Some(h) = &here_dir {
                        let root = if h.starts_with(&home) { home.clone() } else { PathBuf::from("/") };
                        sh.tree.open_to(&root, h);
                    }
                    sh.tree.followed = here_dir.clone();
                }
                for (root, name, icons) in [(home.clone(), tr("Home").to_string(), names(&["user-home", "folder-home", "folder"])), (PathBuf::from("/"), tr("Computer").to_string(), names(&["drive-harddisk-system", "computer", "drive-harddisk", "folder"]))] {
                    tree_ui(ui, sh, id, here_dir.as_deref(), &root, &name, &icons, 0, &mut here_row);
                }
            }
            if !sh.drives.is_empty() {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(tr("Drives")).size(11.5).color(sh.theme.dim));
                });
            }
            for (n, d) in sh.drives.clone().into_iter().enumerate() {
                let (what, icons) = if d.device.starts_with("mtp:") {
                    (What::Phone, names(&["phone", "smartphone", "multimedia-player", "drive-removable-media"]))
                } else if d.device.starts_with("ptp:") {
                    (What::Camera, names(&["camera-photo", "camera", "drive-removable-media"]))
                } else if d.removable {
                    (What::Stick, names(&["drive-removable-media", "media-removable", "drive-harddisk"]))
                } else {
                    (What::Drive, names(&["drive-harddisk", "drive-harddisk-system", "folder"]))
                };
                let active = marked == Some(places::Row::Drive(n));
                let resp = side_row(ui, sh, what, &icons, &d.name, active, d.mount.is_none());
                // (the folder tree's row, when it's on, is closer still)
                if active && here_row.is_none() {
                    here_row = Some(resp.rect);
                }
                let can_eject = d.mount.as_ref().is_some_and(|m| m != Path::new("/")) && !d.device.is_empty();
                // (a mounted drive that can be let go has an eject button at its right; one being
                // mounted or let go, a spinner)
                let eject = Rect::from_center_size(pos2(resp.rect.right() - 16.0, resp.rect.center().y), vec2(24.0, 24.0));
                let mut ejected = false;
                let busy = !d.device.is_empty() && sh.drive_busy.as_deref() == Some(d.device.as_str());
                if busy {
                    spinner(ui, 14.0, sh.theme.dim, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)));
                }
                let shown = fade(ui, resp.id.with("eject"), can_eject && resp.hovered() && !busy);
                if shown > 0.0 {
                    let over = resp.hover_pos().is_some_and(|p| eject.contains(p));
                    if over {
                        ui.painter().circle_filled(eject.center(), 12.0, alpha(sh.theme.text, 0.1 * shown));
                    }
                    let px = (14.0 * ui.ctx().pixels_per_point()).round() as u32;
                    if let Some(g) = sh.icons.glyph(ui.ctx(), &["media-eject-symbolic", "media-eject"], px) {
                        ui.painter().image(g, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)), UV, Color32::WHITE.gamma_multiply(shown));
                    }
                    if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| eject.contains(p)) {
                        sh.act(Action::Unmount(d.device.clone()));
                        ejected = true;
                    }
                }
                if resp.clicked() && !ejected {
                    match &d.mount {
                        Some(m) => sh.act(Action::Go(id, Place::Dir(m.clone()))),
                        None => sh.act(Action::Mount(d.device.clone())),
                    }
                }
                if let (Some(m), Some(p)) = (&d.mount, resp.dnd_release_payload::<DragFiles>()) {
                    drop_files(ui, sh, p.0.clone(), m.clone());
                }
                if let (Some(m), true) = (&d.mount, resp.middle_clicked()) {
                    sh.act(Action::NewTab(Place::Dir(m.clone())));
                }
                // (what can be done with a drive; it had no menu at all)
                menu::on(&resp, sh, |ui, sh| drive_menu(ui, sh, id, &d, can_eject, busy));
                if resp.hovered() {
                    let tip = match &d.mount {
                        Some(m) => match places::space_soon(m, ui.ctx()) {
                            Some((free, whole)) => trf("{}\n{} free of {}", &[&(m.display()), &(util::size_text(free)), &(util::size_text(whole))]),
                            None => m.display().to_string(),
                        },
                        None if places::is_phone(&d.device) => tr("Plugged in: a click opens it (unlock a phone and pick “File transfer” on it)").to_string(),
                        None => trf("{} (not mounted: a click mounts it)", &[&d.device]),
                    };
                    resp.on_hover_text(tip);
                }
            }
            // servers: the ones kept and the ones connected, and a way to connect to another
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(tr("Network")).size(11.5).color(sh.theme.dim));
            });
            for (n, sv) in sh.servers.clone().into_iter().enumerate() {
                let active = marked == Some(places::Row::Server(n));
                let resp = side_row(ui, sh, What::Server, &names(&["folder-remote", "network-server", "network-workgroup", "folder"]), &sv.name, active, sv.mount.is_none());
                // (the folder tree's row, when it's on, is closer still)
                if active && here_row.is_none() {
                    here_row = Some(resp.rect);
                }
                let busy = sh.net_busy.as_deref() == Some(sv.url.as_str());
                let eject = Rect::from_center_size(pos2(resp.rect.right() - 16.0, resp.rect.center().y), vec2(24.0, 24.0));
                if busy {
                    spinner(ui, 14.0, sh.theme.dim, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)));
                }
                let mut ejected = false;
                let shown = fade(ui, resp.id.with("eject"), sv.mount.is_some() && resp.hovered() && !busy);
                if shown > 0.0 {
                    if resp.hover_pos().is_some_and(|p| eject.contains(p)) {
                        ui.painter().circle_filled(eject.center(), 12.0, alpha(sh.theme.text, 0.1 * shown));
                    }
                    let px = (14.0 * ui.ctx().pixels_per_point()).round() as u32;
                    if let Some(g) = sh.icons.glyph(ui.ctx(), &["media-eject-symbolic", "media-eject"], px) {
                        ui.painter().image(g, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)), UV, Color32::WHITE.gamma_multiply(shown));
                    }
                    if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| eject.contains(p)) {
                        sh.act(Action::Disconnect(sv.url.clone()));
                        ejected = true;
                    }
                }
                if resp.clicked() && !ejected && !busy {
                    match &sv.mount {
                        Some(m) => sh.act(Action::Go(id, Place::Dir(m.clone()))),
                        None => sh.act(Action::ConnectAsk(sv.url.clone())),
                    }
                }
                if let (Some(m), Some(p)) = (&sv.mount, resp.dnd_release_payload::<DragFiles>()) {
                    drop_files(ui, sh, p.0.clone(), m.clone());
                }
                let url = sv.url.clone();
                let (mounted, kept) = (sv.mount.is_some(), sv.kept);
                let resp = resp.on_hover_text(&url);
                menu::on(&resp, sh, |ui, sh| {
                    ui.set_min_width(200.0);
                    if mounted {
                        if menu::item(ui, sh, ic::EJECT, tr("Disconnect")).clicked() {
                            sh.act(Action::Disconnect(url.clone()));
                            ui.close();
                        }
                    } else if menu::item(ui, sh, ic::CONNECT, tr("Connect…")).clicked() {
                        sh.act(Action::ConnectAsk(url.clone()));
                        ui.close();
                    }
                    if menu::item(ui, sh, if kept { ic::UNBOOKMARK } else { ic::BOOKMARK }, if kept { tr("Take out of the side bar") } else { tr("Keep in the side bar") }).clicked() {
                        sh.act(Action::KeepServer(url.clone(), !kept));
                        ui.close();
                    }
                });
            }
            let add = side_row(ui, sh, What::Connect, &names(&["network-server", "folder-remote", "network-workgroup", "folder"]), tr("Connect…"), false, true);
            if add.clicked() {
                sh.act(Action::ConnectAsk(String::new()));
            }
            add.on_hover_text(tr("Connect to a server: SFTP (SSH), SMB, FTP or WebDAV"));
            let near = side_row(ui, sh, What::Nearby, &names(&["network-workgroup", "network-wired", "network-server", "folder"]), tr("On the network…"), false, true);
            if near.clicked() {
                sh.act(Action::NearbyAsk);
            }
            near.on_hover_text(tr("The computers and drives nearby that share files"));
            // Recent: at the bottom
            ui.add_space(10.0);
            let on = here == Some(Place::Recent);
            let resp = side_row(ui, sh, What::Recent, &names(&["document-open-recent", "folder-recent", "appointment-recent", "folder"]), tr("Recent"), on, false);
            if on {
                here_row = Some(resp.rect);
            }
            if resp.clicked() {
                sh.act(Action::Go(id, Place::Recent));
            }
            if resp.middle_clicked() {
                sh.act(Action::NewTab(Place::Recent));
            }
            menu::on(&resp, sh, |ui, sh| {
                if menu::item(ui, sh, ic::CLEAR, tr("Clear Recent…")).clicked() {
                    sh.act(Action::ClearRecentAsk);
                    ui.close();
                }
            });
            side_marker(ui, Id::unique("side-marker"), slot, origin, here_row, alpha(sh.theme.accent, 0.22), sh.theme.accent, round(&sh.theme, SIDE_ROW));
        });
    }

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let id = self.active();
        let split = self.tabs[self.tab].panes.len() > 1;
        let compare = self.tabs[self.tab].compare.as_ref().map_or((false, false), |c| (true, c.inside));
        let (tabs, sh) = (&mut self.tabs, &mut self.sh);
        let pane = &mut tabs[id.0].panes[id.1];
        let empty = ui.interact(rect, Id::unique(("top-bar", id)), Sense::click_and_drag());
        moves_window(ui, &empty);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 2.0;
        // (the buttons, as Settings → Toolbar has them: going places at the left, the rest at the right)
        let mut tools = sh.settings.tools.clone();
        let nav = |t: &str| matches!(t, "back" | "forward" | "up" | "home" | "reload");
        // (a narrow window: the ones easiest done without step aside, so the menu and the X stay in it)
        let room = ((ui.available_width() - 80.0 - 12.0) / 32.0).floor().max(0.0) as usize;
        for t in ["split", "view", "terminal", "newtab", "newfolder", "home", "reload"] {
            if tools.len() + 1 + sh.settings.close_button as usize > room {
                tools.retain(|x| x != t);
            }
        }
        let tip = |sh: &Sh, words: &str, cmd: &str| {
            let k = hint(sh, cmd);
            if k.is_empty() { words.to_string() } else { format!("{words} ({k})") }
        };
        for tool in tools.iter().filter(|t| nav(t)) {
            match tool.as_str() {
                "back" => {
                    if glyph(ui, sh, &["go-previous-symbolic", "go-previous"], &tip(sh, tr("Back"), "back"), !pane.back.is_empty(), false).clicked() {
                        sh.act(Action::Back(id));
                    }
                }
                "forward" => {
                    if glyph(ui, sh, &["go-next-symbolic", "go-next"], &tip(sh, tr("Forward"), "forward"), !pane.forward.is_empty(), false).clicked() {
                        sh.act(Action::Forward(id));
                    }
                }
                "up" => {
                    if glyph(ui, sh, &["go-up-symbolic", "go-up"], &tip(sh, tr("Up a folder"), "up"), pane.place.dir().is_some_and(|d| d.parent().is_some()) || pane.place.dir().is_none(), false).clicked() {
                        sh.act(Action::Up(id));
                    }
                }
                "home" => {
                    if glyph(ui, sh, &["go-home-symbolic", "user-home-symbolic", "go-home"], &tip(sh, tr("Home"), "home"), true, false).clicked() {
                        sh.act(Action::Go(id, Place::Dir(util::home())));
                    }
                }
                _ => {
                    let again = glyph(ui, sh, &["view-refresh-symbolic", "view-refresh"], &tip(sh, tr("Refresh"), "reload"), true, false);
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(Id::unique("refresh-at"), again.rect));
                    if again.clicked() {
                        sh.act(Action::Reload);
                    }
                }
            }
        }
        ui.add_space(6.0);
        let can_deep = pane.place.dir().is_some();
        let right_n = tools.iter().filter(|t| !nav(t)).count() + 1 + sh.settings.close_button as usize;
        let right_w = right_n as f32 * 32.0 + if pane.filtering { 176.0 + 32.0 + if can_deep { 32.0 } else { 0.0 } } else { 0.0 } + 6.0;
        let path_w = (ui.available_width() - right_w).max(80.0);
        let (pr, _) = ui.allocate_exact_size(vec2(path_w, 30.0), Sense::hover());
        path_bar(ui, pane, sh, id, pr);
        ui.add_space(6.0);
        if pane.filtering {
            let deep = pane.below.unwrap_or(sh.settings.deep_search) && can_deep;
            let resp = ui.add(egui::TextEdit::singleline(&mut pane.filter).id(Id::unique(("filter", id))).desired_width(160.0).hint_text(if deep { tr("Search here and below") } else { tr("Filter") }));
            if std::mem::take(&mut pane.focus_filter) {
                resp.request_focus();
            }
            if resp.changed() {
                let s = sh.settings.clone();
                pane.refilter(&s);
                pane.to_top = true;
                // (each key typed puts the search off again: it starts once the typing pauses,
                // not 0.22 s after the first key (#176))
                if pane.search_due.is_some() {
                    pane.search_due = Some(ui.input(|i| i.time) + 0.22);
                }
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) || (resp.lost_focus() && pane.filter.is_empty() && !pane.filters.any()) {
                pane.filtering = false;
                pane.filter.clear();
                pane.filters = crate::search::Filters::default();
                let s = sh.settings.clone();
                pane.refilter(&s);
            }
            // (Enter: the keys go to what was found, the first one selected)
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if !pane.shown.is_empty() {
                    pane.select_only(0);
                    pane.reveal = Some(0);
                } else if deep {
                    // (nothing yet, the folders inside still being looked in: the first found (#639))
                    pane.pick_first = Some(pane.filter.clone());
                }
            }
            if can_deep && glyph(ui, sh, &["view-list-tree-symbolic", "folder-open-symbolic", "folder-saved-search-symbolic", "folder"], if deep { tr("Looking in the folders inside too (click: only this folder)") } else { tr("Only this folder (click: the folders inside too)") }, true, deep).clicked() {
                sh.settings.deep_search = !deep;
                pane.below = None;
                sh.act(Action::Save);
            }
            // (what kind, how new, how big; and the search kept by name)
            let lit = pane.filters.any();
            let fb = glyph(ui, sh, &["view-filter-symbolic", "filter-symbolic", "preferences-system-search-symbolic", "edit-find-symbolic"], tr("Narrow it: kind, date, size"), true, lit);
            let can_keep = can_deep;
            egui::Popup::menu(&fb).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_min_width(460.0);
                let before = pane.filters;
                ui.columns(3, |c| {
                    c[0].label(egui::RichText::new(tr("Kind")).strong());
                    for (k, n) in crate::search::KINDS.iter().enumerate() {
                        c[0].selectable_value(&mut pane.filters.kind, k as u8, tr(n));
                    }
                    c[1].label(egui::RichText::new(tr("Changed")).strong());
                    for (k, n) in crate::search::WHENS.iter().enumerate() {
                        c[1].selectable_value(&mut pane.filters.when, k as u8, tr(n));
                    }
                    c[2].label(egui::RichText::new(tr("Size")).strong());
                    for (k, n) in crate::search::SIZES.iter().enumerate() {
                        c[2].selectable_value(&mut pane.filters.size, k as u8, tr(n));
                    }
                });
                if pane.filters != before {
                    let s = sh.settings.clone();
                    pane.refilter(&s);
                    pane.to_top = true;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let any = pane.filters.any() || !pane.filter.trim().is_empty();
                    if ui.add_enabled(any && can_keep, egui::Button::new(tr("Keep this search…"))).on_hover_text(tr("In the side bar, to run again")).clicked() {
                        sh.act(Action::SaveSearchAsk(id));
                        ui.close();
                    }
                    if ui.add_enabled(any, egui::Button::new(tr("Clear"))).clicked() {
                        sh.act(Action::ClearSearch(id));
                        ui.close();
                    }
                });
            });
            ui.add_space(4.0);
        }
        for tool in tools.iter().filter(|t| !nav(t)) {
            match tool.as_str() {
                "search" => {
                    if glyph(ui, sh, &["edit-find-symbolic", "system-search-symbolic", "edit-find"], &tip(sh, tr("Filter what is shown"), "find"), true, pane.filtering).clicked() {
                        pane.filtering = !pane.filtering;
                        pane.focus_filter = pane.filtering;
                        if !pane.filtering {
                            pane.filter.clear();
                            pane.filters = crate::search::Filters::default();
                            let s = sh.settings.clone();
                            pane.refilter(&s);
                        }
                    }
                }
                "newfolder" => {
                    if glyph(ui, sh, &["folder-new-symbolic", "folder-new"], &tip(sh, tr("New folder"), "new_folder"), pane.place.dir().is_some(), false).clicked() {
                        sh.act(Action::NewFolder(id));
                    }
                }
                "newtab" => {
                    if glyph(ui, sh, &["tab-new-symbolic", "list-add-symbolic", "tab-new"], &tip(sh, tr("New tab"), "new_tab"), true, false).clicked() {
                        sh.act(Action::NewTab(pane.place.clone()));
                    }
                }
                "terminal" => {
                    if glyph(ui, sh, &["utilities-terminal-symbolic", "terminal-symbolic", "utilities-terminal"], &tip(sh, tr("Open a terminal here"), "terminal"), pane.place.dir().is_some(), false).clicked() {
                        if let Some(d) = pane.place.dir() {
                            sh.act(Action::Terminal(d.to_path_buf()));
                        }
                    }
                }
                "view" => {
                    // (round the three: icons, a list, compact)
                    let (next, names, words): (View, &[&str], &str) = match sh.settings.view {
                        View::Icons => (View::List, &["view-list-symbolic", "view-list-details-symbolic", "view-list"], tr("Show as a list")),
                        View::List => (View::Compact, &["view-list-compact-symbolic", "view-column-symbolic", "view-list-symbolic"], tr("Show compact")),
                        View::Compact => (View::Icons, &["view-grid-symbolic", "view-app-grid-symbolic", "view-list-icons-symbolic", "view-grid"], tr("Show as icons")),
                    };
                    let cmd = match next { View::Icons => "icons", View::List => "list", View::Compact => "compact" };
                    if glyph(ui, sh, names, &tip(sh, words, cmd), true, false).clicked() {
                        sh.settings.view = next;
                        pane.arrived = ui.input(|i| i.time);
                        sh.act(Action::Save);
                    }
                }
                "split" => {
                    if glyph(ui, sh, &["view-dual-symbolic", "view-split-left-right-symbolic", "view-dual"], &tip(sh, tr("Two folders side by side"), "split"), true, split).clicked() {
                        sh.act(Action::Split);
                    }
                }
                _ => {}
            }
        }
        let menu = glyph(ui, sh, &["open-menu-symbolic", "application-menu-symbolic", "open-menu"], tr("Menu"), true, false);
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(Id::unique("menu-at"), menu.rect));
        let place = pane.place.clone();
        menu::under(&menu, sh, |ui, sh| {
            ui.set_min_width(240.0);
            if menu::item_keys(ui, sh, ic::TAB, tr("New tab"), "new_tab").clicked() {
                sh.act(Action::NewTab(place.clone()));
                ui.close();
            }
            if menu::item_keys(ui, sh, ic::WINDOW, tr("New window"), "new_window").clicked() {
                sh.act(Action::NewWindow);
                ui.close();
            }
            let show = menu::item(ui, sh, ic::WINDOW, tr("New window for presenting")).on_hover_text(tr("Starts in your home folder and shows no previews; your tabs and settings stay as they are"));
            if show.clicked() {
                sh.act(Action::Present);
                ui.close();
            }
            closed_tab_items(ui, sh);
            menu::sep(ui);
            let undo = sh.undo.last().map(|u| u.says());
            if menu::Item::new(ic::BACK, &undo.clone().unwrap_or_else(|| tr("Undo").into())).keys(sh, "undo").on(undo.is_some()).show(ui, sh).clicked() {
                sh.act(Action::Undo);
                ui.close();
            }
            let redo = sh.redo.last().map(|u| u.redo_says());
            if menu::Item::new(ic::REDO, &redo.clone().unwrap_or_else(|| tr("Redo").into())).keys(sh, "redo").on(redo.is_some()).show(ui, sh).clicked() {
                sh.act(Action::Redo);
                ui.close();
            }
            menu::sep(ui);
            if menu::item_keys(ui, sh, ic::SELECT, tr("Select by pattern…"), "select_pattern").clicked() {
                sh.act(Action::SelectPatternAsk(id));
                ui.close();
            }
            if menu::item_keys(ui, sh, ic::INVERT, tr("Invert the selection"), "invert").clicked() {
                sh.act(Action::Invert(id));
                ui.close();
            }
            menu::sep(ui);
            menu::sub(ui, sh, ic::SORT, tr("Sort by"), sort_menu);
            if menu::check(ui, sh, sh.settings.hidden, tr("Show hidden files")).clicked() {
                sh.settings.hidden = !sh.settings.hidden;
                sh.act(Action::Resort);
            }
            // (side by side: the two compared; only read, nothing changed)
            if split {
                let (on, inside) = compare;
                if menu::check(ui, sh, on, tr("Compare the two sides")).on_hover_text(tr("Marks what is only on one side, or has another size. Nothing is changed")).clicked() {
                    sh.act(Action::Compare(!on, inside));
                }
                if menu::check_if(ui, sh, on, inside, tr("…and look inside same-size files")).on_hover_text(tr("Reads both to find the ones that differ inside (slower)")).clicked() {
                    sh.act(Action::Compare(on, !inside));
                }
            }
            menu::sep(ui);
            if menu::item(ui, sh, ic::NETWORK, tr("Computers on the network…")).clicked() {
                sh.act(Action::NearbyAsk);
                ui.close();
            }
            if menu::Item::new(ic::EMPTY, tr("Empty the trash…")).danger().show(ui, sh).clicked() {
                sh.act(Action::EmptyTrashAsk);
                ui.close();
            }
            menu::sep(ui);
            if menu::item_keys(ui, sh, ic::SETTINGS, tr("Settings"), "settings").clicked() {
                sh.act(Action::Settings);
                ui.close();
            }
            if menu::item(ui, sh, ic::ABOUT, tr("About Strata")).clicked() {
                sh.act(Action::About);
                ui.close();
            }
        });
        // (the X, for windows without a title bar: only when asked for (#75))
        if sh.settings.close_button && glyph(ui, sh, &["window-close-symbolic", "window-close"], &tip(sh, tr("Close the window"), "quit"), true, false).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn tab_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let n = self.tabs.len();
        // (pinned ones narrower; all of them at least wide enough to read, the row slid along
        // when they don't fit)
        let area = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top()), pos2(rect.right() - 8.0 - 34.0 - 34.0, rect.bottom()));
        let pins = self.tabs.iter().filter(|x| x.pinned).count();
        let w = ((area.width() - pins as f32 * 4.0) / n as f32).clamp(130.0, 220.0);
        let pin_w = w.min(150.0);
        let widths: Vec<f32> = self.tabs.iter().map(|x| if x.pinned { pin_w } else { w }).collect();
        let lefts: Vec<f32> = widths.iter().scan(0.0, |x, w| {
            let at = *x;
            *x += w;
            Some(at)
        }).collect();
        let total: f32 = widths.iter().sum();
        let slide_id = Id::unique("tab-slide");
        let (mut slide, last): (f32, (usize, usize)) = ui.data(|d| d.get_temp(slide_id)).unwrap_or((0.0, (usize::MAX, 0)));
        let room = (total - area.width()).max(0.0);
        if room > 0.0 {
            // (the wheel over the row slides it; a new tab in front is slid into sight)
            if ui.rect_contains_pointer(area) {
                let d = ui.input(|i| i.smooth_scroll_delta);
                slide -= if d.x != 0.0 { d.x } else { d.y };
            }
            if last != (self.tab, n) {
                let (l, r) = (lefts[self.tab], lefts[self.tab] + widths[self.tab]);
                if l < slide {
                    slide = l;
                } else if r > slide + area.width() {
                    slide = r - area.width();
                }
            }
        }
        slide = slide.clamp(0.0, room);
        ui.data_mut(|d| d.insert_temp(slide_id, (slide, (self.tab, n))));
        let r = round(&t, rect.height() - 6.0);
        let mut row = ui.new_child(UiBuilder::new().max_rect(area));
        row.set_clip_rect(area.intersect(ui.clip_rect()));
        {
        let ui = &mut row;
        let slot = ui.painter().add(egui::Shape::Noop);
        let mut on_rect = None;
        let drag_id = Id::unique("tab-dragged");
        let mut drop_at: Option<(usize, usize)> = None;
        for i in 0..n {
            let pane = &self.tabs[i].panes[self.tabs[i].active];
            let pinned = self.tabs[i].pinned;
            let (title, dest) = (pane.place.title(), pane.place.dir().map(Path::to_path_buf));
            let r2 = Rect::from_min_size(pos2(area.left() + lefts[i] - slide, rect.top() + 2.0), vec2(widths[i] - 4.0, rect.height() - 6.0));
            let resp = ui.interact(r2, Id::unique(("tab", i)), Sense::click_and_drag());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, i == self.tab, title.as_str()));
            let on = i == self.tab;
            let dropping = resp.dnd_hover_payload::<DragFiles>().is_some();
            if on {
                on_rect = Some(r2);
            }
            let over = fade(ui, resp.id.with("hover"), (resp.hovered() && !on) || dropping);
            if over > 0.0 {
                ui.painter().rect_filled(r2, r, if dropping { alpha(t.accent, 0.3 * over) } else { alpha(t.text, 0.06 * over) });
            }
            let mut words_at = r2.left() + 12.0;
            if pinned {
                let px = (12.0 * ui.ctx().pixels_per_point()).round() as u32;
                let at = Rect::from_center_size(pos2(r2.left() + 16.0, r2.center().y), vec2(12.0, 12.0));
                match self.sh.icons.glyph(ui.ctx(), &["view-pin-symbolic", "pin-symbolic", "window-pin-symbolic"], px) {
                    Some(g) => {
                        ui.painter().image(g, at, UV, Color32::WHITE.gamma_multiply(0.8));
                    }
                    // (no pin in the icons: a small dot says it)
                    None => {
                        ui.painter().circle_filled(at.center(), 3.5, if on { t.text } else { t.dim });
                    }
                }
                words_at += 14.0;
            }
            line(ui, pos2(words_at, r2.center().y), &title, 13.0, if on { t.text } else { t.dim }, r2.right() - words_at - if pinned { 10.0 } else { 28.0 }, Align2::LEFT_CENTER);
            let close = Rect::from_center_size(pos2(r2.right() - 14.0, r2.center().y), vec2(20.0, 20.0));
            let mut closed = false;
            if (resp.hovered() || on) && !pinned {
                let px = (12.0 * ui.ctx().pixels_per_point()).round() as u32;
                if let Some(g) = self.sh.icons.glyph(ui.ctx(), &["window-close-symbolic", "window-close"], px) {
                    ui.painter().image(g, Rect::from_center_size(close.center(), vec2(12.0, 12.0)), UV, Color32::WHITE.gamma_multiply(0.8));
                }
                closed = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| close.contains(p));
            }
            // (a pinned tab is closed only from its menu or with the keys: no stray middle-click)
            if closed || (resp.middle_clicked() && !pinned) {
                self.sh.act(Action::CloseTab(i));
            } else if resp.clicked() {
                self.sh.act(Action::SwitchTab(i));
            }
            // (dragged along the row: put where it is let go)
            if resp.drag_started() {
                ui.data_mut(|d| d.insert_temp(drag_id, i));
            }
            if resp.dragged() || resp.drag_stopped() {
                if let Some(x) = ui.ctx().pointer_latest_pos().map(|p| p.x - area.left() + slide) {
                    let to = (0..n).find(|&k| x < lefts[k] + widths[k] / 2.0).map_or(n - 1, |k| if k > i { k - 1 } else { k });
                    drop_at = Some((i, to));
                    if resp.drag_stopped() {
                        self.sh.act(Action::MoveTab(i, to));
                        ui.data_mut(|d| d.remove::<usize>(drag_id));
                    }
                }
            }
            let sh = &mut self.sh;
            menu::on(&resp, sh, |ui, sh| {
                ui.set_min_width(240.0);
                if menu::item(ui, sh, ic::PIN, if pinned { tr("Unpin the tab") } else { tr("Pin the tab") }).on_hover_text(if pinned { "" } else { tr("Kept at the front, without a close button") }).clicked() {
                    sh.act(Action::Pin(i, !pinned));
                    ui.close();
                }
                let first = if pinned { 0 } else { pins };
                let last = if pinned { pins.saturating_sub(1) } else { n - 1 };
                if menu::Item::new(ic::LEFT, tr("Move to the left")).on(i > first).show(ui, sh).clicked() {
                    sh.act(Action::MoveTab(i, i - 1));
                    ui.close();
                }
                if menu::Item::new(ic::RIGHT, tr("Move to the right")).on(i < last).show(ui, sh).clicked() {
                    sh.act(Action::MoveTab(i, i + 1));
                    ui.close();
                }
                if menu::Item::new(ic::WINDOW, tr("Open in a new window")).on(dest.is_some()).show(ui, sh).on_disabled_hover_text(tr("Only a folder can")).clicked() {
                    sh.act(Action::TabWindow(i));
                    ui.close();
                }
                menu::sep(ui);
                if menu::item_keys(ui, sh, ic::CLOSE, tr("Close the tab"), "close_tab").clicked() {
                    sh.act(Action::CloseTab(i));
                    ui.close();
                }
                closed_tab_items(ui, sh);
            });
            if let (Some(dest), Some(p)) = (dest, resp.dnd_release_payload::<DragFiles>()) {
                // (as a folder takes them: what the other app agreed to, the drive, the right
                // button's menu (#684))
                drop_files(ui, &mut self.sh, p.0.clone(), dest);
            }
        }
        // (where a dragged tab would go: a line there)
        if let Some((from, to)) = drop_at.filter(|(f, t)| f != t) {
            let pins_b: Vec<bool> = self.tabs.iter().map(|x| x.pinned).collect();
            let to = crate::app::tab_slot(&pins_b, from, to);
            if to != from {
                let x = if to > from { lefts[to] + widths[to] } else { lefts[to] } + area.left() - slide - 2.0;
                ui.painter().rect_filled(Rect::from_center_size(pos2(x, rect.center().y - 1.0), vec2(3.0, rect.height() - 10.0)), t.small(2.0), t.accent);
            }
        }
        tab_marker(ui, Id::unique("tab-marker"), slot, rect.min, on_rect, mix(t.bg, t.text, 0.08), t.accent, r);
        // (slid: the tabs out of sight fade at the edge they're past)
        for (past, edge) in [(slide > 0.5, area.left()), (slide < room - 0.5, area.right())] {
            if past {
                let side = Rect::from_center_size(pos2(edge, rect.center().y), vec2(2.0, rect.height() - 12.0));
                ui.painter().rect_filled(side, 1.0, alpha(t.text, 0.25));
            }
        }
        }
        let plus = Rect::from_min_size(pos2(area.left() + (total - slide).min(area.width()) + 2.0, rect.top() + 2.0), vec2(30.0, rect.height() - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(plus).layout(Layout::left_to_right(Align::Center)));
        if glyph(&mut child, &mut self.sh, &["tab-new-symbolic", "list-add-symbolic", "list-add"], tr("New tab (Ctrl+T)"), true, false).clicked() {
            let id = self.active();
            let place = self.pane(id).map(|p| p.place.clone()).unwrap_or(Place::Dir(util::home()));
            self.sh.act(Action::NewTab(place));
        }
        // (every tab in a list, to find one by its name or folder)
        let at = Rect::from_min_size(pos2(rect.right() - 8.0 - 30.0, rect.top() + 2.0), vec2(30.0, rect.height() - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)));
        let tip = trf("All the tabs ({})", &[&(hint(&self.sh, "find_tab"))]);
        let open = self.sh.tab_list;
        let list = glyph(&mut child, &mut self.sh, &["view-list-symbolic", "view-more-symbolic", "open-menu-symbolic"], &tip, true, open);
        if list.clicked() {
            self.sh.tab_list = !self.sh.tab_list;
            self.sh.tab_find.clear();
        }
        if self.sh.tab_list {
            self.tab_list(ui, list.rect);
        }
    }

    /// the tabs open, in a list under its button: a word typed narrows it, Enter or a click goes
    /// to the first or that one
    fn tab_list(&mut self, ui: &mut Ui, button: Rect) {
        let t = self.sh.theme.clone();
        let words = crate::search::words(&self.sh.tab_find);
        let found: Vec<(usize, String, String, bool)> = self.tabs.iter().enumerate().filter_map(|(i, x)| {
            let p = &x.panes[x.active];
            let title = p.place.title();
            let path = p.place.dir().map(util::tilde).unwrap_or_default();
            (words.is_empty() || crate::app::tab_matches(&words, &title, &path)).then_some((i, title, path, x.pinned))
        }).collect();
        let pick_id = Id::unique("tab-list-pick");
        let mut pick: usize = ui.data(|d| d.get_temp(pick_id)).unwrap_or(0).min(found.len().saturating_sub(1));
        let mut go: Option<usize> = None;
        let mut shut = false;
        let w = 360.0;
        let area = egui::Area::new(Id::unique("tab-list")).order(egui::Order::Foreground).fixed_pos(pos2(button.right() - w, button.bottom() + 4.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(w - 14.0);
                let field = ui.add(egui::TextEdit::singleline(&mut self.sh.tab_find).hint_text(tr("Find a tab: its name or folder")).desired_width(f32::INFINITY));
                if !field.has_focus() && !ui.input(|i| i.pointer.any_down()) {
                    field.request_focus();
                }
                if field.changed() {
                    pick = 0;
                }
                let (up, down, enter, esc) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                if down {
                    pick = (pick + 1).min(found.len().saturating_sub(1));
                }
                if up {
                    pick = pick.saturating_sub(1);
                }
                if enter {
                    go = found.get(pick).map(|f| f.0);
                }
                if esc {
                    shut = true;
                }
                ui.add_space(4.0);
                if found.is_empty() {
                    ui.label(egui::RichText::new(tr("No tab has that in its name or folder")).color(t.dim));
                }
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (k, (i, title, path, pinned)) in found.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title.as_str()));
                        let lit = k == pick || resp.hovered();
                        if lit {
                            ui.painter().rect_filled(r, round(&t, 12.0), alpha(t.text, 0.08));
                        }
                        if k == pick && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        let front = *i == self.tab;
                        let name = if *pinned { trf("{}  · pinned", &[&title]) } else { title.clone() };
                        line(ui, pos2(r.left() + 10.0, r.top() + 13.0), &name, 13.0, if front { t.accent } else { t.text }, r.width() - 20.0, Align2::LEFT_CENTER);
                        line(ui, pos2(r.left() + 10.0, r.top() + 29.0), path, 11.5, t.dim, r.width() - 20.0, Align2::LEFT_CENTER);
                        if resp.clicked() {
                            go = Some(*i);
                        }
                    }
                });
            });
        });
        ui.data_mut(|d| d.insert_temp(pick_id, pick));
        // (a click outside it, not on its button, closes it)
        let outside = ui.input(|i| i.pointer.any_pressed()) && ui.ctx().pointer_interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !button.contains(p));
        if let Some(i) = go {
            self.sh.act(Action::SwitchTab(i));
            shut = true;
        }
        if shut || outside {
            self.sh.tab_list = false;
            self.sh.tab_find.clear();
            ui.data_mut(|d| d.remove::<usize>(pick_id));
        }
    }

    fn panes(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let tab = self.tab;
        let n = self.tabs[tab].panes.len();
        let gap = 8.0;
        // (side by side: the left one's share as the line between them was dragged)
        let share = if n == 2 { self.tabs[tab].split.clamp(0.2, 0.8) } else { 1.0 };
        let left_w = ((rect.width() - gap * (n as f32 - 1.0)) * share).round();
        let width_of = |p: usize| if p == 0 { left_w } else { rect.width() - gap - left_w };
        let left_of = |p: usize| if p == 0 { rect.left() } else { rect.left() + left_w + gap };
        let active = self.tabs[tab].active;
        let comparing = self.tabs[tab].compare.as_ref().map(|c| (c.inside, c.check.as_ref().map(|k| (k.done.load(Ordering::Relaxed), k.total, k.finished.load(Ordering::Relaxed)))));
        // (the pairs that couldn't be read: the first few, with why, in the tip)
        let unread: Vec<String> = self.tabs[tab].compare.as_ref().and_then(|c| c.check.as_ref()).map(|k| k.differ.lock().unwrap().iter().filter_map(|(a, _, why)| why.as_ref().map(|w| format!("{}: {w}", a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))).take(8).collect()).unwrap_or_default();
        let pressed = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
        let (tabs, sh) = (&mut self.tabs, &mut self.sh);
        let ctx = ui.ctx().clone();
        for p in 0..n {
            let card = Rect::from_min_size(pos2(left_of(p), rect.top()), vec2(width_of(p), rect.height()));
            // (two folders: the one the keys go to has the accent round it, which moves softly)
            let focus = fade(ui, Id::unique(("pane-focus", tab, p)), n > 1 && p == active);
            let edge = card_stroke(&t);
            hard_shadow(ui, &t, card, card_round(&t));
            ui.painter().rect(card, card_round(&t), card_fill(&t), Stroke::new(edge.width.max(if focus > 0.0 { 1.5 } else { 1.0 }), edge.color.lerp_to_gamma(alpha(t.accent, 0.9), focus)), StrokeKind::Inside);
            let mut r = card.shrink2(vec2(3.0, 4.0));
            if pressed.is_some_and(|pos| card.contains(pos)) && ui.rect_contains_pointer(card) && !egui::Popup::is_any_open(ui.ctx()) {
                tabs[tab].active = p;
            }
            sh.other = (n > 1).then(|| ((tab, 1 - p), tabs[tab].panes[1 - p].place.clone()));
            let pane = &mut tabs[tab].panes[p];
            if n > 1 {
                // (two folders: each says which it is)
                let head = Rect::from_min_size(r.min, vec2(r.width(), 24.0));
                r.min.y += 26.0;
                let said = match &pane.place {
                    Place::Dir(d) => util::tilde(d),
                    other => other.title(),
                };
                // (compared: how many differ, in their colours, at the right)
                let mut room = head.width() - 24.0;
                if let Some((inside, check)) = &comparing {
                    let inside = *inside;
                    let mut x = head.right() - 12.0;
                    let mut parts: Vec<(String, Color32)> = Vec::new();
                    if let Some((done, total, finished)) = check.filter(|_| inside) {
                        if !finished {
                            parts.push((trf("looking inside {} of {}…", &[&done, &total]), t.dim));
                        }
                    }
                    let counts: Vec<(usize, crate::compare::Diff)> = [crate::compare::Diff::Unsure, crate::compare::Diff::Inside, crate::compare::Diff::Size, crate::compare::Diff::Only].into_iter().map(|d| (pane.diffs.values().filter(|x| **x == d).count(), d)).filter(|x| x.0 > 0).collect();
                    // (narrow: the numbers alone, in their colours, the words in the tip)
                    let narrow = head.width() < 420.0;
                    for (k, d) in &counts {
                        parts.push((if narrow { k.to_string() } else { format!("{k} {}", d.said()) }, diff_colour(&t, *d)));
                    }
                    if parts.is_empty() {
                        parts.push((if narrow { tr("same").into() } else { tr("the same names and sizes").into() }, t.dim));
                    }
                    if narrow && !counts.is_empty() || !unread.is_empty() {
                        let mut tip = counts.iter().map(|(k, d)| format!("{k} {}", d.said())).collect::<Vec<_>>().join(", ");
                        for u in &unread {
                            tip += &format!("\n{u}");
                        }
                        ui.interact(head, Id::unique(("compare-counts", tab, p)), Sense::hover()).on_hover_text(tip);
                    }
                    for (text, c) in parts {
                        let g = ui.painter().layout_no_wrap(text, FontId::proportional(11.5), c);
                        x -= g.size().x;
                        ui.painter().galley(pos2(x, head.center().y - g.size().y / 2.0), g, c);
                        x -= 12.0;
                    }
                    room = (x - head.left() - 18.0).max(40.0);
                }
                line(ui, pos2(head.left() + 12.0, head.center().y), &said, 12.0, mix(t.dim, t.text, focus), room, Align2::LEFT_CENTER);
                ui.painter().hline(head.shrink2(vec2(8.0, 0.0)).x_range(), head.bottom() + 1.0, Stroke::new(1.0, alpha(t.outline, 0.5)));
            }
            // (narrowed: what it is narrowed to, each one to take off, and one Clear for it all)
            if pane.filters.any() {
                let head = Rect::from_min_size(r.min, vec2(r.width(), 30.0));
                r.min.y += 32.0;
                let mut child = ui.new_child(UiBuilder::new().id_salt(("chips", tab, p)).max_rect(head.shrink2(vec2(8.0, 2.0))).layout(Layout::left_to_right(Align::Center)));
                child.spacing_mut().item_spacing.x = 6.0;
                child.label(egui::RichText::new(tr("Only:")).size(12.5).color(t.dim));
                for (which, said) in pane.filters.said() {
                    let b = child.add(egui::Button::new(egui::RichText::new(format!("{said}  ×")).size(12.5)).corner_radius(round(&t, 24.0)).fill(alpha(t.accent, if t.dark { 0.28 } else { 0.18 })));
                    if b.on_hover_text(tr("Take this off")).clicked() {
                        pane.filters = pane.filters.without(which);
                        let s = sh.settings.clone();
                        pane.refilter(&s);
                    }
                }
                if child.button(egui::RichText::new(tr("Clear")).size(12.5)).on_hover_text(tr("The name typed and these, all taken off")).clicked() {
                    sh.act(Action::ClearSearch((tab, p)));
                }
                if pane.place.dir().is_some() && child.button(egui::RichText::new(tr("Keep this search…")).size(12.5)).clicked() {
                    sh.act(Action::SaveSearchAsk((tab, p)));
                }
            }
            // (the collection: how much it is, and what to do with all of it. Two rows when it's narrow)
            if pane.place == Place::Collection && !sh.collected.is_empty() {
                let two = r.width() < 620.0;
                let high = if two { 62.0 } else { 32.0 };
                let head = Rect::from_min_size(r.min, vec2(r.width(), high));
                r.min.y += high + 2.0;
                let gone = if pane.loading { 0 } else { sh.collected.len().saturating_sub(pane.entries.len()) };
                let (some, said) = (!pane.entries.is_empty(), collection_said(&pane.entries));
                let row = |k: f32| Rect::from_min_size(head.min + vec2(10.0, 2.0 + 30.0 * k), vec2(head.width() - 20.0, 28.0));
                let mut left = ui.new_child(UiBuilder::new().id_salt(("gathered", tab, p)).max_rect(row(0.0)).layout(Layout::left_to_right(Align::Center)));
                left.spacing_mut().item_spacing.x = 8.0;
                if some {
                    left.label(egui::RichText::new(said).size(12.5).color(t.dim));
                }
                // (out of reach isn't gone: a folder that can't be read, a drive in trouble (#773).
                // Looked at every few seconds, a slow drive is asked no more than that)
                let key = Id::unique("collection-away");
                let now = ui.input(|i| i.time);
                let (_, _, away) = ui.ctx().data(|d| d.get_temp::<(f64, usize, usize)>(key)).filter(|k| gone > 0 && k.1 == gone && now - k.0 < 3.0).unwrap_or_else(|| {
                    let k = (now, gone, if gone == 0 { 0 } else { sh.collected.iter().filter(|p| std::fs::symlink_metadata(p).is_err() && !crate::gathered::gone(p)).count().min(gone) });
                    ui.ctx().data_mut(|d| d.insert_temp(key, k));
                    k
                });
                let gone = gone - away;
                if away > 0 && left.button(egui::RichText::new(trf("{} can't be reached", &[&away])).size(12.5).color(t.error)).on_hover_text(tr("Still in the collection: click to look again")).clicked() {
                    sh.act(Action::Reload);
                }
                if gone > 0 && left.button(egui::RichText::new(trf("{} no longer there  ×", &[&gone])).size(12.5).color(t.error)).on_hover_text(tr("Moved or deleted by another app: take them out of the collection")).clicked() {
                    sh.act(Action::CollectionTidy);
                }
                let mut right = ui.new_child(UiBuilder::new().id_salt(("gathered-do", tab, p)).max_rect(row(if two { 1.0 } else { 0.0 })).layout(if two { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }));
                right.spacing_mut().item_spacing.x = 6.0;
                let mut does = vec![(tr("Copy to…"), Action::CollectionAsk(false), some), (tr("Compress…"), Action::CollectionAsk(true), some), (tr("Empty…"), Action::EmptyCollectionAsk, true)];
                if !two {
                    does.reverse();
                }
                for (words, act, on) in does {
                    if right.add_enabled(on, egui::Button::new(egui::RichText::new(words).size(12.5))).clicked() {
                        sh.act(act);
                    }
                }
            }
            // (somewhere new, or shown another way: it glides up into place as it fades in)
            let k = since(&ctx, pane.arrived, 0.26);
            let mut child = ui.new_child(UiBuilder::new().id_salt(("pane", tab, p)).max_rect(r.translate(vec2(0.0, (1.0 - k) * 12.0))).layout(Layout::top_down(Align::Min)));
            child.set_clip_rect(r);
            child.multiply_opacity(k);
            if p == active || n == 1 {
                pane_ui(&mut child, pane, sh, (tab, p));
            } else {
                // (the other folder in its own look: a change made in it stays with it)
                let showing = Way::of(&sh.settings);
                let mine = pane.look_in(&sh.settings);
                mine.put(&mut sh.settings);
                pane_ui(&mut child, pane, sh, (tab, p));
                let after = Way::of(&sh.settings);
                showing.put(&mut sh.settings);
                if after != mine {
                    match pane.place.dir().map(Path::to_path_buf) {
                        Some(d) if sh.settings.per_folder => {
                            pane.look = Some(after);
                            sh.folders.edit(&d, |f| f.look = Some(after));
                        }
                        _ => {
                            if sh.settings.saved_look.is_some() {
                                sh.settings.saved_look = Some(after);
                            } else {
                                after.put(&mut sh.settings);
                            }
                            sh.settings.save();
                        }
                    }
                    let s = sh.settings.clone();
                    pane.refilter(&s);
                }
            }
        }
        // (the line between the two: after them, so it is the one clicked there)
        if n == 2 {
            let line = Rect::from_min_max(pos2(rect.left() + left_w, rect.top()), pos2(rect.left() + left_w + gap, rect.bottom()));
            let grip = ui.interact(line, Id::unique(("split-line", tab)), Sense::click_and_drag()).on_hover_text(tr("Drag to make one side wider; double-click: half and half"));
            if grip.dragged() {
                if let Some(x) = grip.interact_pointer_pos().map(|p| p.x) {
                    self.tabs[tab].split = ((x - rect.left() - gap / 2.0) / (rect.width() - gap)).clamp(0.2, 0.8);
                }
            }
            if grip.double_clicked() {
                self.tabs[tab].split = 0.5;
            }
            let over = fade(ui, grip.id.with("hover"), grip.hovered() || grip.dragged());
            if over > 0.0 {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                let mid = Rect::from_center_size(line.center(), vec2(3.0, 44.0));
                ui.painter().rect_filled(mid, t.small(2.0), alpha(t.accent, 0.8 * over));
            }
        }
    }

    /// what is said over the file chooser's row: a question or what's wrong (true), else a warning
    /// or who asks
    fn pick_line(&self) -> Option<(String, bool)> {
        let pk = self.pick.as_ref()?;
        if let Some(said) = &pk.said {
            return Some((said.clone(), true));
        }
        if pk.ask.save && crate::chooser::runs(&pk.name) {
            return Some((tr("This is a program: only open it later if you trust where it's from").into(), false));
        }
        pk.by.as_ref().map(|by| (trf("For {}", &[&by]), false))
    }

    /// (narrow: the name over the buttons, or they would lie on each other)
    fn pick_narrow(&self, w: f32) -> bool {
        self.pick.as_ref().is_some_and(|pk| w < if pk.ask.filters.is_empty() { 620.0 } else { 800.0 } && (pk.ask.save || !pk.ask.filters.is_empty()))
    }

    fn pick_high(&self, w: f32) -> f32 {
        (if self.pick_line().is_some() { 72.0 } else { 48.0 }) + if self.pick_narrow(w) { 38.0 } else { 0.0 } + if self.pick.as_ref().is_some_and(|pk| !pk.ask.choices.is_empty()) { 38.0 } else { 0.0 }
    }

    /// the file chooser's row at the bottom: what kind of files, the name (saving), Cancel and the
    /// app's own button (#116); over it, what there is to say
    fn pick_bar(&mut self, ui: &mut Ui, mut rect: Rect) {
        let t = self.sh.theme.clone();
        let ctx = ui.ctx().clone();
        let id = self.active();
        // (gone to another folder: the question about the file in the last one goes too)
        let here = self.pane(id).and_then(|p| p.place.dir().map(Path::to_path_buf));
        if let Some(pk) = &mut self.pick {
            if pk.replace.as_ref().is_some_and(|(to, _)| to.parent() != here.as_deref()) {
                pk.replace = None;
                pk.said = None;
            }
        }
        let line = self.pick_line();
        if let Some((text, hard)) = line {
            let top = Rect::from_min_size(rect.min + vec2(14.0, 6.0), vec2(rect.width() - 28.0, 22.0));
            rect.min.y += 24.0;
            let mut row = ui.new_child(UiBuilder::new().max_rect(top).layout(egui::Layout::left_to_right(egui::Align::Center)));
            row.add(egui::Label::new(egui::RichText::new(&text).color(if hard { t.error } else { t.dim })).truncate()).on_hover_text(text);
        }
        // (the app's own questions (an encoding, "read-only"), on a row of their own (#822))
        if let Some(pk) = self.pick.as_mut().filter(|pk| !pk.ask.choices.is_empty()) {
            let r = Rect::from_min_size(rect.min + vec2(12.0, 8.0), vec2(rect.width() - 24.0, 32.0));
            rect.min.y += 38.0;
            let mut row = ui.new_child(UiBuilder::new().id_salt("pick-choices").max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
            egui::ScrollArea::horizontal().id_salt("pick-choices-scroll").show(&mut row, |ui| {
                ui.horizontal_centered(|ui| {
                    for (i, (id, label, answers, _)) in pk.ask.choices.iter().enumerate() {
                        let Some(now) = pk.choices.get_mut(i) else { continue };
                        if answers.is_empty() {
                            let mut on = now == "true";
                            if ui.checkbox(&mut on, label).changed() {
                                *now = on.to_string();
                            }
                        } else {
                            ui.label(egui::RichText::new(label).color(t.dim));
                            let shown = answers.iter().find(|a| a.0 == *now).map(|a| a.1.clone()).unwrap_or_default();
                            egui::ComboBox::from_id_salt(("pick-choice", i, id)).width(150.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                                for (a, said) in answers {
                                    if ui.selectable_label(now == a, said).clicked() {
                                        *now = a.clone();
                                    }
                                }
                            });
                        }
                        ui.add_space(10.0);
                    }
                });
            });
        }
        let upper = self.pick_narrow(rect.width()).then(|| {
            let r = Rect::from_min_size(rect.min + vec2(12.0, 8.0), vec2(rect.width() - 24.0, 32.0));
            rect.min.y += 38.0;
            ui.new_child(UiBuilder::new().id_salt("pick-upper").max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)))
        });
        // (the buttons first, at the right: what is said beside them never pushes them away)
        let mut row = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 8.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let Some(pk) = &mut self.pick else { return };
        if !pk.told {
            pk.told = true;
            crate::chooser::shown(&pk.ask);
        }
        let mut accept = false;
        let mut cancel = false;
        let mut folder = false;
        let over = pk.replace.is_some();
        let (word, fill, ink) = if over { (tr("Replace"), t.error, t.bg) } else { (pk.ask.accept.as_str(), t.accent, t.on_accent) };
        if row.add(egui::Button::new(egui::RichText::new(word).color(ink)).fill(fill).min_size(vec2(90.0, 30.0))).clicked() {
            accept = true;
        }
        if row.add(egui::Button::new(tr("Cancel")).min_size(vec2(80.0, 30.0))).clicked() {
            cancel = true;
        }
        if (pk.ask.save || pk.ask.directory) && row.add(egui::Button::new(tr("New folder")).min_size(vec2(0.0, 30.0))).clicked() {
            folder = true;
        }
        row.add_space(8.0);
        let mut fields = upper.unwrap_or_else(|| {
            let left = row.available_rect_before_wrap();
            row.new_child(UiBuilder::new().id_salt("pick-left").max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)))
        });
        {
            let row = &mut fields;
            if !pk.ask.filters.is_empty() {
                let shown = pk.filter.and_then(|i| pk.ask.filters.get(i)).map(|f| f.0.clone()).unwrap_or_else(|| tr("All files").into());
                egui::ComboBox::from_id_salt("pick-filter").width(180.0).truncate().selected_text(shown).show_ui(row, |ui| {
                    if ui.selectable_label(pk.filter.is_none(), tr("All files")).clicked() {
                        pk.filter = None;
                    }
                    for (i, f) in pk.ask.filters.iter().enumerate() {
                        if ui.selectable_label(pk.filter == Some(i), &f.0).clicked() {
                            pk.filter = Some(i);
                        }
                    }
                });
            }
            if pk.ask.save {
                row.label(egui::RichText::new(tr("Name")).color(t.dim));
                let w = row.available_width().clamp(80.0, 640.0);
                let mut out = egui::TextEdit::singleline(&mut pk.name).id_salt("pick-name").desired_width(w).show(row);
                let r = &out.response;
                if std::mem::take(&mut pk.fresh) {
                    r.request_focus();
                    let stem = util::split_ext(&pk.name).0.chars().count();
                    out.state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(stem))));
                    out.state.clone().store(row.ctx(), r.id);
                }
                if r.changed() {
                    pk.replace = None;
                    pk.said = None;
                }
                if r.lost_focus() && row.input(|i| i.key_pressed(Key::Enter)) {
                    accept = true;
                    // (asked whether to replace: the keyboard stays here, Enter answers it)
                    r.request_focus();
                }
                if r.lost_focus() && row.input(|i| i.key_pressed(Key::Escape)) {
                    cancel = true;
                }
            } else if pk.ask.directory && pk.said.is_none() {
                row.add(egui::Label::new(egui::RichText::new(tr("The folder selected, or the one shown")).color(t.dim)).truncate());
            }
        }
        if cancel {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if folder {
            self.perform(Action::NewFolder(id), &ctx);
        } else if accept {
            self.pick_accept(&ctx);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let id = self.active();
        let Some(pane) = self.tabs.get(id.0).and_then(|tb| tb.panes.get(id.1)) else { return };
        let sel = pane.sel_info(ui.ctx().input(|i| i.time));
        let st = &self.sh.settings;
        let size_of = |b: u64| if st.status_bytes { trf("{} ({} bytes)", &[&(util::size_text(b)), &b]) } else { util::size_text(b) };
        let left = if sel.count > 0 {
            let (bytes, files) = (sel.bytes, sel.files);
            if let Some(e) = &sel.one {
                // (what is said: as Settings → Status bar has it)
                let mut parts = vec![format!("“{}”", e.name)];
                if st.status_size && !e.is_dir {
                    parts.push(size_of(e.size));
                }
                if st.status_type && !e.is_dir {
                    parts.push(mime::db().describe(&e.mime, &e.name));
                }
                if st.status_date {
                    parts.push(util::time_text(e.mtime));
                }
                parts.join("  ·  ")
            } else if files > 0 && st.status_size {
                trf("{} selected  ·  {}", &[&sel.count, &(size_of(bytes))])
            } else {
                trf("{} selected", &[&sel.count])
            }
        } else if let Some(sr) = &pane.search {
            let n = pane.shown.len();
            let found = trf("{} found", &[&n]);
            if !sr.done || pane.search_due.is_some() {
                trf("Looking in {}…  {}", &[&(util::tilde(&sr.root)), &found])
            } else if sr.capped {
                trf("{} here and below (the first {}: type more to narrow it)", &[&found, &(crate::search::MOST)])
            } else if sr.skipped > 0 {
                trf("{} here and below ({} couldn't be read)", &[&found, &sr.skipped])
            } else {
                trf("{} here and below", &[&found])
            }
        } else if pane.loading && pane.entries.is_empty() {
            tr("Reading…").to_string()
        } else {
            let dirs = pane.shown.iter().filter(|&&i| pane.entries[i].is_dir).count();
            let files = pane.shown.len() - dirs;
            let hidden = pane.entries.len() - pane.shown.len();
            let folders_said = |n: usize| crate::i18n::count(n, "{} folder", "{} folders");
            let files_said = |n: usize| crate::i18n::count(n, "1 file", "{} files");
            let mut s = match (dirs, files) {
                (0, 0) => tr("Nothing").to_string(),
                (d, 0) => folders_said(d),
                (0, f) => files_said(f),
                (d, f) => format!("{}, {}", folders_said(d), files_said(f)),
            };
            // (how much is here (monolith #130): the files on show added up; with Settings → Status
            // bar → The open folder's size, everything in the folder all the way down, as the list's
            // Size column counts a folder ("> ": more than it could count or read))
            if st.status_size {
                let whole = pane.place.dir().filter(|_| st.status_folder).map(|d| (d.to_path_buf(), std::fs::metadata(d).map(|m| std::os::unix::fs::MetadataExt::mtime(&m)).unwrap_or(0)));
                match whole {
                    Some((d, mtime)) => match self.sh.sizes.get(&d, mtime) {
                        Some(total) => s.push_str(&format!("  ·  {}{}", if total.more || total.missed { "> " } else { "" }, size_of(total.bytes))),
                        None => s.push_str("  ·  …"),
                    },
                    None if files > 0 => s.push_str(&format!("  ·  {}", size_of(pane.shown.iter().map(|&i| &pane.entries[i]).filter(|e| !e.is_dir).map(|e| e.size).sum()))),
                    None => {}
                }
            }
            if hidden > 0 && pane.filter.is_empty() {
                s.push_str(&format!("  ·  {}", trf("{} hidden", &[&hidden])));
            }
            s
        };
        let free = pane.place.dir().and_then(|d| places::space_soon(d, ui.ctx())).map(|(f, _)| trf("{} free", &[&(util::size_text(f))])).unwrap_or_default();
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 2.0))).layout(Layout::right_to_left(Align::Center)));
        let ui = &mut child;
        // work going on: how far, and a way to stop it
        if let Some(j) = self.sh.jobs.last().cloned() {
            if glyph(ui, &mut self.sh, &["window-close-symbolic", "window-close"], tr("Stop"), true, false).clicked() {
                j.cancel.store(true, Ordering::Relaxed);
                j.paused.store(false, Ordering::Relaxed);
            }
            let paused = j.paused.load(Ordering::Relaxed);
            if glyph(ui, &mut self.sh, if paused { &["media-playback-start-symbolic", "media-playback-start"] } else { &["media-playback-pause-symbolic", "media-playback-pause"] }, if paused { tr("Go on") } else { tr("Pause") }, true, paused).clicked() {
                j.paused.store(!paused, Ordering::Relaxed);
            }
            let open = self.sh.jobs_open;
            if glyph(ui, &mut self.sh, &["view-list-bullet-symbolic", "view-list-symbolic", "view-list"], tr("All the work going on, and the copies done"), true, open).clicked() {
                self.sh.jobs_open = !open;
            }
            let (bar, _) = ui.allocate_exact_size(vec2(110.0, 6.0), Sense::hover());
            ui.painter().rect_filled(bar, t.small(3.0), t.raised);
            match j.fraction() {
                Some(f) => {
                    // (it moves along smoothly, not in jumps)
                    let f = ui.ctx().ease_value(Id::unique(("job", j.title.as_str())), f, 0.3);
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f, bar.height())), t.small(3.0), t.accent);
                }
                None => {
                    // (no telling how far: a piece that goes back and forth)
                    let k = to_and_fro(ui);
                    ui.painter().rect_filled(Rect::from_min_size(pos2(bar.left() + (bar.width() - 30.0) * k, bar.top()), vec2(30.0, bar.height())), t.small(3.0), t.accent);
                }
            }
            let more = self.sh.jobs.len() - 1;
            let note = j.note.lock().unwrap().clone();
            let said = if more > 0 { format!("{} (+{more})", j.title) } else if note.is_empty() { j.title.clone() } else { format!("{}: {note}", j.title) };
            let said = if paused { trf("Paused: {}", &[&said]) } else { said };
            let said = match j.left().filter(|_| !paused) {
                Some(d) => format!("{said} · {}", left_words(d)),
                None => said,
            };
            let w = (ui.available_width() * 0.5).max(60.0);
            let (r, resp) = ui.allocate_exact_size(vec2(w.min(360.0), 20.0), Sense::click());
            line(ui, pos2(r.right(), r.center().y), &said, 12.0, if resp.hovered() { t.accent } else { t.text }, r.width(), Align2::RIGHT_CENTER);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.sh.jobs_open = !self.sh.jobs_open;
            }
        } else {
            // (in the Trash with something in it: emptying it is one click away, not only in the
            // right-click menu (monolith #123))
            if pane.place == Place::Trash && !pane.entries.is_empty() {
                if ui.add(egui::Button::new(egui::RichText::new(tr("Empty the trash…")).size(12.0).color(t.error)).small()).clicked() {
                    self.sh.act(Action::EmptyTrashAsk);
                }
                ui.add_space(8.0);
            }
            ui.label(egui::RichText::new(free).size(12.0).color(t.dim));
            ui.add_space(8.0);
            ui.spacing_mut().slider_width = 84.0;
            let mut z = self.sh.settings.zoom;
            if ui.add(egui::Slider::new(&mut z, 32.0..=256.0).show_value(false)).on_hover_text(tr("Size (Ctrl + wheel)")).changed() {
                self.sh.settings.zoom = z.round();
                self.sh.act(Action::Save);
            }
            // (copies and moves were done this time: their list, to show where they went or try again)
            if !self.sh.finished.is_empty() {
                ui.add_space(4.0);
                let open = self.sh.jobs_open;
                if glyph(ui, &mut self.sh, &["view-list-bullet-symbolic", "view-list-symbolic", "view-list"], tr("The copies and moves done this time"), true, open).clicked() {
                    self.sh.jobs_open = !open;
                }
            }
        }
        let room = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(room, 20.0), Sense::hover());
        line(ui, pos2(r.left(), r.center().y), &left, 12.0, t.dim, r.width() - 8.0, Align2::LEFT_CENTER);
    }

    /// the details of what is selected (F11)
    fn info_panel(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        hard_shadow(ui, &t, rect, card_round(&t));
        ui.painter().rect(rect, card_round(&t), card_fill(&t), card_stroke(&t), StrokeKind::Inside);
        let id = self.active();
        let Some(pane) = self.tabs.get(id.0).and_then(|tb| tb.panes.get(id.1)) else { return };
        let sel = pane.sel_info(ui.ctx().input(|i| i.time));
        let shown: Option<Entry> = match sel.count {
            0 => pane.place.dir().and_then(crate::dir::entry_of),
            1 => sel.one.clone(),
            _ => None,
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink(14.0)).layout(Layout::top_down(Align::Center)));
        let ui = &mut child;
        let sh = &mut self.sh;
        match shown {
            Some(e) => {
                let side = (rect.width() - 60.0).min(160.0);
                let (pic, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                paint_picture(ui, sh, &e, pic, false);
                ui.add_space(10.0);
                let g = ui.painter().layout_job(text_job(&e.name, 14.0, t.text, rect.width() - 28.0, 4, true));
                let (r, _) = ui.allocate_exact_size(vec2(rect.width() - 28.0, g.size().y), Sense::hover());
                ui.painter().galley(pos2(r.center().x, r.top()), g, t.text);
                ui.add_space(10.0);
                let mut row = |k: &str, v: String| {
                    if v.is_empty() {
                        return;
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(rect.width() - 28.0, 19.0), Sense::hover());
                    line(ui, pos2(r.left(), r.center().y), k, 12.0, t.dim, 70.0, Align2::LEFT_CENTER);
                    line(ui, pos2(r.left() + 72.0, r.center().y), &v, 12.0, t.text, r.width() - 72.0, Align2::LEFT_CENTER);
                };
                row(tr("Type"), if e.is_dir { tr("Folder").into() } else { mime::db().describe(&e.mime, &e.name) });
                row(tr("Size"), if e.is_dir { e.count.map(|c| trf("{} things", &[&c])).unwrap_or_default() } else { util::size_text(e.size) });
                row(tr("Modified"), util::time_text(e.mtime));
                row(tr("In"), e.origin.as_ref().and_then(|o| o.parent()).or(e.path.parent()).map(util::tilde).unwrap_or_default());
            }
            None => {
                ui.add_space(30.0);
                let bytes = sel.bytes;
                ui.label(egui::RichText::new(trf("{} things", &[&sel.count])).size(15.0));
                ui.label(egui::RichText::new(util::size_text(bytes)).color(t.dim));
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let t = self.sh.theme.clone();
        if self.dialog.is_none() {
            self.dialog_shown = false;
            return;
        }
        // (it fades in and rises into place, the window behind it dimming)
        if !self.dialog_shown {
            self.dialog_shown = true;
            self.dialog_at = ctx.input(|i| i.time);
        }
        let k = since(ctx, self.dialog_at, 0.2);
        let Some(d) = self.dialog.as_mut() else { return };
        let frame = egui::Frame::new()
            .fill(t.panel)
            .stroke(if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, alpha(t.outline, 0.8)) })
            .corner_radius(t.panel().round() as u8)
            .inner_margin(22)
            .shadow(float_shadow(&t, egui::Shadow { offset: [0, 10], blur: 36, spread: 0, color: Color32::from_black_alpha(if t.dark { 110 } else { 50 }) }));
        // (Tab went to a button or a box in here: Enter is that one's, which egui presses itself.
        // On Cancel it did what the dialog was for as well)
        let on_a_button = !ctx.text_edit_focused() && ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).is_some_and(|r| r.layer_id.order != egui::Order::Background);
        let enter = !on_a_button && ctx.input(|i| i.key_pressed(Key::Enter));
        let danger = |ui: &mut Ui, text: &str| ui.add(egui::Button::new(egui::RichText::new(text).color(t.error))).clicked();
        let list = |ui: &mut Ui, names: &[String]| {
            for n in names.iter().take(6) {
                ui.label(egui::RichText::new(n).color(t.dim));
            }
            if names.len() > 6 {
                ui.label(egui::RichText::new(trf("and {} more", &[&(names.len() - 6)])).color(t.dim));
            }
        };
        let mut answer: Option<Option<Conflict>> = None;
        let mut act: Option<Action> = None;
        let mid = Id::unique("question");
        let area = egui::Modal::default_area(mid).anchor(Align2::CENTER_CENTER, vec2(0.0, (1.0 - k) * 18.0));
        let wide = matches!(d, Dialog::Settings | Dialog::RenameMany(_) | Dialog::Connect(_));
        let modal = egui::Modal::new(mid).area(area).backdrop_color(Color32::from_black_alpha((if t.dark { 110.0 } else { 70.0 } * k) as u8)).frame(egui::Frame::NONE).show(ctx, |ui| {
            ui.multiply_opacity(k);
            frame.show(ui, |ui| {
            ui.set_width(match d {
                Dialog::Fills { .. } => 680.0,
                Dialog::Conflict { .. } => 600.0,
                Dialog::Copies { .. } => 560.0,
                Dialog::Settings => (ctx.content_rect().width() - 80.0).clamp(560.0, 900.0),
                Dialog::Collection { .. } | Dialog::Rar | Dialog::Compress { .. } => 480.0,
                _ if wide => 470.0,
                _ => 380.0,
            });
            ui.spacing_mut().item_spacing.y = 8.0;
            match d {
                Dialog::Delete(paths, _) => {
                    ui.label(egui::RichText::new(if paths.len() == 1 { tr("Delete this for good?").to_string() } else { trf("Delete these {} things for good?", &[&(paths.len())]) }).size(15.0));
                    // (a name that comes twice (search results from several folders) told apart by
                    // its folder (#229))
                    let names: Vec<String> = paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
                    let said: Vec<String> = paths.iter().zip(&names).map(|(p, n)| if names.iter().filter(|x| *x == n).count() > 1 { trf("{}  —  in {}", &[&n, &(p.parent().map(util::tilde).unwrap_or_default())]) } else { n.clone() }).collect();
                    list(ui, &said);
                    ui.label(egui::RichText::new(tr("They don't go to the trash: they can't be brought back.")).color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Delete")) || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Purge(entries, _) => {
                    ui.label(egui::RichText::new(if entries.len() == 1 { tr("Delete this for good?").to_string() } else { trf("Delete these {} things for good?", &[&(entries.len())]) }).size(15.0));
                    // (the trash: where each was, and when it was put there, when names come twice (#229))
                    let said: Vec<String> = entries.iter().map(|e| if entries.iter().filter(|x| x.name == e.name).count() > 1 { trf("{}  —  from {}, {}", &[&e.name, &e.origin.as_ref().and_then(|o| o.parent()).map(util::tilde).unwrap_or_default(), &util::time_text(e.mtime)]) } else { e.name.clone() }).collect();
                    list(ui, &said);
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Delete")) || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::EmptyTrash(items) => {
                    ui.label(egui::RichText::new(tr("Empty the trash?")).size(15.0));
                    ui.label(egui::RichText::new(crate::i18n::count(items.len(), "The {} thing in it is deleted for good.", "The {} things in it are deleted for good.")).color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Empty it")) || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Conflict { clashes, dest, moving, sources, .. } => {
                    let folder = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
                    let n = clashes.len();
                    ui.label(egui::RichText::new(if n == 1 { trf("“{}” has one of these already", &[&folder]) } else { trf("“{}” has {} of these already", &[&folder, &n]) }).size(15.0));
                    ui.label(egui::RichText::new(tr("Pick for each one: keep both (the one coming gets a number), skip it, or replace the one there.")).size(12.0).color(t.dim));
                    // (the same answer for all of them: only when asked for, with these)
                    if n > 1 {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tr("All of them:")).size(12.5).color(t.dim));
                            for (words, c) in [(tr("Keep both for all"), Conflict::KeepBoth), (tr("Skip all"), Conflict::Skip), (tr("Replace all"), Conflict::Replace)] {
                                if ui.button(words).clicked() {
                                    for x in clashes.iter_mut() {
                                        x.choice = c;
                                    }
                                }
                            }
                        });
                    }
                    ui.separator();
                    // (every row as wide, room kept for the scroll bar)
                    let row_w = ui.available_width() - 14.0;
                    egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (i, c) in clashes.iter_mut().enumerate().take(200) {
                            clash_row(ui, &mut self.sh, &t, i, c, row_w);
                            ui.add_space(6.0);
                        }
                        if n > 200 {
                            ui.label(egui::RichText::new(trf("and {} more (they get the answer picked for all)", &[&(n - 200)])).color(t.dim));
                        }
                    });
                    ui.separator();
                    let count = |k: Conflict| clashes.iter().filter(|c| c.choice == k).count();
                    let (both, skip, over) = (count(Conflict::KeepBoth), count(Conflict::Skip), count(Conflict::Replace));
                    let mut said = Vec::new();
                    if both > 0 {
                        said.push(trf("{} kept beside", &[&both]));
                    }
                    if skip > 0 {
                        said.push(trf("{} skipped", &[&skip]));
                    }
                    if over > 0 {
                        said.push(trf("{} replaced", &[&over]));
                    }
                    let rest = sources.len().saturating_sub(n);
                    if rest > 0 {
                        said.push(trf(if *moving { "{} more moved" } else { "{} more copied" }, &[&rest]));
                    }
                    ui.label(egui::RichText::new(said.join(", ")).size(12.5).color(if over > 0 { t.error } else { t.dim }));
                    ui.horizontal(|ui| {
                        let go = if over > 0 { danger(ui, tr("Go on")) } else { ui.button(tr("Go on")).clicked() };
                        if go {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::SendOver { sources, dest, moving, .. } => {
                    let n = sources.len();
                    let what = if *moving { tr("Move") } else { tr("Copy") };
                    let folder = dest.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
                    ui.label(egui::RichText::new(if n == 1 { trf("{} this into “{}”?", &[&what, &folder]) } else { trf("{} these {} things into “{}”?", &[&what, &n, &folder]) }).size(15.0));
                    list(ui, &sources.iter().map(|p| p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()).collect::<Vec<_>>());
                    ui.label(egui::RichText::new(trf("Into {} (the other side)", &[&(util::tilde(dest))])).color(t.dim));
                    ui.label(egui::RichText::new(tr("Your clipboard is left as it is.")).size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new(what).strong()).clicked() || enter {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Properties(p) => {
                    let e = p.entries.clone();
                    let title = if e.len() == 1 { e[0].name.clone() } else { trf("{} things", &[&(e.len())]) };
                    ui.label(egui::RichText::new(title).size(15.0));
                    let in_trash = e.iter().any(|x| x.origin.is_some());
                    let song = matches!(e.as_slice(), [one] if one.kind == Kind::Audio && one.origin.is_none());
                    // (what can be looked at: about it, its rights, its emblems, a song's tags)
                    let mut tabs: Vec<(u8, &str)> = vec![(0, tr("About"))];
                    if !in_trash {
                        tabs.push((1, tr("Rights")));
                        tabs.push((2, tr("Emblems")));
                    }
                    if song {
                        tabs.push((3, tr("Tags")));
                    }
                    let one_file = matches!(e.as_slice(), [one] if !one.is_dir && one.origin.is_none());
                    if one_file {
                        tabs.push((4, tr("Checksum")));
                    }
                    if tabs.len() > 1 {
                        ui.horizontal(|ui| {
                            for (k, name) in &tabs {
                                if ui.selectable_label(p.tab == *k, *name).clicked() {
                                    p.tab = *k;
                                }
                            }
                        });
                        ui.separator();
                    }
                    let paths: Vec<PathBuf> = e.iter().map(|x| x.path.clone()).collect();
                    if let Some(why) = &p.away {
                        ui.label(egui::RichText::new(why).color(t.error));
                    }
                    ui.add_enabled_ui(p.away.is_none(), |ui| match p.tab {
                        1 => props_rights(ui, &t, &e, &p.rights, &mut p.rights_asked, &mut act),
                        2 => {
                            let mut names = vec!["emblem-important", "emblem-favorite", "emblem-urgent", "emblem-default", "emblem-new", "emblem-documents", "emblem-photos", "emblem-music", "emblem-videos", "emblem-downloads", "emblem-mail", "emblem-web", "emblem-package", "emblem-system", "emblem-readonly", "emblem-locked", "emblem-synchronizing", "emblem-shared"].into_iter().map(String::from).collect::<Vec<_>>();
                            for n in self.sh.icons.all_names().iter() {
                                if n.starts_with("emblem-") && !names.contains(n) && !n.contains("symbolic") {
                                    names.push(n.clone());
                                }
                            }
                            // (of all of them: one some have shows half-set, and a click takes it off
                            // them all (#381))
                            let has = |sh: &Sh, n: &str| paths.iter().filter(|p| sh.marks.get(p).is_some_and(|m| m.emblems.iter().any(|x| x == n))).count();
                            ui.label(egui::RichText::new(tr("Small pictures shown on its icon (the first three)")).size(12.0).color(t.dim));
                            egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                                egui::Grid::new("emblems").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                                    for (k, n) in names.iter().enumerate() {
                                        let count = has(&self.sh, n);
                                        let mut on = count > 0;
                                        let mixed = count > 0 && count < paths.len();
                                        ui.horizontal(|ui| {
                                            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                            icon(ui, &mut self.sh, &[n.clone()], r, Color32::WHITE);
                                            let label = n.trim_start_matches("emblem-").replace('-', " ");
                                            if ui.add(egui::Checkbox::new(&mut on, label).indeterminate(mixed)).changed() {
                                                let (n, on) = (n.clone(), on);
                                                if let Err(err) = self.sh.marks.change(&paths, |m| {
                                                    m.emblems.retain(|x| *x != n);
                                                    if on {
                                                        m.emblems.push(n.clone());
                                                    }
                                                }) {
                                                    act = Some(Action::Toast(err));
                                                }
                                            }
                                        });
                                        if k % 2 == 1 {
                                            ui.end_row();
                                        }
                                    }
                                });
                            });
                        }
                        4 => {
                            // (the file replaced or changed since it was read: read again, so an
                            // old checksum never says it matches (#179))
                            if p.sums.as_ref().is_some_and(|s| s.got.lock().unwrap().is_some() && s.stale()) {
                                p.sums = None;
                            }
                            let s = p.sums.get_or_insert_with(|| crate::sums::start(paths[0].clone(), ui.ctx().clone())).clone();
                            let got = s.got.lock().unwrap().clone();
                            match got {
                                None => {
                                    let f = s.read.load(Ordering::Relaxed) as f32 / s.size.max(1) as f32;
                                    ui.label(egui::RichText::new(tr("Reading it…")).color(t.dim));
                                    ui.add(egui::ProgressBar::new(f).desired_width(360.0).show_percentage());
                                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                                }
                                Some(Err(err)) => {
                                    ui.label(egui::RichText::new(err).color(t.error));
                                }
                                Some(Ok(sums)) => {
                                    let hit = crate::sums::matches(&p.pasted, &sums);
                                    // (each one: its name and Copy, then the whole width for it: a grid's
                                    // column squeezes wrapped text to a few letters)
                                    for (k, name) in crate::sums::NAMES.iter().enumerate() {
                                        let lit = hit == Some(*name);
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(*name).color(if lit { t.accent } else { t.dim }));
                                            if ui.small_button(tr("Copy")).clicked() {
                                                ui.ctx().copy_text(sums[k].clone());
                                                act = Some(Action::Toast(trf("{} copied", &[&name])));
                                            }
                                        });
                                        ui.add(egui::Label::new(egui::RichText::new(&sums[k]).monospace().size(11.5).color(if lit { t.accent } else { t.text })).wrap_mode(egui::TextWrapMode::Wrap));
                                        ui.add_space(4.0);
                                    }
                                    ui.add_space(8.0);
                                    ui.add(egui::TextEdit::singleline(&mut p.pasted).hint_text(tr("Paste the checksum the download page gives, to compare")).desired_width(f32::INFINITY));
                                    if !p.pasted.trim().is_empty() {
                                        match hit {
                                            Some(name) => ui.label(egui::RichText::new(trf("✓ It matches: this is the file they made ({})", &[&name])).color(t.accent)),
                                            None => ui.label(egui::RichText::new(tr("✗ It matches none of them: the file is different (a broken or changed download), or that's another file's checksum")).color(t.error)),
                                        };
                                    }
                                }
                            }
                        }
                        3 => {
                            if p.tags.is_none() || p.tags_again {
                                match &p.tags_rx {
                                    None => {
                                        let (tx, rx) = std::sync::mpsc::channel();
                                        let (path, ctx) = (paths[0].clone(), ui.ctx().clone());
                                        std::thread::spawn(move || {
                                            let _ = tx.send(crate::tags::read(&path));
                                            ctx.request_repaint();
                                        });
                                        p.tags_rx = Some(rx);
                                    }
                                    Some(rx) => {
                                        if let Ok(r) = rx.try_recv() {
                                            p.tags_rx = None;
                                            p.tags_again = false;
                                            match &mut p.tags {
                                                Some(Ok(form)) => form.again(r),
                                                t => *t = Some(r.map(crate::tags::Form::new)),
                                            }
                                        }
                                    }
                                }
                            }
                            match p.tags.as_mut() {
                                Some(Ok(form)) => {
                                    egui::Grid::new("tags").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                                        for (k, (_, label)) in crate::tags::FIELDS.iter().enumerate() {
                                            ui.label(egui::RichText::new(tr(label)).color(t.dim));
                                            ui.add(egui::TextEdit::singleline(&mut form.values[k]).id(Id::unique(("props-tag", k))).desired_width(260.0));
                                            ui.end_row();
                                        }
                                    });
                                    for (k, (_, label)) in crate::tags::FIELDS.iter().enumerate() {
                                        if let Some(now) = form.clash[k].clone() {
                                            ui.horizontal_wrapped(|ui| {
                                                let said = if now.is_empty() { trf("{} is empty in the file now. Saving puts yours there.", &[&tr(label)]) } else { trf("{} is “{}” in the file now. Saving puts yours there.", &[&tr(label), &now]) };
                                                ui.label(egui::RichText::new(said).size(12.0).color(t.error));
                                                if ui.small_button(tr("Use the file's")).clicked() {
                                                    form.values[k] = now;
                                                    form.clash[k] = None;
                                                }
                                            });
                                        }
                                    }
                                    let mut retry = false;
                                    if let Some(err) = &form.unread {
                                        ui.label(egui::RichText::new(trf("The file changed, and its tags couldn't be read again: {}. What you typed is kept.", &[&err])).size(12.0).color(t.error));
                                        retry = ui.button(tr("Read them again")).clicked();
                                    }
                                    p.tags_again |= retry;
                                    let changes = form.changes();
                                    if ui.add_enabled(changes.iter().any(|c| c.is_some()), egui::Button::new(tr("Save the tags"))).clicked() {
                                        act = Some(Action::WriteTags(paths[0].clone(), changes, Some(form.sending())));
                                    }
                                }
                                Some(Err(err)) => {
                                    ui.label(egui::RichText::new(err.as_str()).color(t.error));
                                    if ui.button(tr("Read them again")).clicked() {
                                        p.tags = None;
                                    }
                                }
                                None => {
                                    ui.label(egui::RichText::new(tr("Reading the tags…")).color(t.dim));
                                }
                            }
                        }
                        _ => {
                            let total = p.size.load(Ordering::Relaxed);
                            let counted = p.done.load(Ordering::Relaxed);
                            let mut rows: Vec<(&str, String)> = Vec::new();
                            if let [one] = e.as_slice() {
                                rows.push((tr("Type"), if one.is_dir { tr("Folder").into() } else { mime::db().describe(&one.mime, &one.name) }));
                                rows.push((tr("In"), one.origin.as_ref().and_then(|o| o.parent()).or(one.path.parent()).map(util::tilde).unwrap_or_default()));
                                if one.link {
                                    rows.push((tr("Link to"), std::fs::read_link(&one.path).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()));
                                }
                                rows.push((if one.origin.is_some() { tr("Deleted") } else { tr("Modified") }, util::time_text(one.mtime)));
                                if let Ok(m) = std::fs::metadata(&one.path) {
                                    if let Ok(a) = m.accessed() {
                                        let secs = a.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                                        rows.push((tr("Opened"), util::time_text(secs)));
                                    }
                                }
                                if let Some(d) = p.taken.get().copied().flatten() {
                                    rows.push((tr("Taken"), crate::exif::format(d, "%Y-%m-%d %H:%M")));
                                }
                                if let Some(st) = one.path.parent().and_then(|d| self.sh.repos.state(d, &one.path)) {
                                    rows.push((tr("Git"), st.says().to_string()));
                                }
                            }
                            rows.push((tr("Size"), if counted { trf("{} ({} bytes)", &[&(util::size_text(total)), &total]) } else { tr("Counting…").into() }));
                            egui::Grid::new("props").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                                for (k, v) in rows {
                                    ui.label(egui::RichText::new(k).color(t.dim));
                                    ui.add(egui::Label::new(v).wrap());
                                    ui.end_row();
                                }
                            });
                            // (an icon of its own)
                            if let [one] = e.as_slice() {
                                if one.origin.is_none() {
                                    let own = self.sh.marks.get(&one.path).and_then(|m| m.icon.clone());
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                                        let names = entry_icons(&self.sh, one);
                                        icon(ui, &mut self.sh, &names, r, Color32::WHITE);
                                        if ui.button(if p.picking.is_some() { tr("Done") } else { tr("Change the icon…") }).clicked() {
                                            p.picking = if p.picking.is_some() { None } else { Some(String::new()) };
                                        }
                                        if own.is_some() && ui.button(tr("Back to the usual one")).clicked() {
                                            if let Err(err) = self.sh.marks.change(&paths, |m| m.icon = None) {
                                                act = Some(Action::Toast(err));
                                            }
                                        }
                                    });
                                    if let Some(f) = p.picking.as_mut() {
                                        ui.add(egui::TextEdit::singleline(f).hint_text(tr("Find an icon, or a picture's full path")).desired_width(f32::INFINITY));
                                        let word = f.trim().to_lowercase();
                                        if word.starts_with('/') {
                                            // (the path as typed: lowered, Pictures/Logo.png wasn't found (#376));
                                            // one that can't be shown said so before it is used (#377)
                                            let usable = crate::icons::usable_picture(Path::new(f.trim()));
                                            let ok = usable.is_ok();
                                            if let Err(e) = &usable {
                                                if Path::new(f.trim()).exists() {
                                                    ui.label(egui::RichText::new(e).size(12.0).color(t.error));
                                                }
                                            }
                                            if ui.add_enabled(ok, egui::Button::new(tr("Use this picture"))).clicked() {
                                                let w = f.trim().to_string();
                                                self.sh.icons.forget_picture(&w);
                                                if let Err(err) = self.sh.marks.change(&paths, |m| m.icon = Some(w.clone())) {
                                                    act = Some(Action::Toast(err));
                                                }
                                            }
                                        } else {
                                            let all = self.sh.icons.all_names();
                                            let fit: Vec<&String> = all.iter().filter(|n| word.is_empty() || n.contains(&word)).take(96).collect();
                                            egui::ScrollArea::vertical().max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    for n in fit {
                                                        let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                                                        if resp.hovered() {
                                                            ui.painter().rect_filled(r, t.small(6.0), alpha(t.accent, 0.18));
                                                        }
                                                        icon(ui, &mut self.sh, &[n.clone()], r.shrink(5.0), Color32::WHITE);
                                                        if resp.on_hover_text(n.as_str()).clicked() {
                                                            let n = n.clone();
                                                            if let Err(err) = self.sh.marks.change(&paths, |m| m.icon = Some(n.clone())) {
                                                                act = Some(Action::Toast(err));
                                                            }
                                                        }
                                                    }
                                                });
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    });
                    if ui.button(tr("Close")).clicked() || (enter && p.tab != 3 && p.picking.is_none()) {
                        answer = Some(None);
                    }
                }
                Dialog::Copies { dir, hunt, ticked, ticked_once } => {
                    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string());
                    ui.label(egui::RichText::new(trf("Copies in “{}”", &[&name])).size(15.0));
                    let got = hunt.got.lock().unwrap().clone();
                    match got {
                        None => {
                            let doing = hunt.doing.lock().unwrap().clone();
                            ui.horizontal(|ui| {
                                spinner_here(ui, 14.0, t.dim);
                                ui.label(egui::RichText::new(trf("{}… ({} files)", &[&doing, &(hunt.seen.load(Ordering::Relaxed))])).color(t.dim));
                            });
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                            if ui.button(tr("Stop")).clicked() {
                                answer = Some(None);
                            }
                        }
                        Some(Err(e)) => {
                            ui.label(egui::RichText::new(e).color(t.error));
                            if ui.button(tr("Close")).clicked() {
                                answer = Some(None);
                            }
                        }
                        Some(Ok(groups)) if groups.is_empty() => {
                            let missed = hunt.missed.load(Ordering::Relaxed);
                            // (some couldn't be read: not said to be all different (#91))
                            ui.label(egui::RichText::new(if missed == 0 { trf("No copies: every one of its {} files is different", &[&(hunt.seen.load(Ordering::Relaxed))]) } else { trf(if missed == 1 { "No copies among the files that could be read; {} file or folder couldn't be, so it wasn't compared" } else { "No copies among the files that could be read; {} files or folders couldn't be, so they weren't compared" }, &[&missed]) }).color(t.dim));
                            if ui.button(tr("Close")).clicked() || enter {
                                answer = Some(None);
                            }
                        }
                        Some(Ok(groups)) => {
                            // (at first every copy but the oldest is ticked: only in the groups shown, so
                            // nothing unseen goes (#89))
                            if !std::mem::replace(ticked_once, true) {
                                for g in groups.iter().take(400) {
                                    ticked.extend(g.files.iter().skip(1).cloned());
                                }
                            }
                            let frees: u64 = groups.iter().map(|g| g.size * g.files.iter().filter(|f| ticked.contains(*f)).count() as u64).sum();
                            ui.label(egui::RichText::new(if groups.len() == 1 { tr("A file is here more than once. The ticked copies go to the trash; the first of it is kept.").to_string() } else { trf("{} files are here more than once. The ticked copies go to the trash; the first of each is kept.", &[&(groups.len())]) }).size(12.0).color(t.dim));
                            let missed = hunt.missed.load(Ordering::Relaxed);
                            if missed > 0 {
                                ui.label(egui::RichText::new(trf(if missed == 1 { "{} file or folder couldn't be read, so there may be more copies" } else { "{} files or folders couldn't be read, so there may be more copies" }, &[&missed])).size(12.0).color(t.error));
                            }
                            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                                for (gi, g) in groups.iter().take(400).enumerate() {
                                    if gi > 0 {
                                        ui.add_space(6.0);
                                    }
                                    ui.label(egui::RichText::new(trf("{} copies · {} each", &[&(g.files.len()), &(util::size_text(g.size))])).size(12.0).color(t.accent));
                                    for f in &g.files {
                                        let rel = f.strip_prefix(&*dir).unwrap_or(f).to_string_lossy().into_owned();
                                        let mut on = ticked.contains(f);
                                        if ui.checkbox(&mut on, rel).changed() {
                                            if on {
                                                ticked.insert(f.clone());
                                            } else {
                                                ticked.remove(f);
                                            }
                                        }
                                    }
                                    // (all of one ticked would leave none: said, not stopped)
                                    if g.files.iter().all(|f| ticked.contains(f)) {
                                        ui.label(egui::RichText::new(tr("Every copy is ticked: none of this one would be left")).size(11.5).color(t.error));
                                    }
                                }
                                if groups.len() > 400 {
                                    ui.label(egui::RichText::new(trf("and {} more (the biggest are shown)", &[&(groups.len() - 400)])).color(t.dim));
                                }
                            });
                            ui.horizontal(|ui| {
                                let n = ticked.len();
                                // (its size, not "frees": moved to the trash it still takes that room until the trash is emptied (#94))
                                if ui.add_enabled(n > 0, egui::Button::new(trf("Move {} to the trash ({})", &[&n, &(util::size_text(frees))]))).on_hover_text(tr("The room comes back once the trash is emptied")).clicked() {
                                    act = Some(Action::TrashCopies(groups.iter().filter(|g| g.files.iter().any(|f| ticked.contains(f))).map(|g| (g.files.clone(), g.files.iter().filter(|f| ticked.contains(*f)).cloned().collect())).collect()));
                                    answer = Some(None);
                                }
                                if ui.button(tr("Close")).clicked() {
                                    answer = Some(None);
                                }
                            });
                        }
                    }
                }
                Dialog::Fills { pane, dir, survey, into } => {
                    let got = survey.got.lock().unwrap().clone();
                    match got {
                        None => {
                            ui.label(egui::RichText::new(trf("What fills “{}”", &[&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string())])).size(15.0));
                            ui.horizontal(|ui| {
                                spinner_here(ui, 14.0, t.dim);
                                ui.label(egui::RichText::new(trf("Measuring… ({} things)", &[&(survey.seen.load(Ordering::Relaxed))])).color(t.dim));
                            });
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                            if ui.button(tr("Stop")).clicked() {
                                answer = Some(None);
                            }
                        }
                        Some(root) => {
                            // (the folder gone into, and the way there)
                            let mut node = &root;
                            let mut here = dir.clone();
                            let mut trail = vec![(root.name.clone(), 0usize)];
                            for (depth, k) in into.iter().enumerate() {
                                match node.kids.get(*k) {
                                    Some(n) if n.dir => {
                                        node = n;
                                        here.push(&n.own);
                                        trail.push((n.name.clone(), depth + 1));
                                    }
                                    _ => break,
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                for (i, (n, depth)) in trail.iter().enumerate() {
                                    if i > 0 {
                                        ui.label(egui::RichText::new("›").color(t.dim));
                                    }
                                    let last = i + 1 == trail.len();
                                    if ui.add_enabled(!last, egui::Button::new(egui::RichText::new(n.as_str()).size(if last { 15.0 } else { 13.0 })).frame(false)).clicked() {
                                        into.truncate(*depth);
                                    }
                                }
                                ui.label(egui::RichText::new(format!("{}{}", if node.unread > 0 { "> " } else { "" }, util::size_text(node.size))).color(t.dim));
                            });
                            // (some of it couldn't be read: not shown as the whole (#849))
                            if node.unread > 0 {
                                ui.label(egui::RichText::new(if node.unread == 1 { tr("1 thing in here couldn't be read, so this is only a part of it: the sizes marked > are at least that, and the percentages are of what could be read").to_string() } else { trf("{} things in here couldn't be read, so this is only a part of it: the sizes marked > are at least that, and the percentages are of what could be read", &[&crate::pace::count_text(node.unread)]) }).size(12.0).color(t.error));
                            }
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 400.0), Sense::hover());
                            let kids: Vec<&crate::tidy::Node> = node.kids.iter().filter(|k| k.size > 0).collect();
                            let boxes = crate::tidy::squares(&kids.iter().map(|k| k.size as f64).collect::<Vec<_>>(), r);
                            let mut went = None;
                            for (k, (kid, b)) in kids.iter().zip(boxes).enumerate() {
                                if b.width() < 1.0 || b.height() < 1.0 {
                                    continue;
                                }
                                let inner = b.shrink(1.0);
                                let kind = if kid.dir { None } else { Some(mime::kind_of(mime::db().of_name(&kid.name))) };
                                let base = match kind {
                                    None => t.accent,
                                    Some(Kind::Video) => Color32::from_rgb(229, 115, 127),
                                    Some(Kind::Audio) => Color32::from_rgb(199, 146, 234),
                                    Some(Kind::Image) => Color32::from_rgb(139, 212, 156),
                                    Some(Kind::Archive) => Color32::from_rgb(240, 184, 102),
                                    Some(Kind::Document | Kind::Text) => Color32::from_rgb(130, 170, 255),
                                    _ => t.dim,
                                };
                                let resp = ui.interact(inner, Id::unique(("fills", k, into.len())), Sense::click());
                                let size = format!("{}{}", if kid.unread > 0 { "> " } else { "" }, util::size_text(kid.size));
                                let fill = mix(t.panel, base, if resp.hovered() { 0.75 } else if kid.rest { 0.25 } else { 0.55 });
                                ui.painter().rect_filled(inner, t.small(3.0), fill);
                                if inner.width() > 54.0 && inner.height() > 30.0 {
                                    let ink = if t.dark { Color32::from_rgb(20, 20, 24) } else { Color32::from_rgb(20, 20, 24) };
                                    line(ui, inner.left_top() + vec2(6.0, 11.0), &kid.name, 12.0, ink, inner.width() - 10.0, Align2::LEFT_CENTER);
                                    line(ui, inner.left_top() + vec2(6.0, 26.0), &size, 11.0, ink.gamma_multiply(0.75), inner.width() - 10.0, Align2::LEFT_CENTER);
                                }
                                let share = kid.size as f64 / node.size.max(1) as f64 * 100.0;
                                let tip = format!("{}\n{} · {:.1} %{}", kid.name, size, share, if kid.dir { format!("\n{}", tr("A click goes into it")) } else { String::new() });
                                let resp = resp.on_hover_text(tip);
                                if resp.clicked() && kid.dir && !kid.kids.is_empty() {
                                    went = Some(node.kids.iter().position(|x| std::ptr::eq(x, *kid)).unwrap_or(k));
                                }
                            }
                            if let Some(k) = went {
                                into.push(k);
                            }
                            ui.horizontal(|ui| {
                                for (name, c) in [(tr("Folders"), t.accent), (tr("Videos"), Color32::from_rgb(229, 115, 127)), (tr("Music"), Color32::from_rgb(199, 146, 234)), (tr("Pictures"), Color32::from_rgb(139, 212, 156)), (tr("Archives"), Color32::from_rgb(240, 184, 102)), (tr("Documents"), Color32::from_rgb(130, 170, 255))] {
                                    let (b, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                    ui.painter().rect_filled(b, t.small(2.0), mix(t.panel, c, 0.55));
                                    ui.label(egui::RichText::new(name).size(11.5).color(t.dim));
                                }
                            });
                            ui.horizontal(|ui| {
                                if !into.is_empty() && ui.button(tr("Back up")).clicked() {
                                    into.pop();
                                }
                                if ui.button(tr("Open this folder")).clicked() {
                                    act = Some(Action::Go(*pane, Place::Dir(here.clone())));
                                    answer = Some(None);
                                }
                                if ui.button(tr("Close")).clicked() {
                                    answer = Some(None);
                                }
                            });
                        }
                    }
                }
                Dialog::Compress { paths, dest, bytes, kinds, turns, want, mb } => {
                    use crate::smaller::{FIT, HEIGHTS, SIZES, mb_of, mb_text};
                    let one = paths.len() == 1;
                    ui.label(egui::RichText::new(if one { trf("Compress “{}”", &[&paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()]) } else { trf("Compress {} files", &[&paths.len()]) }).size(15.0));
                    let mut about: Vec<String> = Vec::new();
                    if !one {
                        about.extend([Kind::Video, Kind::Audio, Kind::Image].into_iter().zip(*kinds).filter(|(_, n)| *n > 0).map(|(k, n)| kind_words(k, n)));
                    }
                    about.push(util::size_text(*bytes));
                    ui.label(egui::RichText::new(about.join("  ·  ")).size(12.0).color(t.dim));
                    ui.add_space(2.0);
                    if let Some(k) = segments(ui, &t, Id::unique("compress-level"), &[tr("Light"), tr("Balanced"), tr("Small"), tr("Fit a size")], want.level as usize) {
                        want.level = k as u8;
                    }
                    ui.label(egui::RichText::new(match want.level {
                        0 => tr("Hard to tell from the original."),
                        1 => tr("Much smaller, and still looks and sounds good."),
                        2 => tr("As small as is sensible: softer to look at, videos at most 720p."),
                        _ => tr("Each file as good as it can be at that size"),
                    }).size(12.0).color(t.dim));
                    if want.level == FIT {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tr("Each file under")).color(t.dim));
                            ui.add(egui::TextEdit::singleline(mb).desired_width(64.0));
                            ui.label(egui::RichText::new("MB").color(t.dim)); // (not words)
                            ui.add_space(6.0);
                            for m in SIZES {
                                if ui.selectable_label(mb_of(mb) == Some(m), mb_text(m)).clicked() {
                                    *mb = mb_text(m);
                                }
                            }
                        });
                    }
                    if kinds[0] > 0 {
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(tr("Video size")).color(t.dim));
                        let at = HEIGHTS.iter().position(|h| *h == want.height).unwrap_or(0);
                        if let Some(k) = segments(ui, &t, Id::unique("compress-height"), &[tr("Automatic"), "1080p", "720p", "480p"], at) {
                            want.height = HEIGHTS[k];
                        }
                    }
                    ui.add_space(2.0);
                    ui.checkbox(&mut want.replace, if one { tr("Replace the original (it goes to the trash)") } else { tr("Replace the originals (they go to the trash)") });
                    if !turns.is_empty() {
                        ui.label(egui::RichText::new(trf("Changes kind, to be small: {}", &[&turns.join(", ")])).size(12.0).color(t.dim));
                    }
                    let size = mb_of(mb);
                    let ok = want.level != FIT || size.is_some();
                    if !ok {
                        ui.label(egui::RichText::new(tr("A size in MB, like 10 or 9.5")).size(12.0).color(t.error));
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ok, egui::Button::new(egui::RichText::new(tr("Compress")).strong())).clicked() || (ok && enter) {
                            want.mb = size.unwrap_or(want.mb);
                            act = Some(Action::Compress(paths.clone(), *want, dest.clone()));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Trim { path, target, from, to, len, measuring } => {
                    if let Some(Ok(got)) = measuring.as_ref().map(|r| r.try_recv()) {
                        *len = got;
                        *measuring = None;
                        if let Some(l) = got {
                            if to.is_empty() {
                                *to = crate::app::clock(l);
                            }
                        }
                    }
                    ui.label(egui::RichText::new(trf("Trim “{}”", &[&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()])).size(15.0));
                    let how_long = match (*len, measuring.is_some()) {
                        (Some(l), _) => trf("It's {} long.", &[&(crate::app::clock(l))]),
                        (None, true) => tr("Measuring how long it is…").into(),
                        // (not "0:00 long": it couldn't be read (#523))
                        (None, false) => tr("How long it is couldn't be read: an empty To is the end.").into(),
                    };
                    ui.label(egui::RichText::new(format!("{how_long} {}", tr("The part from one time to the other is kept, as a copy beside it."))).size(12.0).color(t.dim));
                    let len_or = len.unwrap_or(0.0);
                    let to_end = to.trim().is_empty() && len.is_none();
                    egui::Grid::new("trim").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(egui::RichText::new(tr("From")).color(t.dim));
                        ui.add(egui::TextEdit::singleline(from).hint_text("0:00").desired_width(120.0));
                        ui.end_row();
                        ui.label(egui::RichText::new(tr("To")).color(t.dim));
                        ui.add(egui::TextEdit::singleline(to).hint_text(len.map(crate::app::clock).unwrap_or_else(|| tr("the end").into())).desired_width(120.0));
                        ui.end_row();
                    });
                    let (a, b) = (crate::app::unclock(from), if to_end { Some(f64::INFINITY) } else { crate::app::unclock(to) });
                    let why = match (a, b) {
                        _ if measuring.is_some() => Some(""),
                        (None, _) | (_, None) => Some(tr("Times like 1:05 or 65.5")),
                        (Some(a), Some(b)) if b <= a => Some(tr("The end has to come after the start")),
                        (Some(a), _) if len_or > 0.0 && a >= len_or => Some(tr("That start is past the end of it")),
                        _ => None,
                    };
                    if let Some(w) = why.filter(|w| !w.is_empty()) {
                        ui.label(egui::RichText::new(w).size(12.0).color(t.error));
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(why.is_none(), egui::Button::new(tr("Trim"))).clicked() || (why.is_none() && enter) {
                            let (a, b) = (a.unwrap_or(0.0), b.unwrap_or(0.0));
                            // (the end as shown, untouched: the exact length, not its rounding (#521))
                            let b = match *len {
                                Some(l) if to.trim() == crate::app::clock(l) => l,
                                Some(l) => b.min(l),
                                None => b,
                            };
                            let mut tg = target.clone();
                            tg.how = How::Trim(a, b);
                            act = Some(Action::Convert(vec![path.clone()], tg, path.parent().map(Path::to_path_buf).unwrap_or_default()));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::PastePicture { dest, img, tex, name, webp, fresh } => {
                    ui.label(egui::RichText::new(tr("Save the picture from the clipboard")).size(15.0));
                    // (the picture on checks, so see-through parts show as such)
                    let size = tex.size_vec2();
                    let k = (ui.available_width() / size.x).min(260.0 / size.y).min(1.0);
                    let (r, _) = ui.allocate_exact_size(size * k, Sense::hover());
                    let cell = 10.0;
                    let painter = ui.painter().with_clip_rect(r);
                    for yi in 0..=(r.height() / cell) as i32 {
                        for xi in 0..=(r.width() / cell) as i32 {
                            let c = if (xi + yi) % 2 == 0 { Color32::from_gray(200) } else { Color32::from_gray(240) };
                            painter.rect_filled(Rect::from_min_size(r.min + vec2(xi as f32 * cell, yi as f32 * cell), vec2(cell, cell)), 0.0, c);
                        }
                    }
                    painter.image(tex.id(), r, UV, Color32::WHITE);
                    let see_through = img.pixels().any(|p| p.0[3] < 255);
                    ui.label(egui::RichText::new(trf(if see_through { "{} × {} pixels, with see-through parts (kept)" } else { "{} × {} pixels" }, &[&(img.width()), &(img.height())])).size(12.0).color(t.dim));
                    ui.add_space(4.0);
                    let ext = if *webp { "webp" } else { "png" };
                    ui.horizontal(|ui| {
                        let f = ui.add(egui::TextEdit::singleline(name).hint_text(tr("A name for it")).desired_width(ui.available_width() - 60.0));
                        if std::mem::take(fresh) {
                            f.request_focus();
                        }
                        ui.label(format!(".{ext}"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("Save as"));
                        ui.selectable_value(webp, false, "PNG");
                        ui.selectable_value(webp, true, "WebP");
                        ui.label(egui::RichText::new(tr("both lossless")).size(12.0).color(t.dim));
                    });
                    let trimmed = name.trim();
                    let file = format!("{trimmed}.{ext}");
                    let bad = trimmed.is_empty() || trimmed.contains('/') || trimmed == "." || trimmed == "..";
                    let taken = !bad && std::fs::symlink_metadata(dest.join(&file)).is_ok();
                    if taken {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(trf("“{}” is here already", &[&file])).color(t.error));
                            if ui.button(tr("Use a free name")).clicked() {
                                if let Some(stem) = util::unique(dest, &file).file_stem() {
                                    *name = stem.to_string_lossy().into_owned();
                                }
                            }
                        });
                    } else if trimmed.contains('/') {
                        ui.label(egui::RichText::new(tr("A name can't have a / in it")).color(t.error));
                    }
                    ui.label(egui::RichText::new(trf("Into {}", &[&(util::tilde(dest))])).size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        let ok = !bad && !taken;
                        if ui.add_enabled(ok, egui::Button::new(egui::RichText::new(tr("Save")).strong())).clicked() || (ok && enter) {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::SaveSearch { id, name, fresh } => {
                    ui.label(egui::RichText::new(tr("Keep this search")).size(15.0));
                    ui.label(egui::RichText::new(tr("It goes in the side bar under Searches: a click runs it again.")).size(12.0).color(t.dim));
                    let f = ui.add(egui::TextEdit::singleline(name).hint_text(tr("A name for it")).desired_width(f32::INFINITY));
                    if std::mem::take(fresh) {
                        f.request_focus();
                    }
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new(tr("Keep"))).clicked() || (ok && enter) {
                            act = Some(Action::SaveSearch(*id, name.clone()));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::SelectPattern { id, pattern, case, fresh } => {
                    ui.label(egui::RichText::new(tr("Select by pattern")).size(15.0));
                    let f = ui.add(egui::TextEdit::singleline(pattern).hint_text(tr("*.jpg   or   report*;*.pdf")).desired_width(f32::INFINITY));
                    if std::mem::take(fresh) {
                        f.request_focus();
                    }
                    ui.checkbox(case, tr("Only with the same capitals"));
                    ui.label(egui::RichText::new(tr("* is anything, ? one letter, [abc] one of those; ; between more than one. A word alone selects the names with it in them.")).size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        let ok = !pattern.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new(tr("Select"))).clicked() || (ok && enter) {
                            act = Some(Action::SelectPattern(*id, pattern.clone(), *case));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::GitCommit { root, message, all, since } => {
                    ui.label(egui::RichText::new(trf("Commit in {}", &[&root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()])).size(15.0));
                    // (what this commit takes: every changed file in the repo, or only the added
                    // ones; read from the repo's top (#258, #259))
                    let read = self.sh.repos.read_since(root, *since);
                    let met = self.sh.repos.of(root).map_or(0, |r| r.files.iter().filter(|f| f.1 == crate::git::State::Conflict).count());
                    let mut names: Vec<String> = self.sh.repos.of(root).map(|r| r.files.iter().filter(|f| *all || f.2).map(|(p, st, _)| format!("{}  {}", st.letter(), p.strip_prefix(&r.root).unwrap_or(p).to_string_lossy())).collect()).unwrap_or_default();
                    names.sort();
                    if !read {
                        ui.label(egui::RichText::new(tr("Reading what changed…")).color(t.dim));
                    } else if names.is_empty() {
                        ui.label(egui::RichText::new(if *all { tr("Nothing has changed") } else { tr("Nothing is added yet") }).color(t.dim));
                    } else {
                        list(ui, &names);
                    }
                    if read && met > 0 {
                        ui.add(egui::Label::new(egui::RichText::new(if met == 1 { tr("One file is in conflict (marked !). Settle it in an editor, then right-click it → Git → Add to the next commit.").to_string() } else { trf("{} files are in conflict (marked !). Settle each one in an editor, then right-click it → Git → Add to the next commit.", &[&met]) }).color(t.error)).wrap());
                    }
                    let f = ui.add(egui::TextEdit::multiline(message).hint_text(tr("What changed")).desired_rows(3).desired_width(f32::INFINITY));
                    if message.is_empty() && !f.has_focus() {
                        f.request_focus();
                    }
                    ui.checkbox(all, tr("Every changed file (not only the ones added)"));
                    ui.horizontal(|ui| {
                        let ok = !message.trim().is_empty() && read && !names.is_empty() && met == 0;
                        if ui.add_enabled(ok, egui::Button::new(tr("Commit"))).clicked() {
                            act = Some(Action::Git(root.clone(), crate::git::Cmd::Commit { message: message.trim().to_string(), all: *all }));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::GitRestore { paths, .. } => {
                    ui.label(egui::RichText::new(tr("Take the changes back?")).size(15.0));
                    list(ui, &paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect::<Vec<_>>());
                    ui.label(egui::RichText::new(tr("They go back to how they were at the last commit. What was changed since is lost (new files are left alone; a renamed one has its old name back, and the new one stays beside it).")).color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Take them back")) {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Share { share, shared, error, busy } => {
                    ui.label(egui::RichText::new(if *shared { tr("Shared on the network") } else { tr("Share this folder on the network") }).size(15.0));
                    ui.label(egui::RichText::new(util::tilde(&share.path)).color(t.dim));
                    let missing = crate::share::missing();
                    if let Some(m) = &missing {
                        ui.label(egui::RichText::new(m.as_str()).color(t.error));
                    }
                    ui.add_enabled_ui(missing.is_none(), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tr("Name")).color(t.dim));
                            ui.add_enabled(!*shared, egui::TextEdit::singleline(&mut share.name).desired_width(f32::INFINITY));
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tr("About it")).color(t.dim));
                            ui.add(egui::TextEdit::singleline(&mut share.comment).hint_text(tr("seen beside the name")).desired_width(f32::INFINITY));
                        });
                        ui.checkbox(&mut share.writable, tr("Others can change what is in it"));
                        ui.checkbox(&mut share.guests, tr("Without an account (guests)"));
                    });
                    // (the name as Samba takes it, said before: it was changed without a word (#741))
                    let clean = crate::share::clean_name(&share.name);
                    if !*shared && !clean.is_empty() && clean != share.name.trim() {
                        ui.label(egui::RichText::new(trf("It will be called “{}”: letters, digits, spaces, - and _ only, 80 at most.", &[&clean])).size(12.0).color(t.dim));
                    }
                    ui.label(egui::RichText::new(trf("Windows, Macs and other file managers find it as {}.", &[&format!("smb://{}/{}", util::hostname(), if clean.is_empty() { tr("name") } else { clean.as_str() })])).size(12.0).color(t.dim));
                    if let Some(e) = error {
                        ui.label(egui::RichText::new(e.as_str()).color(t.error));
                    }
                    ui.horizontal(|ui| {
                        let ok = missing.is_none() && !clean.is_empty() && !*busy;
                        if *busy {
                            loading(ui);
                        }
                        if ui.add_enabled(ok, egui::Button::new(if *shared { tr("Save") } else { tr("Share it") })).clicked() {
                            act = Some(Action::Share(share.clone()));
                        }
                        if *shared && !*busy && danger(ui, tr("Stop sharing")) {
                            act = Some(Action::Unshare(share.name.clone()));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Nearby { rx, found, error } => {
                    ui.label(egui::RichText::new(tr("On the network")).size(15.0));
                    if let Some(m) = crate::lan::missing() {
                        ui.label(egui::RichText::new(m).color(t.error));
                    } else if rx.is_some() {
                        ui.horizontal(|ui| {
                            loading(ui);
                            ui.label(egui::RichText::new(tr("Looking…")).color(t.dim));
                        });
                    } else if let Some(e) = error {
                        ui.label(egui::RichText::new(e.as_str()).color(t.error));
                    } else if found.is_empty() {
                        ui.label(egui::RichText::new(tr("Nothing shares files here (or it doesn't say so).")).color(t.dim));
                    }
                    egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
                        for f in found.iter() {
                            // (a port that isn't the usual one said: two on one computer told apart (#732))
                            let port = f.odd_port().map(|p| trf(", port {}", &[&p])).unwrap_or_default();
                            let resp = ui.add(egui::Button::new(format!("{}\n{} · {}{port}", f.name, f.kind(), f.host.trim_end_matches('.'))).frame(false).min_size(vec2(ui.available_width(), 34.0)));
                            if resp.clicked() {
                                act = Some(Action::ConnectAsk(f.url()));
                                answer = Some(None);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if rx.is_none() && ui.button(tr("Look again")).clicked() {
                            act = Some(Action::NearbyAsk);
                        }
                        if ui.button(tr("Close")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Import { from, to, n, other, more, counting } => {
                    ui.label(egui::RichText::new(tr("A camera or phone is plugged in")).size(15.0));
                    if let Some(Ok((a, b, c))) = counting.as_ref().map(|c| c.rx.try_recv()) {
                        (*n, *other, *more) = (a, b, c);
                        *counting = None;
                    }
                    if counting.is_some() {
                        ui.label(tr("Counting its photos and videos…"));
                    } else {
                        ui.label(if *n == 1 && !*more { tr("It has 1 photo or video.").to_string() } else { trf(if *more { "It has at least {} photos and videos." } else { "It has {} photos and videos." }, &[n]) });
                    }
                    if *other > 0 {
                        ui.label(egui::RichText::new(trf(match (*more, *other == 1) {
                            (true, _) => "Its folder also has at least {} other files: they are copied too.",
                            (false, true) => "Its folder also has {} other file: it is copied too.",
                            (false, false) => "Its folder also has {} other files: they are copied too.",
                        }, &[other])).size(12.0).color(t.dim));
                    }
                    ui.label(egui::RichText::new(tr("Copy them into")).color(t.dim));
                    let mut text = util::tilde(to);
                    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).changed() {
                        *to = util::expand(&text);
                    }
                    ui.label(egui::RichText::new(trf("From {}. Nothing is taken off it.", &[&(util::tilde(from))])).size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        let n = *n + *other;
                        if ui.add_enabled(n > 0, egui::Button::new(tr("Copy them"))).clicked() || (n > 0 && enter) {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button(tr("Just show them")).clicked() {
                            act = Some(Action::NewTab(Place::Dir(from.clone())));
                            answer = Some(None);
                        }
                        if ui.button(tr("Not now")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Autorun { program } => {
                    ui.label(egui::RichText::new(tr("This drive has a program of its own")).size(15.0));
                    ui.label(egui::RichText::new(util::tilde(program)).color(t.dim));
                    ui.label(tr("It starts when you say so, with everything you can do. Only run it when you know where the drive is from."));
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Run it")) {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Don't")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::OpenWith { paths, mime, filter, always, none } => {
                    ui.label(egui::RichText::new(tr("Open with")).size(15.0));
                    if *none {
                        ui.label(egui::RichText::new(tr("No app opens this kind of file yet. Pick one:")).size(12.5).color(self.sh.theme.dim));
                    }
                    let field = ui.add(egui::TextEdit::singleline(filter).hint_text(tr("Find an app")).desired_width(f32::INFINITY));
                    if !field.has_focus() && filter.is_empty() {
                        field.request_focus();
                    }
                    let f = filter.to_lowercase();
                    let mut chosen: Option<&'static open::App> = None;
                    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                        // (the apps made for this kind of file come first)
                        let fit = open::apps_for(mime);
                        let rest = open::apps().iter().copied().filter(|a| a.shown && !fit.iter().any(|x| x.id == a.id));
                        let mut split = fit.len();
                        for a in fit.iter().copied().chain(rest).filter(|a| f.is_empty() || a.name.to_lowercase().contains(&f)) {
                            if split == 0 && f.is_empty() && !fit.is_empty() {
                                ui.separator();
                            }
                            split = split.wrapping_sub(1);
                            if ui.add(egui::Button::new(&a.name).frame(false).min_size(vec2(ui.available_width(), 24.0)).right_text("")).clicked() {
                                chosen = Some(a);
                            }
                        }
                    });
                    if !mime.is_empty() {
                        ui.checkbox(always, trf("Always for {}", &[&(open::said(mime, paths))]));
                    }
                    if let Some(a) = chosen {
                        act = Some(if *always && !mime.is_empty() { Action::OpenWithAlways(a.id.clone(), paths.clone(), mime.clone()) } else { Action::OpenWith(a.id.clone(), paths.clone()) });
                        answer = Some(None);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        answer = Some(None);
                    }
                }
                Dialog::About => {
                    ui.label(egui::RichText::new(trf("Strata {}", &[&(env!("CARGO_PKG_VERSION"))])).size(16.0));
                    ui.label(tr("A small file manager that wears your desktop's colours and icons, and converts files into other formats."));
                    let tl = convert::tools();
                    let have = |b: bool, n: &str| format!("{} {n}", if b { "✓" } else { "–" });
                    ui.label(egui::RichText::new(trf("Converters here:  {}   {}   {}   {}   {}   {}", &[&(have(tl.ffmpeg, "ffmpeg")), &(have(tl.magick.is_some(), "ImageMagick")), &(have(tl.sevenz.is_some(), "7z")), &(have(crate::rar::here(), "rar")), &(have(tl.office.is_some(), "LibreOffice")), &(have(tl.pandoc, "pandoc"))])).color(t.dim).size(12.0));
                    ui.label(egui::RichText::new(trf("Colours: {}   ·   Icons: {}", &[&t.from, &self.sh.icons.theme])).color(t.dim).size(12.0));
                    ui.label(egui::RichText::new(trf("Your own converters: {}", &[&"~/.config/strata/converters.json"])).color(t.dim).size(12.0));
                    if ui.button(tr("Close")).clicked() || enter {
                        answer = Some(None);
                    }
                }
                Dialog::Rar => {
                    ui.label(egui::RichText::new(tr("RAR archives")).size(15.0));
                    if crate::rar::here() {
                        ui.label(tr("The rar program is here now: RAR is ready in the Compress to menu."));
                        if ui.button(tr("Close")).clicked() || enter {
                            answer = Some(None);
                        }
                    } else {
                        ui.label(tr("RAR belongs to RARLAB, and only their own program, rar, can make these archives. It isn't free software, so it doesn't come with the system. WinRAR and Wine aren't needed."));
                        let get = crate::rar::get();
                        ui.label(&get.say);
                        if let Some(c) = &get.command {
                            egui::Frame::new().fill(alpha(t.text, 0.07)).corner_radius(t.corner(28.0).round() as u8).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(egui::RichText::new(c).monospace().size(12.5)).selectable(true));
                            });
                        }
                        ui.label(egui::RichText::new(tr("To open .rar files, 7-Zip or unrar is enough. Between your own computers, 7z packs about as tight.")).size(12.0).color(t.dim));
                        ui.horizontal_wrapped(|ui| {
                            if let Some(c) = &get.command {
                                if ui.button(tr("Open in a terminal…")).on_hover_text(tr("It shows the command there: nothing runs until you press Enter")).clicked() {
                                    act = Some(Action::RarGet(c.clone()));
                                }
                                if ui.button(tr("Copy the command")).clicked() {
                                    act = Some(Action::CopyText(c.clone(), tr("The command is copied").to_string()));
                                }
                            }
                            if ui.button(tr("Close")).clicked() || enter {
                                answer = Some(None);
                            }
                        });
                        // (installed meanwhile: seen here too)
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    }
                }
                Dialog::EmptyCollection => {
                    ui.label(egui::RichText::new(tr("Empty the collection?")).size(15.0));
                    ui.label(egui::RichText::new(tr("Only the list is emptied. The files stay where they are.")).color(t.dim));
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new(tr("Empty it")).strong()).clicked() || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Collection { items, bytes, folders, dest, near, pack, same, same_for, fresh } => {
                    let n = items.len();
                    let head = match (pack.is_some(), n) {
                        (true, 1) => tr("Compress the one thing in the collection").to_string(),
                        (false, 1) => tr("Copy the one thing in the collection").to_string(),
                        (true, n) => trf("Compress all {} in the collection", &[&n]),
                        (false, n) => trf("Copy all {} in the collection", &[&n]),
                    };
                    ui.label(egui::RichText::new(head).size(15.0));
                    let held = match *folders { 0 => String::new(), 1 => tr(", and a folder").to_string(), k => trf(", and {} folders", &[&k]) };
                    ui.label(egui::RichText::new(trf("{}{}. The ones in the collection stay where they are.", &[&(if n > *folders { trf("{} of files", &[&util::size_text(*bytes)]) } else { tr("No files on their own").to_string() }), &held])).size(12.0).color(t.dim));
                    // the archive: its kind and name
                    if let Some((kinds, at, name)) = pack {
                        ui.horizontal_wrapped(|ui| {
                            for (i, k) in kinds.iter().enumerate() {
                                let b = ui.add_enabled(k.missing.is_none(), egui::Button::selectable(*at == i, &k.label));
                                let b = if let Some(why) = &k.missing { b.on_disabled_hover_text(why) } else { b };
                                if b.clicked() {
                                    *at = i;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            let f = ui.add(egui::TextEdit::singleline(name).hint_text(tr("A name for it")).desired_width(ui.available_width() - 70.0));
                            if std::mem::take(fresh) {
                                f.request_focus();
                            }
                            ui.label(format!(".{}", kinds[*at].ext));
                        });
                    }
                    // where to: typed, or one of the places
                    ui.label(egui::RichText::new(tr("Into")).size(12.5).color(t.dim));
                    let f = ui.add(egui::TextEdit::singleline(dest).hint_text(tr("A folder: ~/Pictures, /mnt/games…")).desired_width(f32::INFINITY));
                    if std::mem::take(fresh) {
                        f.request_focus();
                    }
                    let typed = dest.trim().to_string();
                    let to = util::absolute_in(&util::home(), &util::expand(&typed));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (name, d) in near.iter() {
                            if ui.add(egui::Button::selectable(to == *d, egui::RichText::new(name).size(12.5))).on_hover_text(util::tilde(d)).clicked() {
                                *dest = util::tilde(d);
                            }
                        }
                    });
                    // what is wrong with it, if anything
                    let there = std::fs::metadata(&to);
                    let mut bad = None;
                    if typed.is_empty() {
                        bad = Some(tr("Pick a folder, or type one").to_string());
                    } else if there.as_ref().is_ok_and(|m| !m.is_dir()) {
                        bad = Some(tr("That is a file, not a folder").to_string());
                    } else if let Some(p) = items.iter().find(|p| to.starts_with(p)) {
                        bad = Some(trf("That is inside “{}”, which is in the collection", &[&p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()]));
                    }
                    if let Some((_, _, name)) = pack {
                        let name = name.trim();
                        if name.is_empty() || name == "." || name == ".." {
                            bad = bad.or(Some(tr("Give it a name").to_string()));
                        } else if name.contains('/') {
                            bad = Some(tr("A name can't have a / in it").to_string());
                        }
                    }
                    if let Some(b) = &bad {
                        ui.label(egui::RichText::new(b).size(12.5).color(t.error));
                    } else if there.is_err() {
                        ui.label(egui::RichText::new(tr("This folder isn't there yet: it will be made")).size(12.5).color(t.dim));
                    }
                    // the names that come twice, before anything starts (worked out again when the
                    // folder is another one)
                    let key = if pack.is_some() { PathBuf::from("/") } else { to.clone() };
                    if same_for.as_ref() != Some(&key) {
                        *same = crate::gathered::renamed(items, pack.is_none().then_some(to.as_path()));
                        *same_for = Some(key);
                    }
                    if !same.is_empty() {
                        ui.separator();
                        let k = same.len();
                        ui.label(egui::RichText::new(if k == 1 { tr("One has a name that is taken by another, so it gets a number:").to_string() } else { trf("{} have a name that is taken by another, so they get a number:", &[&k]) }).size(12.5));
                        egui::ScrollArea::vertical().max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (p, new) in same.iter().take(100) {
                                ui.label(egui::RichText::new(format!("{}  →  {}", util::tilde(p), new.to_string_lossy())).size(12.0).color(t.dim));
                            }
                            if k > 100 {
                                ui.label(egui::RichText::new(trf("and {} more", &[&(k - 100)])).size(12.0).color(t.dim));
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        let ok = bad.is_none();
                        if ui.add_enabled(ok, egui::Button::new(egui::RichText::new(if pack.is_some() { tr("Compress") } else { tr("Copy") }).strong())).clicked() || (ok && enter) {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Closing => {
                    ui.label(egui::RichText::new(tr("Something is still being done here")).size(15.0));
                    ui.label(egui::RichText::new(tr("Closed now, it would stop part way.")).color(t.dim));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Close when it's done")).clicked() || enter {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if danger(ui, tr("Stop it and close")) {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::ClearRecent => {
                    ui.label(egui::RichText::new(tr("Clear Recent?")).size(15.0));
                    ui.label(egui::RichText::new(tr("The list of what was opened lately is emptied (other apps share it). The files stay where they are.")).color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, tr("Clear it")) || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button(tr("Keep")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::RenameMany(rm) => {
                    use crate::rename::{Case, Mode};
                    ui.label(egui::RichText::new(trf("Rename {} things", &[&(rm.paths.len())])).size(15.0));
                    ui.horizontal(|ui| {
                        for m in Mode::ALL {
                            if ui.selectable_label(rm.rule.mode == m, m.name()).clicked() {
                                rm.rule.mode = m;
                            }
                        }
                    });
                    let r = &mut rm.rule;
                    let label_w = 104.0;
                    let caption = |ui: &mut Ui, label: &str| {
                        ui.allocate_ui_with_layout(vec2(label_w, 22.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(label_w);
                            ui.label(egui::RichText::new(label).color(t.dim));
                        });
                    };
                    let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str| {
                        ui.horizontal(|ui| {
                            caption(ui, label);
                            ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY));
                        });
                    };
                    match r.mode {
                        Mode::Replace => {
                            field(ui, tr("Find"), &mut r.find, if r.regex { tr("a pattern, as (\\d+)") } else { tr("what to change") });
                            field(ui, tr("Replace with"), &mut r.with, if r.regex { tr("$1 is what the first ( ) found") } else { tr("nothing: it is taken out") });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut r.match_case, tr("Only with the same capitals"));
                                ui.checkbox(&mut r.regex, tr("As a pattern (regular expression)"));
                            });
                            if let Some(err) = crate::rename::rule_error(r) {
                                ui.label(egui::RichText::new(err).size(12.0).color(t.error));
                            }
                        }
                        Mode::Date => {
                            ui.horizontal(|ui| {
                                caption(ui, tr("The date"));
                                egui::ComboBox::from_id_salt("date-from").selected_text(r.date.name()).show_ui(ui, |ui| {
                                    for d in crate::rename::DateFrom::ALL {
                                        if ui.selectable_label(r.date == d, d.name()).clicked() {
                                            r.date = d;
                                        }
                                    }
                                });
                            });
                            // (photos with no capture date: their name kept, not given an edit's or a
                            // copy's date without a word (#346))
                            if r.date == crate::rename::DateFrom::Taken {
                                ui.checkbox(&mut r.skip_undated, tr("Leave out photos with no date taken"));
                            }
                            field(ui, tr("Written as"), &mut r.date_format, "%Y-%m-%d ");
                            ui.horizontal(|ui| {
                                caption(ui, tr("Put"));
                                if ui.radio(r.date_first, tr("Before the name")).clicked() {
                                    r.date_first = true;
                                }
                                if ui.radio(!r.date_first, tr("After it")).clicked() {
                                    r.date_first = false;
                                }
                            });
                            ui.label(egui::RichText::new(tr("%Y year, %m month, %d day, %H hour, %M minute, %S second")).size(12.0).color(t.dim));
                        }
                        Mode::Number => {
                            field(ui, tr("New name"), &mut r.template, tr("Photo #"));
                            ui.horizontal(|ui| {
                                caption(ui, tr("From"));
                                ui.add(egui::DragValue::new(&mut r.start).range(0..=999_999));
                            });
                            ui.label(egui::RichText::new(tr("# is where the number goes, in the order they are shown (### gives 001, 002…)")).size(12.0).color(t.dim));
                        }
                        Mode::Case => {
                            ui.horizontal(|ui| {
                                for c in Case::ALL {
                                    if ui.radio(r.case == c, c.name()).clicked() {
                                        r.case = c;
                                    }
                                }
                            });
                        }
                        Mode::Add => {
                            field(ui, tr("Before"), &mut r.before, tr("at the start"));
                            field(ui, tr("After"), &mut r.after, tr("at the end (before .jpg)"));
                        }
                    }
                    ui.checkbox(&mut r.ext_too, tr("Change the endings too (.jpg, .txt…)"));
                    let key = format!("{:?}", rm.rule);
                    if rm.made.as_ref().is_none_or(|m| m.rule != key) {
                        let (new, said) = crate::rename::new_names_said(&rm.paths, &rm.names, &rm.rule);
                        let problems = crate::rename::problems(&rm.paths, &new);
                        rm.made = Some(crate::app::RenameMade { rule: key, new, said, problems });
                    }
                    let crate::app::RenameMade { new, said, problems, .. } = rm.made.as_ref().unwrap();
                    let changed = rm.names.iter().zip(new).filter(|(a, b)| a != b).count();
                    let bad = problems.iter().filter(|p| p.is_some()).count();
                    ui.add_space(2.0);
                    egui::Frame::new().fill(t.bg).corner_radius(round(&t, 40.0)).inner_margin(10).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                            // (two even columns: the name now, and the new one)
                            let col = ((ui.available_width() - 34.0) / 2.0).max(60.0);
                            for (i, ((old, n), p)) in rm.names.iter().zip(new).zip(problems).enumerate() {
                                let (row, _) = ui.allocate_exact_size(vec2(col * 2.0 + 34.0, 22.0), Sense::hover());
                                let cy = row.center().y;
                                line(ui, pos2(row.left(), cy), old, 13.0, t.dim, col, Align2::LEFT_CENTER);
                                line(ui, pos2(row.left() + col + 17.0, cy), "→", 13.0, t.dim, 20.0, Align2::CENTER_CENTER);
                                // (which date it got: the photo's, an edit's, the file's (#346))
                                let from = said.get(i).copied().flatten().filter(|f| rm.rule.date == crate::rename::DateFrom::Taken || *f == crate::rename::DateSaid::Unknown);
                                match (p, from) {
                                    (Some(why), _) => line(ui, pos2(row.left() + col + 34.0, cy), &format!("{n}  ({why})"), 13.0, t.error, col, Align2::LEFT_CENTER),
                                    (None, Some(f)) => {
                                        let warn = f != crate::rename::DateSaid::Taken;
                                        line(ui, pos2(row.left() + col + 34.0, cy), &format!("{n}  ({})", f.words()), 13.0, if warn { t.accent } else { t.text }, col, Align2::LEFT_CENTER)
                                    }
                                    (None, None) => line(ui, pos2(row.left() + col + 34.0, cy), n, 13.0, if n == old { t.dim } else { t.text }, col, Align2::LEFT_CENTER),
                                };
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let ok = bad == 0 && changed > 0;
                        let label = if bad > 0 { trf("{} won't do", &[&bad]) } else { trf("Rename {}", &[&changed]) };
                        if ui.add_enabled(ok, egui::Button::new(label)).clicked() || (ok && enter) {
                            act = Some(Action::RenameManyDone(rm.id, rm.paths.clone(), new.clone()));
                            answer = Some(None);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Connect(c) => {
                    ui.label(egui::RichText::new(tr("Connect to a server")).size(15.0));
                    let addr = ui.add(egui::TextEdit::singleline(&mut c.url).hint_text(tr("sftp://me@server/home/me   or   smb://nas/share")).desired_width(f32::INFINITY));
                    if std::mem::take(&mut c.fresh) {
                        addr.request_focus();
                    }
                    ui.add(egui::TextEdit::singleline(&mut c.password).password(true).hint_text(tr("Password (none: your SSH keys)")).desired_width(f32::INFINITY));
                    ui.checkbox(&mut c.keep, tr("Keep it in the side bar"));
                    ui.label(egui::RichText::new(tr("SFTP (SSH), SMB (Windows sharing), FTP and WebDAV. The password is used to connect and never saved.")).size(12.0).color(t.dim));
                    let parsed = (!c.url.trim().is_empty()).then(|| crate::net::Addr::parse(&c.url));
                    let missing = match &parsed {
                        Some(Ok(a)) if crate::net::tools(&a.scheme).is_empty() => Some(crate::net::missing_says(a)),
                        _ => None,
                    };
                    if let Some(m) = &missing {
                        ui.label(egui::RichText::new(m).color(t.error));
                    }
                    if let Some(e) = &c.error {
                        ui.label(egui::RichText::new(e).color(t.error));
                    }
                    // (another connection or disconnection going: said, and Connect waits for it,
                    // the password kept (#323))
                    let other = !c.busy && self.sh.net_busy.is_some();
                    if other {
                        ui.label(egui::RichText::new(tr("Wait a moment: another server is being connected or let go")).color(t.dim));
                    }
                    ui.horizontal(|ui| {
                        let ok = !c.busy && !other && missing.is_none() && parsed.as_ref().is_some_and(|p| p.is_ok());
                        if ui.add_enabled(ok, egui::Button::new(if c.busy { tr("Connecting…") } else { tr("Connect") })).clicked() || (ok && enter) {
                            act = Some(Action::Connect { url: c.url.trim().to_string(), password: std::mem::take(&mut c.password), keep: c.keep });
                        }
                        if c.busy {
                            loading(ui);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            answer = Some(None);
                        }
                    });
                    if let Some(Err(e)) = &parsed {
                        // (the share an SMB address still needs said at once: picked from Nearby,
                        // Connect stayed grey with no word why (#733))
                        if c.error.is_none() && (!addr.has_focus() || e == tr("An SMB address names a shared folder too: smb://server/share")) {
                            ui.label(egui::RichText::new(e).size(12.0).color(t.dim));
                        }
                    }
                }
                Dialog::Settings => {
                    settings_page(ui, &mut self.sh);
                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(tr("Done")).min_size(vec2(88.0, 30.0))).clicked() || enter {
                            answer = Some(None);
                        }
                    });
                }
            }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(None);
        }
        if let Some(a) = act {
            self.sh.act(a);
        }
        if let Some(yes) = answer {
            self.answer(ctx, yes);
        }
    }

    /// the progress window: every job going on (each paused or cancelled on its own). It shows
    /// by itself once work on files has taken more than a second, and goes with the last of it;
    /// asked for from the status bar, it also lists the copies and moves done this time (shown
    /// where they went, or what's left tried again)
    fn jobs_ui(&mut self, ctx: &egui::Context) {
        let listed = self.sh.jobs_open;
        if !listed && !self.sh.jobs_pop {
            self.sh.jobs_cards.clear();
            return;
        }
        if self.sh.jobs.is_empty() && (!listed || self.sh.finished.is_empty()) {
            self.sh.jobs_open = false;
            self.sh.jobs_pop = false;
            self.sh.jobs_cards.clear();
            return;
        }
        let t = self.sh.theme.clone();
        let jobs = self.sh.jobs.clone();
        // (the first ones are there as the window opens; one that joins them starts shut)
        let opened = self.sh.jobs_cards.is_empty();
        for j in &jobs {
            if !self.sh.jobs_cards.iter().any(|c| c.id == j.id) {
                tween(ctx, Id::unique(("job-card", j.id)), if opened { 1.0 } else { 0.0 }, 0.22, OUT_CUBIC);
                self.sh.jobs_cards.push(j.clone());
            }
        }
        let cards = self.sh.jobs_cards.clone();
        let mut shut: Vec<u64> = Vec::new();
        let more = self.sh.settings.job_details;
        let mut acts: Vec<Action> = Vec::new();
        let mut clear = false;
        let mut close = false;
        let mut toggle = false;
        let r = egui::Area::new(Id::unique("jobs-list")).order(egui::Order::Foreground).anchor(Align2::RIGHT_BOTTOM, vec2(-12.0, -(STATUS + 6.0))).show(ctx, |ui| {
            let corner = t.card().round() as u8;
            egui::Frame::new().fill(t.panel).stroke(if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, alpha(t.outline, 0.8)) }).corner_radius(corner).inner_margin(egui::Margin::same(16)).shadow(float_shadow(&t, egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if t.dark { 110 } else { 50 }) })).show(ui, |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    // (as a window's title would say it: how far the one job is, or how many there are)
                    let head = match jobs.as_slice() {
                        [] => tr("Copies and moves").to_string(),
                        [one] => match (one.fraction(), one.paused.load(Ordering::Relaxed)) {
                            (Some(f), false) => trf("{}% done", &[&(f * 100.0).floor()]),
                            (Some(f), true) => trf("Paused at {}%", &[&(f * 100.0).floor()]),
                            (None, false) => tr("Working…").to_string(),
                            (None, true) => tr("Paused").to_string(),
                        },
                        many => trf("{} jobs going on", &[&(many.len())]),
                    };
                    ui.label(egui::RichText::new(head).size(15.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if glyph(ui, &mut self.sh, &["window-close-symbolic", "window-close"], if jobs.is_empty() { tr("Close") } else { tr("Close this (the work goes on: the status bar still shows it)") }, true, false).clicked() {
                            close = true;
                        }
                    });
                });
                // (a job that starts or ends while others go on: its card slides open, or shut)
                for (k, j) in cards.iter().enumerate() {
                    let on = jobs.iter().any(|x| x.id == j.id);
                    let id = Id::unique(("job-card", j.id));
                    let k2 = tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, 0.22, OUT_CUBIC);
                    unfold(ui, id.with("tall"), k2, |ui| {
                        if k > 0 {
                            let (l, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                            ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(t.text, 0.10)));
                        }
                        job_card(ui, &t, j, more, jobs.len() == 1);
                    });
                    if !on && k2 <= 0.0 {
                        shut.push(j.id);
                    }
                }
                if !jobs.is_empty() {
                    // (as Windows has it: how the speed went, shown or not)
                    ui.horizontal(|ui| {
                        let b = ui.add(egui::Button::new(egui::RichText::new(if more { format!("⌃  {}", tr("Fewer details")) } else { format!("⌄  {}", tr("More details")) }).size(12.5).color(t.dim)).frame(false));
                        if b.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if more { tr("Only how far each one is") } else { tr("How the speed went along the way, and where from and to in full") }).clicked() {
                            toggle = true;
                        }
                    });
                }
                if listed && !self.sh.finished.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Done this time")).size(12.0).strong().color(t.accent));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(tr("Clear the list")).clicked() {
                                clear = true;
                            }
                        });
                    });
                    egui::ScrollArea::vertical().id_salt("jobs-done").max_height(if jobs.is_empty() { 320.0 } else { 150.0 }).auto_shrink([false, true]).show(ui, |ui| {
                        for f in self.sh.finished.iter().rev() {
                            let (said, colour) = match &f.error {
                                None => (crate::app::done_text(&f.title), t.text),
                                Some(e) if e == tr("Stopped") => (trf("Stopped: {}", &[&f.title]), t.dim),
                                Some(_) => (trf("Failed: {}", &[&f.title]), t.error),
                            };
                            ui.label(egui::RichText::new(said).size(13.0).color(colour));
                            if let Some(e) = f.error.as_ref().filter(|e| *e != tr("Stopped")) {
                                ui.add(egui::Label::new(egui::RichText::new(e).size(12.0).color(t.error)).wrap());
                            }
                            // (stopped: what that left, said)
                            if f.error.as_deref() == Some(tr("Stopped")) {
                                let left = if f.route.moving { tr("What was moved before the stop is there; the rest is still where it was") } else { tr("What was copied before the stop is there; nothing was left half-written") };
                                ui.add(egui::Label::new(egui::RichText::new(left).size(12.0).color(t.dim)).wrap());
                            }
                            // (some were skipped: how many came in, honestly)
                            let n = f.route.sources.len();
                            let came = if f.error.is_none() && f.made.len() < n { format!("  ·  {}", trf("{} of {} came in", &[&f.made.len(), &n])) } else { String::new() };
                            ui.label(egui::RichText::new(trf("Into {}{}", &[&(util::tilde(&f.route.dest)), &came])).size(12.0).color(t.dim));
                            ui.horizontal(|ui| {
                                if ui.small_button(tr("Show where")).on_hover_text(tr("Opens the folder, with what came in selected")).clicked() {
                                    acts.push(Action::ShowMade(f.route.dest.clone(), f.made.clone()));
                                }
                                if !f.left.is_empty() {
                                    let n = f.left.len();
                                    if ui.small_button(if n == 1 { tr("Try the rest again (1 thing)").to_string() } else { trf("Try the rest again ({} things)", &[&n]) }).on_hover_text(tr("What it didn't get to, copied or moved again (the same question if names are taken)")).clicked() {
                                        acts.push(Action::Transfer { sources: f.left.clone(), dest: f.route.dest.clone(), moving: f.route.moving });
                                    }
                                }
                            });
                            ui.add_space(4.0);
                        }
                    });
                }
            });
        });
        self.sh.jobs_cards.retain(|j| !shut.contains(&j.id));
        // (it stands on the status bar: placed by how tall it was a frame ago, it is moved by what
        // it grew since, or its foot would tremble as it opens)
        if let Some(now) = ctx.memory(|m| m.area_rect(Id::unique("jobs-list"))) {
            let off = ctx.content_rect().bottom() - (STATUS + 6.0) - now.bottom();
            if off.abs() > 0.25 && off.abs() < 120.0 {
                ctx.graphics_mut(|g| g.entry(r.response.layer_id).transform_after_rounding(egui::emath::TSTransform::from_translation(vec2(0.0, off))));
                ctx.request_repaint();
            }
        }
        // (asked for from the status bar: a click outside closes the list; shown by itself for
        // work going on, it stays while you go on with other things)
        let bar_top = ctx.content_rect().bottom() - STATUS;
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p) && p.y < bar_top));
        if clear {
            self.sh.finished.clear();
        }
        if toggle {
            self.sh.settings.job_details = !more;
            self.sh.act(Action::Save);
        }
        if close {
            // (closed away: not shown again by itself for the work going on now)
            self.sh.jobs_open = false;
            self.sh.jobs_pop = false;
            self.sh.jobs_hid.extend(jobs.iter().map(|j| j.id));
        } else if outside {
            self.sh.jobs_open = false;
        }
        for a in acts {
            self.sh.act(a);
        }
    }

    /// a line at the bottom about what just happened, with Undo when it can be taken back
    fn toast_ui(&mut self, ctx: &egui::Context) {
        let t = self.sh.theme.clone();
        let Some(toast) = &self.sh.toast else { return };
        let (text, error, undo) = (toast.text.clone(), toast.error, toast.undo && !self.sh.undo.is_empty());
        let now = ctx.input(|i| i.time);
        let come = since(ctx, toast.at, 0.22);
        let go = if still(ctx) { 1.0 } else { ease(((toast.until - now) as f32 / 0.25).clamp(0.0, 1.0)) };
        let k = come.min(go);
        if go < 1.0 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((toast.until - if still(ctx) { 0.0 } else { 0.25 } - now).max(0.0)));
        }
        let mut act = None;
        let mut close = false;
        // (the progress window in its way: beside it, where there is room, else over it. It lay on
        // the window's own buttons)
        let screen = ctx.content_rect();
        let w = ctx.memory(|m| m.area_rect(Id::unique("toast"))).map_or(300.0, |r| r.width());
        let jobs = (self.sh.jobs_open || self.sh.jobs_pop).then(|| ctx.memory(|m| m.area_rect(Id::unique("jobs-list")))).flatten();
        let (dx, up) = match jobs.filter(|j| screen.center().x + w / 2.0 + 8.0 > j.left()) {
            Some(j) if j.left() - screen.left() >= w + 24.0 => ((screen.left() + j.left()) / 2.0 - screen.center().x, 0.0),
            Some(j) => (0.0, screen.bottom() - STATUS - j.top()),
            None => (0.0, 0.0),
        };
        let dx = tween(ctx, Id::unique("toast-x"), dx, 0.2, OUT_CUBIC);
        let up = tween(ctx, Id::unique("toast-y"), up, 0.2, OUT_CUBIC);
        egui::Area::new(Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(dx, -(STATUS + 14.0) - up + (1.0 - k) * 18.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.multiply_opacity(k);
            let corner = t.card().min(20.0).round() as u8;
            let edge = if error { Stroke::new(t.frame.max(1.0), t.error) } else if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, t.outline) };
            egui::Frame::new().fill(mix(t.raised, t.text, 0.04)).stroke(edge).corner_radius(corner).inner_margin(egui::Margin::symmetric(16, 9)).shadow(float_shadow(&t, egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(60) })).show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&text).color(if error { t.error } else { t.text })).wrap());
                    if undo && ui.button(tr("Undo")).clicked() {
                        act = Some(Action::Undo);
                        close = true;
                    }
                    if error && ui.button(tr("OK")).clicked() {
                        close = true;
                    }
                });
            });
        });
        if let Some(a) = act {
            self.sh.act(a);
        }
        if close {
            self.sh.toast = None;
        }
    }

    /// the quick look (Space): what is selected, big, over the window
    fn preview_ui(&mut self, ctx: &egui::Context) {
        // (the checks behind see-through pictures: two greys, repeated)
        if let Some(pv) = &mut self.preview {
            if pv.checker.is_none() {
                let (a, b) = (Color32::from_gray(0xe2), Color32::from_gray(0xb4));
                let img = egui::ColorImage::new([2, 2], vec![a, b, b, a]);
                pv.checker = Some(ctx.load_texture("checks", img, egui::TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Nearest, wrap_mode: egui::TextureWrapMode::Repeat, mipmap_mode: None }));
            }
        }
        let Some(pv) = &self.preview else { return };
        let (zoom, pan) = (pv.zoom, pv.pan);
        let checks = self.sh.settings.look_checker.then(|| pv.checker.as_ref().map(|c| c.id())).flatten();
        let within = pv.within.len();
        // (what the picture's zoom and pan become, and the scale that fits it)
        let mut new_zoom: Option<Option<f32>> = None;
        let mut new_pan: Option<egui::Vec2> = None;
        let mut fit_now: Option<f32> = None;
        let mut sharp_now: Option<f32> = None;
        let mut toggle_checks = false;
        let mut toggle_keep = false;
        let t = self.sh.theme.clone();
        let k = since(ctx, pv.opened, 0.2);
        let fresh = since(ctx, pv.changed, 0.16);
        let e = pv.entry.clone();
        let screen = ctx.content_rect();
        let mut close = false;
        let mut step = 0i64;
        let mut open = false;
        // (the window behind dims; a click there closes it)
        egui::Area::new(Id::unique("look-back")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha((if t.dark { 150.0 } else { 100.0 } * k) as u8));
            if resp.clicked() {
                close = true;
            }
        });
        let w = (screen.width() - 80.0).clamp(320.0, 1100.0);
        let h = (screen.height() - 70.0).clamp(260.0, 820.0);
        let card = Rect::from_center_size(screen.center() + vec2(0.0, (1.0 - k) * 16.0), vec2(w, h) * (0.97 + 0.03 * k));
        egui::Area::new(Id::unique("look")).order(egui::Order::Foreground).fixed_pos(card.min).show(ctx, |ui| {
            ui.multiply_opacity(k);
            let (card, _) = ui.allocate_exact_size(card.size(), Sense::click());
            let corner = CornerRadius::same(t.panel().round() as u8);
            let shadow = float_shadow(&t, egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(if t.dark { 120 } else { 60 }) });
            ui.painter().add(shadow.as_shape(card, corner));
            ui.painter().rect(card, corner, t.panel, if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, alpha(t.outline, 0.8)) }, StrokeKind::Inside);
            // the name and what it is
            let head = Rect::from_min_size(card.min + vec2(22.0, 16.0), vec2(card.width() - 44.0, 44.0));
            line(ui, pos2(head.left(), head.top() + 11.0), &e.name, 16.0, t.text, head.width() - 50.0, Align2::LEFT_CENTER);
            let kind = if e.is_dir { tr("Folder").to_string() } else { mime::db().describe(&e.mime, &e.name) };
            let mut about = vec![kind];
            if !e.is_dir {
                about.push(util::size_text(e.size));
            }
            about.push(util::time_text(e.mtime));
            if let crate::preview::Shown::Picture { facts, .. } | crate::preview::Shown::Sound { facts, .. } = &pv.shown {
                for (_, v) in facts.iter().filter(|(k, _)| [tr("Size"), tr("Length"), tr("Pages")].contains(&k.as_str())) {
                    about.push(v.clone());
                }
            }
            line(ui, pos2(head.left(), head.top() + 33.0), &about.join("   ·   "), 12.5, t.dim, head.width() - 50.0, Align2::LEFT_CENTER);
            let x = Rect::from_center_size(pos2(card.right() - 30.0, card.top() + 30.0), vec2(30.0, 30.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(x).layout(Layout::left_to_right(Align::Center)));
            if glyph(&mut child, &mut self.sh, &["window-close-symbolic", "window-close"], tr("Close (Space)"), true, false).clicked() {
                close = true;
            }
            // what it shows
            let body = Rect::from_min_max(pos2(card.left() + 22.0, head.bottom() + 10.0), pos2(card.right() - 22.0, card.bottom() - 40.0));
            let mut child = ui.new_child(UiBuilder::new().id_salt(("look-body", &e.path)).max_rect(body).layout(Layout::top_down(Align::Center)));
            child.set_clip_rect(body);
            child.multiply_opacity(fresh);
            let ui2 = &mut child;
            let big_icon = |ui: &mut Ui, sh: &mut Sh, at: Rect| paint_picture(ui, sh, &e, at, false);
            match &pv.shown {
                crate::preview::Shown::Loading => {
                    spinner(ui2, 28.0, t.dim, Rect::from_center_size(body.center(), vec2(28.0, 28.0)));
                }
                crate::preview::Shown::Picture { tex, natural, .. } => {
                    let natural = natural.max(vec2(1.0, 1.0));
                    let fit = (body.width() / natural.x).min(body.height() / natural.y).min(if e.kind == Kind::Image { 4.0 } else { 1.0 });
                    // (the zoom counts the screen's own pixels, and `ppp` of those make a point
                    // here: at "its own pixels" a photo was twice its size on a display scaled
                    // 2 (#931))
                    let ppp = ctx.pixels_per_point().max(0.1);
                    fit_now = Some(fit * ppp);
                    sharp_now = crate::preview::detail(tex.size(), natural);
                    let scale = zoom.map(|z| z / ppp).unwrap_or(fit);
                    let size = natural * scale;
                    let mut at = crate::preview::keep_in(pan, size, body.size());
                    // (dragged: it moves; the wheel zooms about the pointer)
                    let resp = ui2.interact(body, Id::unique("look-picture"), Sense::click_and_drag());
                    if resp.dragged() && zoom.is_some() {
                        at = crate::preview::keep_in(at + resp.drag_delta(), size, body.size());
                        new_pan = Some(at);
                    }
                    if resp.hovered() {
                        let (wheel, pinch, pointer) = ui2.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
                        let by = pinch * (wheel / 300.0).exp();
                        if (by - 1.0).abs() > 0.001 {
                            let zoomed = crate::preview::zoom_step(scale * ppp, fit * ppp, by, egui::Vec2::ZERO).0;
                            let to = zoomed / ppp;
                            let p = pointer.unwrap_or(body.center());
                            new_zoom = Some(Some(zoomed));
                            new_pan = Some(crate::preview::keep_in(crate::preview::zoom_about(body.center(), at, scale, to, p), natural * to, body.size()));
                        }
                    }
                    if resp.dragged() || zoom.is_some() && (size.x > body.width() || size.y > body.height()) {
                        ctx.set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                    }
                    let r = Rect::from_center_size(body.center() + at, size);
                    // (fitted in: rounded corners; zoomed in: square, cut by the edges)
                    let corner = if zoom.is_none() { CornerRadius::same((t.radius * 0.6).min(12.0).round() as u8) } else { CornerRadius::ZERO };
                    if let Some(c) = checks {
                        let seen = r.intersect(body);
                        let uv = Rect::from_min_max(((seen.min - r.min) / 16.0).to_pos2(), ((seen.max - r.min) / 16.0).to_pos2());
                        ui2.painter().add(egui::epaint::RectShape::filled(seen, corner, Color32::WHITE).with_texture(c, uv));
                    }
                    ui2.painter().add(egui::epaint::RectShape::filled(r, corner, Color32::WHITE).with_texture(tex.id(), UV));
                }
                crate::preview::Shown::Text { text, cut } => {
                    egui::ScrollArea::both().auto_shrink([false, false]).show(ui2, |ui| {
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let mut job = LayoutJob::single_section(text.clone(), TextFormat { font_id: FontId::monospace(12.5), color: t.text, ..Default::default() });
                            job.wrap.max_width = f32::INFINITY;
                            ui.add(egui::Label::new(job).selectable(true));
                            if *cut {
                                ui.label(egui::RichText::new(tr("… (the rest: Enter opens it)")).color(t.dim));
                            }
                        });
                    });
                }
                crate::preview::Shown::Folder { names, total } => {
                    ui2.add_space(8.0);
                    let (pic, _) = ui2.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                    big_icon(ui2, &mut self.sh, pic);
                    ui2.label(egui::RichText::new(if *total == 0 { tr("Empty").to_string() } else { crate::i18n::count(*total, "{} thing", "{} things") }).color(t.dim));
                    ui2.add_space(6.0);
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui2, |ui| {
                        let cols = ((body.width() / 230.0).floor() as usize).clamp(1, 4);
                        egui::Grid::new("look-folder").num_columns(cols).spacing([18.0, 4.0]).show(ui, |ui| {
                            for (i, (n, dir)) in names.iter().enumerate() {
                                ui.label(egui::RichText::new(if *dir { format!("{n}/") } else { n.clone() }).color(if *dir { t.text } else { t.dim }));
                                if i % cols == cols - 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                }
                crate::preview::Shown::Sound { cover, facts } => {
                    let side = (body.height() * 0.62).min(body.width() * 0.6).min(420.0);
                    let (pic, _) = ui2.allocate_exact_size(vec2(side, side), Sense::hover());
                    match cover {
                        Some(tex) => {
                            let size = tex.size_vec2();
                            let kz = (side / size.x).min(side / size.y);
                            ui2.painter().add(egui::epaint::RectShape::filled(Rect::from_center_size(pic.center(), size * kz), CornerRadius::same((t.radius * 0.6).min(12.0).round() as u8), Color32::WHITE).with_texture(tex.id(), UV));
                        }
                        None => big_icon(ui2, &mut self.sh, pic.shrink(side * 0.2)),
                    }
                    ui2.add_space(10.0);
                    egui::Grid::new("look-facts").num_columns(2).spacing([14.0, 5.0]).show(ui2, |ui| {
                        for (k, v) in facts {
                            ui.label(egui::RichText::new(k).color(t.dim));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                }
                crate::preview::Shown::Nothing(why) => {
                    ui2.add_space((body.height() * 0.2).max(10.0));
                    let (pic, _) = ui2.allocate_exact_size(vec2(128.0, 128.0), Sense::hover());
                    big_icon(ui2, &mut self.sh, pic);
                    ui2.add_space(10.0);
                    ui2.label(egui::RichText::new(if why.is_empty() { tr("No look inside this kind of file: Enter opens it") } else { why.as_str() }).color(t.dim));
                }
            }
            // the others, and the keys (a picture: how big it is shown, and the checks behind it)
            let foot = Rect::from_min_max(pos2(card.left() + 22.0, card.bottom() - 34.0), pos2(card.right() - 22.0, card.bottom() - 6.0));
            let others = if within > 1 { trf("←  →  the {} selected", &[&within]) } else { tr("←  →  the others").to_string() };
            let keys_said = if fit_now.is_some() { trf("{}    Enter opens    Space closes", &[&others]) } else { trf("{}      Enter  opens it      Space  closes", &[&others]) };
            if let Some(fit) = fit_now {
                let mut child = ui.new_child(UiBuilder::new().max_rect(foot).layout(Layout::left_to_right(Align::Center)));
                let ui3 = &mut child;
                ui3.spacing_mut().item_spacing.x = 4.0;
                let scale = zoom.unwrap_or(fit);
                if ui3.selectable_label(zoom.is_none(), tr("Fit")).on_hover_text(tr("The whole picture (0)")).clicked() {
                    new_zoom = Some(None);
                    new_pan = Some(egui::Vec2::ZERO);
                }
                if ui3.selectable_label(zoom == Some(1.0), tr("Its own pixels")).on_hover_text(tr("One pixel of it on each of the screen's (1). Drag to move it")).clicked() {
                    new_zoom = Some(Some(1.0));
                    new_pan = Some(egui::Vec2::ZERO);
                }
                // (the picture moves only by as much as it grew: at the biggest, not at all (#933))
                if ui3.small_button("−").on_hover_text(tr("Smaller (− or the wheel)")).clicked() {
                    let (z, p) = crate::preview::zoom_step(scale, fit, 1.0 / 1.25, pan);
                    new_zoom = Some(Some(z));
                    new_pan = Some(p);
                }
                if ui3.small_button("+").on_hover_text(tr("Bigger (+ or the wheel)")).clicked() {
                    let (z, p) = crate::preview::zoom_step(scale, fit, 1.25, pan);
                    new_zoom = Some(Some(z));
                    new_pan = Some(p);
                }
                ui3.label(egui::RichText::new(format!("{:.0}%", scale * 100.0)).size(12.0).color(t.dim));
                // (a photo too big to show whole is shown with fewer pixels: said, with how far
                // zooming in still brings detail. It was stretched to 100% without a word (#932))
                if let Some(k) = sharp_now {
                    let said = trf("detail to {}%", &[&(k * 100.0).round()]);
                    ui3.label(egui::RichText::new(said).size(12.0).color(if scale > k * 1.01 { t.text } else { t.dim })).on_hover_text(trf("This picture is shown here with fewer pixels than it has: zoomed in past {}%, no more of its detail comes. Enter opens it whole", &[&(k * 100.0).round()]));
                }
                ui3.add_space(8.0);
                if ui3.selectable_label(checks.is_some(), tr("Checks behind")).on_hover_text(tr("Shows which parts are see-through (B)")).clicked() {
                    toggle_checks = true;
                }
                if ui3.selectable_label(self.sh.settings.look_keep_zoom, tr("Keep the zoom")).on_hover_text(tr("The arrows show the next one as close up as this")).clicked() {
                    toggle_keep = true;
                }
                let room = ui3.available_width();
                let (kr, _) = ui3.allocate_exact_size(vec2(room, 20.0), Sense::hover());
                line(ui3, pos2(kr.right(), kr.center().y), &keys_said, 12.0, alpha(t.dim, 0.9), kr.width(), Align2::RIGHT_CENTER);
            } else {
                line(ui, foot.center(), &keys_said, 12.0, alpha(t.dim, 0.9), foot.width(), Align2::CENTER_CENTER);
            }
            for (dir, x) in [(-1i64, card.left() + 26.0), (1, card.right() - 26.0)] {
                let r = Rect::from_center_size(pos2(x, card.center().y), vec2(34.0, 34.0));
                let resp = ui.interact(r, Id::unique(("look-step", dir)), Sense::click());
                let over = fade(ui, resp.id.with("hover"), resp.hovered());
                if over > 0.0 {
                    ui.painter().circle_filled(r.center(), 17.0, alpha(t.raised, 0.92 * over));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, if dir < 0 { "‹" } else { "›" }, FontId::proportional(22.0), alpha(t.text, over));
                }
                if resp.clicked() {
                    step = dir;
                }
            }
            if ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary)) && body.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default()) {
                open = true;
            }
        });
        if let Some(pv) = &mut self.preview {
            if let Some(f) = fit_now {
                pv.fit = f;
            }
            if let Some(z) = new_zoom {
                pv.zoom = z;
            }
            if let Some(p) = new_pan {
                pv.pan = p;
            }
        }
        if toggle_checks {
            self.sh.settings.look_checker = !self.sh.settings.look_checker;
            self.sh.act(Action::Save);
        }
        if toggle_keep {
            self.sh.settings.look_keep_zoom = !self.sh.settings.look_keep_zoom;
            self.sh.act(Action::Save);
        }
        let id = self.active();
        if close {
            self.preview = None;
        } else if open {
            if let Some(e) = self.preview.take().map(|p| p.entry) {
                self.sh.act(Action::Open(id, vec![e]));
            }
        } else if step != 0 {
            self.look_step(id, step, ctx);
        }
    }

    /// what is being dragged, beside the pointer
    fn drag_badge(&mut self, ctx: &egui::Context) {
        let Some(p) = egui::DragAndDrop::payload::<DragFiles>(ctx) else { return };
        let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else { return };
        let t = &self.sh.theme;
        // (as the drop will do it: Ctrl+Shift links, it said Copy (#688))
        let (copy, link) = ctx.input(|i| (i.modifiers.command, i.modifiers.command && i.modifiers.shift));
        let n = p.0.len();
        let name = if n == 1 { p.0[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { trf("{} things", &[&n]) };
        let text = format!("{} {name}", if link { tr("Link to") } else if copy { tr("Copy") } else { tr("Move") });
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drag-badge")));
        let g = painter.layout_job(text_job(&text, 12.5, t.on_accent, 260.0, 1, false));
        let r = Rect::from_min_size(pos + vec2(14.0, 16.0), g.size() + vec2(16.0, 8.0));
        painter.rect_filled(r, round(t, r.height()), t.accent);
        painter.galley(r.min + vec2(8.0, 4.0), g, t.on_accent);
        ctx.set_cursor_icon(if link { egui::CursorIcon::Alias } else if copy { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
    }
}

pub struct Window(pub App);

/// frame times, for "it's laggy" (STRATA_FPS=1): once a second, how many frames, the longest
/// gap between two, and how long Strata's own part of a frame took (the rest of a gap is the
/// painting, the screen's wait, or nothing to draw)
pub mod fps {
    use std::time::{Duration, Instant};
    struct Tally { since: Instant, last: Instant, n: u32, gap: Duration, own: Duration, own_max: Duration }
    thread_local! { static T: std::cell::RefCell<Option<Tally>> = const { std::cell::RefCell::new(None) }; }
    /// when the program started (main sets it), for the time to the first frame
    pub static BORN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    pub fn frame(start: Instant) {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ON.get_or_init(|| std::env::var_os("STRATA_FPS").is_some()) { return; }
        let now = Instant::now();
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| if let Some(b) = BORN.get() { eprintln!("strata fps: first frame {:.0} ms after starting", (now - *b).as_secs_f64() * 1000.0); });
        let own = now - start;
        T.with(|t| {
            let mut t = t.borrow_mut();
            let x = t.get_or_insert(Tally { since: now, last: start, n: 0, gap: Duration::ZERO, own: Duration::ZERO, own_max: Duration::ZERO });
            x.n += 1;
            x.gap = x.gap.max(start - x.last);
            x.last = start;
            x.own += own;
            x.own_max = x.own_max.max(own);
            if now - x.since >= Duration::from_secs(1) {
                let ms = |d: Duration| d.as_secs_f64() * 1000.0;
                eprintln!("strata fps: {} frames, longest gap {:.1} ms, own part {:.2} ms (most {:.2})", x.n, ms(x.gap), ms(x.own) / x.n as f64, ms(x.own_max));
                *x = Tally { since: now, last: now, n: 0, gap: Duration::ZERO, own: Duration::ZERO, own_max: Duration::ZERO };
            }
        });
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t = std::time::Instant::now();
        self.0.frame(ui);
        self.0.closing(ui.ctx());
        crate::winsize::frame(ui.ctx(), self.0.pick.is_some());
        self.0.drag_out(ui.ctx());
        self.0.forward_copies(ui.ctx());
        fps::frame(t);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // (the button let go after a window's drag goes to the desktop, not here: said here too, or
        // the next press was taken for the same one and did nothing (#64))
        if ctx.data_mut(|d| d.remove_temp::<bool>(Id::unique("window-moved"))).is_some() {
            let pos = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
            raw.events.insert(0, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        }
        wheel_at_once(ctx, raw);
        self.0.raw_input(ctx, raw);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // (panels see-through in the shell (Panel opacity, Liquid glass): the window too)
        if self.0.sh.theme.skin.as_ref().is_some_and(|s| s.fill.a() < 255) {
            return [0.0; 4];
        }
        self.0.sh.theme.bg.to_normalized_gamma_f32()
    }
}

/// "about 40 s left", "about 3 min left", "about 1 h 20 min left"
pub fn left_words(d: std::time::Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        trf("about {} s left", &[&(s.div_ceil(5) * 5).max(5)])
    } else if s < 3600 {
        trf("about {} min left", &[&((s + 30) / 60)])
    } else {
        trf("about {} h {} min left", &[&(s / 3600), &((s % 3600 + 30) / 60)])
    }
}
