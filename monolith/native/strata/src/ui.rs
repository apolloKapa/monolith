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
use crate::theme::{Colours, Theme, alpha, mix};
use crate::{open, places, util};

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
fn curve(c: [f32; 4], x: f32) -> f32 {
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

fn tween(ctx: &egui::Context, id: Id, to: f32, secs: f32, c: [f32; 4]) -> f32 {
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
    ui.ctx().animate_bool_with_time(id, on, 0.14)
}

/// how far something that began at `at` has come in `secs`, eased (frames are asked for until then)
fn since(ctx: &egui::Context, at: f64, secs: f32) -> f32 {
    let k = ((ctx.input(|i| i.time) - at) as f32 / secs).clamp(0.0, 1.0);
    if k < 1.0 {
        ctx.request_repaint();
    }
    ease(k)
}

/// the theme's roundness for a thing this tall: the shell's (Theme.radius), a pill at most
fn round(t: &Theme, h: f32) -> CornerRadius {
    CornerRadius::same(t.radius.min(h / 2.0).max(0.0).round() as u8)
}

/// a card's edge: the style's frame (Terminal's thin accent line, Concrete's heavy ink), else faint
fn card_stroke(t: &Theme) -> Stroke {
    if t.frame > 0.0 { Stroke::new(t.frame, t.frame_colour) } else { Stroke::new(1.0, alpha(t.outline, 0.45)) }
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
    CornerRadius::same(if t.radius < 1.0 { 0 } else { (t.radius + 6.0).min(28.0).round() as u8 })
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
    let px = (rect.width() * ui.ctx().pixels_per_point()).round() as u32;
    let n: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    if let Some(id) = sh.icons.get(ui.ctx(), &n, px) {
        ui.painter().image(id, rect, UV, tint);
    }
}

fn entry_icons(sh: &Sh, e: &Entry) -> Vec<String> {
    let mut v = if e.is_dir { places::folder_icons(&e.path) } else { mime::db().icon_names(&e.mime) };
    // (an icon of its own: first)
    if let Some(own) = sh.marks.get(&e.path).and_then(|m| m.icon.clone()) {
        v.insert(0, own);
    }
    v
}

/// things dropped somewhere: moved (Ctrl: copied, Ctrl+Shift: linked); dragged with the right
/// button, a menu asks which
fn drop_files(ui: &Ui, sh: &mut Sh, sources: Vec<PathBuf>, dest: PathBuf) {
    let m = ui.input(|i| i.modifiers);
    if sh.drag_secondary {
        let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or_default();
        sh.drop_ask = Some((sources, dest, at));
    } else if m.command && m.shift {
        sh.act(Action::MakeLinks(sources, dest));
    } else {
        sh.act(Action::Transfer { sources, dest, moving: !m.command });
    }
}

/// a thing's highlight colour, behind it
fn highlight(ui: &Ui, sh: &Sh, e: &Entry, rect: Rect) {
    if let Some(c) = sh.marks.get(&e.path).and_then(|m| m.colour.as_deref()).and_then(crate::marks::colour_of) {
        ui.painter().rect_filled(rect, round(&sh.theme, rect.height()), alpha(c, if sh.theme.dark { 0.30 } else { 0.26 }));
    }
}

/// the small things on a thing's picture: its emblems (bottom right), its git state (bottom
/// left), shared (a folder shared on the network)
fn badges(ui: &Ui, sh: &mut Sh, pane_dir: Option<&Path>, e: &Entry, pic: Rect) {
    let side = (pic.width() * 0.42).clamp(10.0, 32.0);
    let mut names: Vec<String> = sh.marks.get(&e.path).map(|m| m.emblems.clone()).unwrap_or_default();
    if e.is_dir && sh.shares.iter().any(|s| s.path == e.path) {
        names.insert(0, "emblem-shared".into());
    }
    if e.link {
        names.push(if e.broken { "emblem-unreadable".into() } else { "emblem-symbolic-link".into() });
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
    resp.on_hover_text(tip)
}

fn sort_menu(ui: &mut Ui, sh: &mut Sh) {
    for by in SortBy::ALL {
        if ui.radio(sh.settings.sort == by, by.name()).clicked() {
            sh.settings.sort = by;
            sh.act(Action::Resort);
        }
    }
    ui.separator();
    if ui.checkbox(&mut sh.settings.descending, "Backwards").changed() | ui.checkbox(&mut sh.settings.folders_first, "Folders first").changed() {
        sh.act(Action::Resort);
    }
}

fn quality_menu(ui: &mut Ui, sh: &mut Sh) {
    ui.menu_button("Quality", |ui| {
        for (q, name) in [(0u8, "Smaller files"), (1, "Balanced"), (2, "Best quality")] {
            if ui.radio(sh.settings.quality == q, name).clicked() {
                sh.settings.quality = q;
                sh.act(Action::Save);
            }
        }
    });
}

fn target_button(ui: &mut Ui, t: &Target) -> bool {
    match &t.missing {
        None => ui.button(&t.label).clicked(),
        Some(why) => {
            // (greyed, and it says why when pointed at: the menu stays narrow)
            ui.add_enabled(false, egui::Button::new(&t.label)).on_disabled_hover_text(why);
            false
        }
    }
}

fn group_label(ui: &mut Ui, sh: &Sh, text: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text).size(11.0).color(sh.theme.dim));
}

fn kind_words(kind: Kind, n: usize) -> String {
    let w = match kind {
        Kind::Audio => "sound file",
        Kind::Video => "video",
        Kind::Image => "picture",
        _ => "document",
    };
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

/// Properties → Rights: who may read and change them (owner, group, everyone else), the group,
/// running a file as a program, and the same for everything inside a folder
fn props_rights(ui: &mut Ui, t: &Theme, e: &[Entry], act: &mut Option<Action>) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Some(m) = e.first().and_then(|x| std::fs::metadata(&x.path).ok()) else { return };
    let mode = m.permissions().mode();
    let mine = m.uid() == unsafe { libc::geteuid() } || unsafe { libc::geteuid() } == 0;
    let dirs = e.iter().all(|x| x.is_dir);
    let any_dir = e.iter().any(|x| x.is_dir);
    ui.label(egui::RichText::new(format!("Owner: {}{}", util::user_name(m.uid()), if mine { "" } else { "  (not you: only they can change this)" })).color(t.dim));
    // (a link: its rights are the rights of what it points to, which can be anywhere: a link put in a
    // shared folder to your ~/.ssh, its rights "changed" here, opened your keys to everyone)
    if let Some(link) = e.iter().find(|x| std::fs::symlink_metadata(&x.path).is_ok_and(|m| m.file_type().is_symlink())) {
        let to = std::fs::read_link(&link.path).map(|p| p.display().to_string()).unwrap_or_default();
        ui.label(egui::RichText::new(format!("“{}” is a link to {to}: its rights are that one's. Open that to change them.", link.name)).color(t.dim));
        return;
    }
    // (0 none, 1 read, 2 read and change)
    let level = |shift: u32| -> usize {
        let b = (mode >> shift) & 7;
        if b & 2 != 0 { 2 } else if b & 4 != 0 { 1 } else { 0 }
    };
    let words: [&str; 3] = if dirs { ["Nothing", "See what is in it", "See and change what is in it"] } else { ["Nothing", "Read it", "Read and change it"] };
    let set_all = |shift: u32, lvl: usize, act: &mut Option<Action>| {
        for x in e {
            let Ok(m) = std::fs::metadata(&x.path) else { continue };
            let old = m.permissions().mode();
            let bits: u32 = match (lvl, x.is_dir) {
                (0, _) => 0,
                (1, false) => 4,
                (2, false) => 6,
                (1, true) => 5,
                _ => 7,
            };
            let keep_x = if x.is_dir { 0 } else { (old >> shift) & 1 };
            let new = (old & !(7 << shift)) | ((bits | keep_x) << shift);
            if let Err(err) = std::fs::set_permissions(&x.path, std::fs::Permissions::from_mode(new)) {
                *act = Some(Action::Toast(format!("Couldn't change it: {err}")));
                return;
            }
        }
    };
    ui.add_enabled_ui(mine, |ui| {
        egui::Grid::new("rights").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            for (label, shift) in [("The owner", 6u32), ("The group", 3), ("Everyone else", 0)] {
                ui.label(egui::RichText::new(label).color(t.dim));
                let now = level(shift);
                egui::ComboBox::from_id_salt(("right", shift)).width(220.0).selected_text(words[now]).show_ui(ui, |ui| {
                    for (k, w) in words.iter().enumerate() {
                        if ui.selectable_label(k == now, *w).clicked() && k != now {
                            set_all(shift, k, act);
                        }
                    }
                });
                ui.end_row();
            }
            ui.label(egui::RichText::new("Which group").color(t.dim));
            let groups = util::my_groups();
            egui::ComboBox::from_id_salt("group").width(220.0).selected_text(util::group_name(m.gid())).show_ui(ui, |ui| {
                for (g, name) in &groups {
                    if ui.selectable_label(*g == m.gid(), name).clicked() && *g != m.gid() {
                        for x in e {
                            if let Err(err) = std::os::unix::fs::chown(&x.path, None, Some(*g)) {
                                *act = Some(Action::Toast(format!("Couldn't change the group: {err}")));
                                break;
                            }
                        }
                    }
                }
            });
            ui.end_row();
        });
        if !any_dir {
            let mut exec = mode & 0o100 != 0;
            if ui.checkbox(&mut exec, "Can be run as a program").changed() {
                for x in e {
                    if let Ok(m) = std::fs::metadata(&x.path) {
                        let mode = m.permissions().mode();
                        let new = if exec { mode | ((mode & 0o444) >> 2) | 0o100 } else { mode & !0o111 };
                        if let Err(err) = std::fs::set_permissions(&x.path, std::fs::Permissions::from_mode(new)) {
                            *act = Some(Action::Toast(format!("Couldn't change it: {err}")));
                        }
                    }
                }
            }
        }
        if any_dir {
            ui.add_space(4.0);
            if ui.button("The same for everything inside").on_hover_text("Files get read/change as set here (programs stay programs); folders can also be opened").clicked() {
                let f = |shift: u32| -> u32 { (match level(shift) { 0 => 0, 1 => 4, _ => 6 }) << shift };
                let d = |shift: u32| -> u32 { (match level(shift) { 0 => 0, 1 => 5, _ => 7 }) << shift };
                let files = f(6) | f(3) | f(0);
                let folders = d(6) | d(3) | d(0);
                *act = Some(Action::SetRights(e.iter().map(|x| x.path.clone()).collect(), files, folders, true));
            }
        }
    });
    let bits: String = (0..9).map(|i| if mode & (0o400 >> i) != 0 { ['r', 'w', 'x'][i % 3] } else { '-' }).collect();
    ui.label(egui::RichText::new(format!("{bits}  ({:o})", mode & 0o777)).size(12.0).color(t.dim).monospace());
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
    ui.menu_button("Send to", |ui| {
        ui.set_min_width(190.0);
        let desk = places::user_dir("DESKTOP", "Desktop");
        if desk.is_dir() && ui.button("Desktop (as a link)").clicked() {
            sh.act(Action::MakeLinks(paths.to_vec(), desk));
            ui.close();
        }
        let drives: Vec<(String, PathBuf)> = sh.drives.iter().filter(|d| d.removable).filter_map(|d| Some((d.name.clone(), d.mount.clone()?))).collect();
        for (name, at) in drives {
            if ui.button(format!("{name} (a copy)")).clicked() {
                sh.act(Action::Transfer { sources: paths.to_vec(), dest: at, moving: false });
                ui.close();
            }
        }
        let files_only = paths.iter().all(|p| p.is_file());
        if util::has("xdg-email") && ui.add_enabled(files_only, egui::Button::new("Mail…")).on_disabled_hover_text("Only files can go by mail").clicked() {
            sh.act(Action::SendMail(paths.to_vec()));
            ui.close();
        }
        if ["blueman-sendto", "bluetooth-sendto"].iter().any(|t| util::has(t)) && ui.add_enabled(files_only, egui::Button::new("Bluetooth device…")).clicked() {
            sh.act(Action::SendBluetooth(paths.to_vec()));
            ui.close();
        }
    });
}

/// a highlight colour behind them
fn highlight_menu(ui: &mut Ui, sh: &mut Sh, paths: &[PathBuf]) {
    let now = paths.first().and_then(|p| sh.marks.get(p)).and_then(|m| m.colour.clone());
    ui.menu_button("Highlight", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(200.0);
            for (name, [r, g, b]) in crate::marks::COLOURS {
                let c = Color32::from_rgb(r, g, b);
                let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                ui.painter().circle_filled(rect.center(), if resp.hovered() { 10.5 } else { 9.0 }, c);
                if now.as_deref() == Some(name) {
                    ui.painter().circle_stroke(rect.center(), 10.5, Stroke::new(2.0, sh.theme.text));
                }
                if resp.on_hover_text(name).clicked() {
                    sh.act(Action::Highlight(paths.to_vec(), Some(name.to_string())));
                    ui.close();
                }
            }
        });
        if ui.add_enabled(now.is_some(), egui::Button::new("No highlight")).clicked() {
            sh.act(Action::Highlight(paths.to_vec(), None));
            ui.close();
        }
    });
}

/// your own menu items that are for these
fn custom_items(ui: &mut Ui, sh: &mut Sh, sel: &[Entry], dir: &Path) {
    let fit: Vec<(usize, String)> = sh.customs.iter().enumerate().filter(|(_, c)| c.fits(sel)).map(|(i, c)| (i, c.name.clone())).collect();
    if fit.is_empty() {
        return;
    }
    ui.separator();
    let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
    for (i, name) in fit {
        if ui.button(name).clicked() {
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
    ui.menu_button(format!("Git ({})", repo.branch), |ui| {
        ui.set_min_width(200.0);
        if !paths.is_empty() {
            if ui.add_enabled(!changed.is_empty(), egui::Button::new("Add to the next commit")).clicked() {
                sh.act(Action::Git(root.clone(), crate::git::Cmd::Add(changed.clone())));
                ui.close();
            }
            if ui.add_enabled(!changed.is_empty(), egui::Button::new(egui::RichText::new("Take the changes back…").color(sh.theme.error))).clicked() {
                sh.act(Action::GitRestoreAsk(root.clone(), changed.clone()));
                ui.close();
            }
            if ui.add_enabled(!changed.is_empty(), egui::Button::new("Show the changes")).clicked() {
                let files: Vec<String> = changed.iter().map(|p| util::shell_quote(&p.strip_prefix(&root).unwrap_or(p).to_string_lossy())).collect();
                sh.act(Action::GitTerminal(root.clone(), format!("--no-pager diff HEAD -- {}", files.join(" "))));
                ui.close();
            }
            if ui.button("History of these").clicked() {
                let files: Vec<String> = paths.iter().map(|p| util::shell_quote(&p.strip_prefix(&root).unwrap_or(p).to_string_lossy())).collect();
                sh.act(Action::GitTerminal(root.clone(), format!("log --stat -n 30 -- {}", files.join(" "))));
                ui.close();
            }
            ui.separator();
        }
        if ui.add_enabled(repo.changed > 0, egui::Button::new("Commit…")).clicked() {
            sh.act(Action::GitCommitAsk(root.clone()));
            ui.close();
        }
        if ui.button("Pull").clicked() {
            sh.act(Action::Git(root.clone(), crate::git::Cmd::Pull));
            ui.close();
        }
        if ui.button("Push").clicked() {
            sh.act(Action::Git(root.clone(), crate::git::Cmd::Push));
            ui.close();
        }
        if ui.button("Status").clicked() {
            sh.act(Action::GitTerminal(root.clone(), "status".into()));
            ui.close();
        }
        if ui.button("History").clicked() {
            sh.act(Action::GitTerminal(root.clone(), "log --oneline --graph --decorate -n 60".into()));
            ui.close();
        }
    });
}

/// "New from a template": the files in ~/Templates (its folders as their own menus)
fn templates_menu(ui: &mut Ui, sh: &mut Sh, id: PaneId) {
    let dir = places::user_dir("TEMPLATES", "Templates");
    fn list(d: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect()).unwrap_or_default();
        v.sort_by(|a, b| util::natural_cmp(&a.file_name().unwrap_or_default().to_string_lossy(), &b.file_name().unwrap_or_default().to_string_lossy()));
        v
    }
    fn items(ui: &mut Ui, sh: &mut Sh, id: PaneId, d: &Path, depth: u32) {
        for p in list(d).into_iter().take(60) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if p.is_dir() && depth < 3 {
                ui.menu_button(name, |ui| items(ui, sh, id, &p, depth + 1));
            } else if ui.button(util::split_ext(&name).0).clicked() {
                sh.act(Action::FromTemplate(id, p.clone()));
                ui.close();
            }
        }
    }
    ui.menu_button("New from a template", |ui| {
        ui.set_min_width(180.0);
        if list(&dir).is_empty() {
            ui.label(egui::RichText::new(format!("No templates yet: files put in {} show here", util::tilde(&dir))).size(12.0).color(sh.theme.dim));
            if dir.is_dir() && ui.button("Open the templates folder").clicked() {
                sh.act(Action::NewTab(Place::Dir(dir.clone())));
                ui.close();
            }
        } else {
            items(ui, sh, id, &dir, 0);
        }
    });
}

/// the menu on what is selected
fn item_menu(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let sel = pane.selection();
    if sel.is_empty() {
        return;
    }
    ui.set_min_width(210.0);
    let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
    let one = sel.len() == 1;
    if pane.place == Place::Trash {
        if ui.button("Put back").clicked() {
            sh.act(Action::Restore(sel.clone()));
            ui.close();
        }
        if ui.button("Delete for good…").clicked() {
            sh.act(Action::PurgeAsk(sel.clone()));
            ui.close();
        }
        ui.separator();
        if ui.button("Properties").clicked() {
            sh.act(Action::Properties(sel));
            ui.close();
        }
        return;
    }
    // (from all over (Recent, Starred, a search below): what is made goes beside the first)
    let mixed = pane.mixed();
    let Some(dir) = pane.place.dir().map(Path::to_path_buf).filter(|_| !mixed).or_else(|| paths[0].parent().map(Path::to_path_buf)) else { return };
    if ui.add(egui::Button::new("Open").shortcut_text(hint(sh, "open"))).clicked() {
        sh.act(Action::Open(id, sel.clone()));
        ui.close();
    }
    if one && ui.add(egui::Button::new("Quick look").shortcut_text(hint(sh, "look"))).clicked() {
        sh.act(Action::Look(id));
        ui.close();
    }
    if one && mixed && ui.button("Open the folder it's in").clicked() {
        sh.act(Action::Reveal(id, paths[0].clone()));
        ui.close();
    }
    let (apps, mime_type, targets) = {
        let m = sh.menu_for(&sel);
        (m.apps.clone(), m.mime.clone(), m.targets.clone())
    };
    if !mime_type.is_empty() {
        ui.menu_button("Open with", |ui| {
            for a in &apps {
                if ui.button(&a.name).clicked() {
                    sh.act(Action::OpenWith(a.id.clone(), paths.clone()));
                    ui.close();
                }
            }
            if !apps.is_empty() {
                ui.separator();
            }
            if ui.button("Another app…").clicked() {
                sh.act(Action::OpenWithAsk(paths.clone(), mime_type.clone()));
                ui.close();
            }
        });
    }
    if one && sel[0].is_dir && ui.button("Open in a new tab").clicked() {
        sh.act(Action::NewTab(Place::Dir(paths[0].clone())));
        ui.close();
    }
    if one && sel[0].exec && !sel[0].is_dir && ui.button("Run").clicked() {
        sh.act(Action::Run(paths[0].clone()));
        ui.close();
    }
    ui.separator();
    if ui.add(egui::Button::new("Cut").shortcut_text(hint(sh, "cut"))).clicked() {
        sh.act(Action::Copy(paths.clone(), true));
        ui.close();
    }
    if ui.add(egui::Button::new("Copy").shortcut_text(hint(sh, "copy"))).clicked() {
        sh.act(Action::Copy(paths.clone(), false));
        ui.close();
    }
    if one && sel[0].is_dir && ui.button("Paste into it").clicked() {
        sh.act(Action::Paste(paths[0].clone()));
        ui.close();
    }
    if ui.add(egui::Button::new("Duplicate").shortcut_text(hint(sh, "duplicate"))).clicked() {
        sh.act(Action::Duplicate(paths.clone()));
        ui.close();
    }
    if ui.add(egui::Button::new(if one { "Copy its path" } else { "Copy their paths" }).shortcut_text(hint(sh, "copy_path"))).clicked() {
        sh.act(Action::CopyText(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")));
        ui.close();
    }
    if ui.add(egui::Button::new(if one { "Make a link" } else { "Make links" }).shortcut_text(hint(sh, "link"))).on_hover_text("A link to it beside it: opening the link opens it").clicked() {
        sh.act(Action::MakeLinks(paths.clone(), dir.clone()));
        ui.close();
    }
    send_menu(ui, sh, &paths);
    ui.separator();
    if ui.add(egui::Button::new(if one { "Rename" } else { "Rename them…" }).shortcut_text(hint(sh, "rename"))).clicked() {
        sh.act(if one { Action::Rename(id, paths[0].clone()) } else { Action::RenameMany(id, paths.clone()) });
        ui.close();
    }
    // converting
    let conv: Vec<&Target> = targets.iter().filter(|t| t.how != How::Pack).collect();
    let pack: Vec<&Target> = targets.iter().filter(|t| t.how == How::Pack).collect();
    if !conv.is_empty() {
        ui.menu_button("Convert to", |ui| {
            let mut last = None;
            for t in &conv {
                if last != Some(t.group) {
                    last = Some(t.group);
                    group_label(ui, sh, t.group.title());
                }
                if target_button(ui, t) {
                    sh.act(Action::Convert(paths.clone(), (*t).clone(), dir.clone()));
                    ui.close();
                }
            }
            ui.separator();
            quality_menu(ui, sh);
        });
    }
    if sel.iter().all(|e| e.kind == Kind::Archive && !e.is_dir) && ui.button("Extract here").clicked() {
        sh.act(Action::Extract(paths.clone(), dir.clone()));
        ui.close();
    }
    // (fonts: into your fonts folder, for the apps; not shown when they're all there already)
    if sel.iter().all(|e| !e.is_dir && crate::fonts::is_font(&e.path)) && !sel.iter().all(|e| crate::fonts::installed(&e.path)) {
        if ui.button(if one { "Install font" } else { "Install fonts" }).clicked() {
            sh.act(Action::InstallFonts(paths.clone()));
            ui.close();
        }
    }
    if sel.iter().all(|e| e.is_dir) {
        ui.menu_button("Convert what is inside", |ui| {
            let found = sh.inside_of(&paths, ui.ctx()).cloned();
            match found {
                None => {
                    ui.label("Looking inside…");
                }
                Some(f) if f.is_empty() => {
                    ui.label("Nothing inside to convert");
                }
                Some(f) => {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for (kind, n, exts) in &f {
                        ui.menu_button(format!("{} to", kind_words(*kind, *n)), |ui| {
                            for t in convert::targets_of_kind(*kind, exts).iter().filter(|t| *kind == Kind::Video || t.group != convert::Group::Audio || *kind == Kind::Audio) {
                                if target_button(ui, t) {
                                    sh.act(Action::ConvertInside(paths.clone(), *kind, t.clone()));
                                    ui.close();
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui.checkbox(&mut sh.settings.rest, "Bring the other files along").changed() {
                        sh.act(Action::Save);
                    }
                    quality_menu(ui, sh);
                }
            }
        });
    }
    if !pack.is_empty() {
        ui.menu_button("Compress to", |ui| {
            for t in &pack {
                if target_button(ui, t) {
                    sh.act(Action::Convert(paths.clone(), (*t).clone(), dir.clone()));
                    ui.close();
                }
            }
            ui.separator();
            quality_menu(ui, sh);
        });
    }
    ui.separator();
    if ui.add(egui::Button::new("Move to the trash").shortcut_text(hint(sh, "trash"))).clicked() {
        sh.act(Action::Trash(paths.clone()));
        ui.close();
    }
    if ui.add(egui::Button::new("Delete for good…").shortcut_text(hint(sh, "delete"))).clicked() {
        sh.act(Action::DeleteAsk(paths.clone()));
        ui.close();
    }
    ui.separator();
    highlight_menu(ui, sh, &paths);
    custom_items(ui, sh, &sel, &dir);
    git_menu(ui, sh, &dir, &paths);
    if one && sel[0].is_dir {
        if share_wanted(sh, &paths[0]) && ui.button(if sh.shares.iter().any(|s| s.path == paths[0]) { "Sharing…" } else { "Share on the network…" }).clicked() {
            sh.act(Action::ShareAsk(paths[0].clone()));
            ui.close();
        }
        if !sh.admin && ui.button("Open as administrator").on_hover_text("Asks for the password: the window opened can change anything").clicked() {
            sh.act(Action::OpenAsAdmin(paths[0].clone()));
            ui.close();
        }
    }
    let all_starred = paths.iter().all(|p| crate::recent::is_starred(&sh.stars, p));
    if ui.button(if all_starred { "Unstar" } else { "Star" }).clicked() {
        sh.act(Action::Star(paths.clone(), !all_starred));
        ui.close();
    }
    if pane.place == Place::Recent && ui.button("Take out of Recent").clicked() {
        sh.act(Action::ForgetRecent(paths.clone()));
        ui.close();
    }
    if one && sel[0].is_dir {
        let marked = sh.bookmarks.iter().any(|b| b.place == Place::Dir(paths[0].clone()));
        if ui.button(if marked { "Take out of the side bar" } else { "Add to the side bar" }).clicked() {
            sh.act(Action::Bookmark(paths[0].clone(), !marked));
            ui.close();
        }
    }
    if ui.add(egui::Button::new("Properties").shortcut_text(hint(sh, "properties"))).clicked() {
        sh.act(Action::Properties(sel));
        ui.close();
    }
}

/// the menu on the empty part of a folder
fn background_menu(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    ui.set_min_width(200.0);
    if pane.place == Place::Trash {
        if ui.add_enabled(!pane.entries.is_empty(), egui::Button::new("Empty the trash…")).clicked() {
            sh.act(Action::EmptyTrashAsk);
            ui.close();
        }
        return;
    }
    if matches!(pane.place, Place::Recent | Place::Starred) {
        if ui.button("Select everything").clicked() {
            pane.select_all();
            ui.close();
        }
        if pane.place == Place::Recent && ui.add_enabled(!pane.entries.is_empty(), egui::Button::new("Clear Recent…")).clicked() {
            sh.act(Action::ClearRecentAsk);
            ui.close();
        }
        return;
    }
    let Some(dir) = pane.place.dir().map(Path::to_path_buf) else { return };
    if ui.add(egui::Button::new("New folder").shortcut_text(hint(sh, "new_folder"))).clicked() {
        sh.act(Action::NewFolder(id));
        ui.close();
    }
    if ui.button("New file").clicked() {
        sh.act(Action::NewFile(id));
        ui.close();
    }
    templates_menu(ui, sh, id);
    ui.separator();
    if ui.add(egui::Button::new("Paste").shortcut_text(hint(sh, "paste"))).clicked() {
        sh.act(Action::Paste(dir.clone()));
        ui.close();
    }
    if ui.add(egui::Button::new("Select everything").shortcut_text(hint(sh, "select_all"))).clicked() {
        pane.select_all();
        ui.close();
    }
    if ui.add(egui::Button::new("Select by pattern…").shortcut_text(hint(sh, "select_pattern"))).clicked() {
        sh.act(Action::SelectPatternAsk(id));
        ui.close();
    }
    if ui.add(egui::Button::new("Invert the selection").shortcut_text(hint(sh, "invert"))).clicked() {
        sh.act(Action::Invert(id));
        ui.close();
    }
    ui.separator();
    if ui.add(egui::Button::new("Open a terminal here").shortcut_text(hint(sh, "terminal"))).clicked() {
        sh.act(Action::Terminal(dir.clone()));
        ui.close();
    }
    if ui.add(egui::Button::new("Copy this folder's path").shortcut_text(hint(sh, "copy_path"))).clicked() {
        sh.act(Action::CopyText(dir.to_string_lossy().into_owned()));
        ui.close();
    }
    if let Some(e) = crate::dir::entry_of(&dir) {
        custom_items(ui, sh, &[e], &dir);
    }
    git_menu(ui, sh, &dir, &[]);
    ui.menu_button("Sort by", |ui| sort_menu(ui, sh));
    if ui.checkbox(&mut sh.settings.hidden, "Show hidden files").changed() {
        sh.act(Action::Resort);
        ui.close();
    }
    // (the icons placed anywhere, as on a desktop)
    if sh.settings.view == View::Icons && !pane.mixed() {
        let mut free = sh.folders.get(&dir).is_some_and(|f| f.free);
        if ui.checkbox(&mut free, "Arrange freely").on_hover_text("Drag the icons anywhere in this folder; they stay where they are put").changed() {
            sh.act(Action::Arrange(dir.clone(), free));
        }
        if free && ui.button("Line them up again").clicked() {
            sh.act(Action::LineUp(dir.clone()));
            ui.close();
        }
    }
    ui.separator();
    if share_wanted(sh, &dir) && ui.button(if sh.shares.iter().any(|s| s.path == dir) { "Sharing…" } else { "Share this folder on the network…" }).clicked() {
        sh.act(Action::ShareAsk(dir.clone()));
        ui.close();
    }
    if !sh.admin && ui.button("Open as administrator").on_hover_text("Asks for the password: the window opened can change anything").clicked() {
        sh.act(Action::OpenAsAdmin(dir.clone()));
        ui.close();
    }
    if ui.button("Properties").clicked() {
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
    resp.context_menu(|ui| item_menu(ui, pane, sh, id));
}

/// the name being typed over, in place
fn rename_field(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, rect: Rect, center: bool, is_dir: bool) {
    let Some(r) = pane.rename.as_mut() else { return };
    let edit_id = Id::unique(("rename", id));
    let mut te = egui::TextEdit::singleline(&mut r.text).id(edit_id).desired_width(rect.width()).margin(vec2(4.0, 2.0)).font(FontId::proportional(13.0));
    if center {
        te = te.align(Align2::CENTER_CENTER);
    }
    let resp = ui.put(rect, te);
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
    if sh.settings.previews {
        // (a preview fades in over the icon when it is ready)
        let id = Id::unique(("preview", &e.path));
        if let Some((tex, size)) = sh.thumbs.get(ui.ctx(), e) {
            let shown = ui.ctx().animate_bool_with_time(id, true, 0.25);
            if shown < 1.0 {
                icon(ui, sh, &entry_icons(sh, e), rect, tint.gamma_multiply(1.0 - shown));
            }
            let k = (rect.width() / size.x).min(rect.height() / size.y);
            let r = Rect::from_center_size(rect.center(), size * k);
            let corner = CornerRadius::same((sh.theme.radius * 0.6).min(r.width().min(r.height()) / 4.0).min(12.0).round() as u8);
            ui.painter().add(egui::epaint::RectShape::filled(r, corner, tint.gamma_multiply(shown)).with_texture(tex, UV));
            return;
        }
        if matches!(e.kind, Kind::Image | Kind::Video) {
            ui.ctx().animate_bool_with_time(id, false, 0.25);
        }
    }
    icon(ui, sh, &entry_icons(sh, e), rect, tint);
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
    let k = ui.ctx().animate_bool_with_time(ui.scope_id().with("band-fade"), held, 0.14);
    if let Some(band) = pane.band_last.filter(|_| k > 0.0) {
        let t = &sh.theme;
        let on_screen = band.translate(origin.to_vec2());
        ui.painter().rect(on_screen, (t.radius * 0.5).min(8.0), alpha(t.accent, 0.14 * k), Stroke::new(1.0, alpha(t.accent, k)), StrokeKind::Inside);
    } else if !held {
        pane.band_last = None;
    }
    bg
}

/// things dropped on the empty part go into this folder
fn background_drop(ui: &Ui, pane: &Pane, sh: &mut Sh, bg: &Response) {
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
    let z = ui.ctx().animate_value_with_time(Id::unique("zoom"), sh.settings.zoom, 0.12);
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
        free_slots(n, &|i| at.get(&pane.entry(i).name).copied(), &grid, vec2(cw, ch))
    } else {
        Vec::new()
    };
    let total = if free { slots.iter().map(|r| r.bottom()).fold(0.0, f32::max) + 12.0 } else { rows as f32 * ch + 12.0 };
    let mut area = egui::ScrollArea::vertical().id_salt(("icons", id)).auto_shrink([false, false]).scroll_source(no_drag_scroll());
    if std::mem::take(&mut pane.to_top) {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show_viewport(ui, |ui, vp| {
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
            highlight(ui, sh, &e, rect);
            paint_back(ui, sh, rect, &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.center().x, rect.top() + 6.0 + z / 2.0), vec2(z, z));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, dir.as_deref(), &e, pic);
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
                resp.on_hover_text(if e.broken { "A link to something that is gone".to_string() } else { format!("A link to {}", std::fs::read_link(&e.path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()) });
            } else if pane.mixed() && resp.hovered() {
                resp.on_hover_text(format!("In {}", e.path.parent().map(util::tilde).unwrap_or_default()));
            }
        }
        // (arranged freely: what is dragged from here and let go here is put there)
        let placed = free && dir.as_ref().is_some_and(|d| {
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
                let delta = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos())).zip(start).map(|(a, b)| a - b).unwrap_or_default();
                let moved: Vec<(String, (f32, f32))> = (0..n).filter(|&i| p.0.contains(&pane.entry(i).path)).map(|i| {
                    let r = cell(i);
                    let r = r.expand(2.0);
                    (pane.entry(i).name.clone(), ((r.left() + delta.x).clamp(0.0, (width - cw).max(0.0)), (r.top() + delta.y).max(0.0)))
                }).collect();
                if !moved.is_empty() {
                    // (the rest stay where they are now: nothing slides into the place left)
                    let fixed = sh.folders.get(d).map(|f| f.at.clone()).unwrap_or_default();
                    let mut all: Vec<(String, (f32, f32))> = (0..n).filter(|&i| !p.0.contains(&pane.entry(i).path) && !fixed.contains_key(&pane.entry(i).name)).map(|i| {
                        let r = cell(i).expand(2.0);
                        (pane.entry(i).name.clone(), (r.left(), r.top()))
                    }).collect();
                    all.extend(moved);
                    sh.act(Action::Place(d.clone(), all));
                }
            }
        } else {
            background_drop(ui, pane, sh, &bg);
        }
        bg.context_menu(|ui| background_menu(ui, pane, sh, id));
    });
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
    let z = ui.ctx().animate_value_with_time(Id::unique("zoom"), sh.settings.zoom, 0.12);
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
    area.show_viewport(ui, |ui, vp| {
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
            highlight(ui, sh, &e, rect.shrink2(vec2(0.0, 1.0)));
            paint_back(ui, sh, rect.shrink2(vec2(0.0, 1.0)), &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.left() + 6.0 + ico / 2.0, rect.center().y), vec2(ico, ico));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, dir.as_deref(), &e, pic);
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
        bg.context_menu(|ui| background_menu(ui, pane, sh, id));
    });
}

fn list_view(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId) {
    let n = pane.shown.len();
    let t = sh.theme.clone();
    let trash = pane.place == Place::Trash;
    let mixed = pane.mixed();
    let recent = pane.place == Place::Recent;
    let z = ui.ctx().animate_value_with_time(Id::unique("zoom"), sh.settings.zoom, 0.12);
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
    for (by, label, w, right) in [(SortBy::Name, "Name", name_w + 12.0, false), (SortBy::Size, "Size", size_w, true), (SortBy::Modified, if trash { "Deleted" } else if recent { "Opened" } else { "Modified" }, date_w, false), (SortBy::Type, if trash { "Was in" } else if mixed { "In" } else { "Type" }, type_w, false)] {
        if w <= 0.0 {
            continue;
        }
        let r = Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
        let resp = ui.interact(r, ui.scope_id().with(("head", label)), Sense::click());
        let on = sh.settings.sort == by;
        let text = if on { format!("{label} {}", if sh.settings.descending { "↓" } else { "↑" }) } else { label.to_string() };
        let color = if on || resp.hovered() { t.text } else { t.dim };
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
    area.show_viewport(ui, |ui, vp| {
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
            highlight(ui, sh, &e, rect.shrink2(vec2(0.0, 1.0)));
            paint_back(ui, sh, rect.shrink2(vec2(0.0, 1.0)), &look, resp.hovered(), resp.id);
            let pic = Rect::from_center_size(pos2(rect.left() + 8.0 + ico / 2.0, rect.center().y), vec2(ico, ico));
            paint_picture(ui, sh, &e, pic, look.faded);
            star_badge(ui, sh, &e, pic);
            badges(ui, sh, pane.place.dir(), &e, pic);
            let cy = rect.center().y;
            let name_x = pic.right() + 8.0;
            let color = if look.faded { t.dim } else { t.text };
            if pane.rename.as_ref().is_some_and(|r| r.path == e.path) {
                rename_field(ui, pane, sh, id, Rect::from_min_size(pos2(name_x - 4.0, cy - 11.0), vec2((name_w - ico - 8.0).max(80.0), 22.0)), false, e.is_dir);
            } else {
                line(ui, pos2(name_x, cy), &e.name, 13.0, color, name_w - ico - 10.0, Align2::LEFT_CENTER);
            }
            let mut x = rect.left() + name_w + 12.0;
            let things = |c: u32| format!("{c} thing{}", if c == 1 { "" } else { "s" });
            // (a folder: how much it holds all the way down, once it is added up)
            let total = (e.is_dir && !trash && sh.settings.folder_sizes).then(|| sh.sizes.get(&e.path, e.mtime)).flatten();
            let size = match (e.is_dir, total) {
                (true, Some(t)) => format!("{}{}", if t.more { "> " } else { "" }, util::size_text(t.bytes)),
                (true, None) => e.count.map(things).unwrap_or_default(),
                (false, _) => util::size_text(e.size),
            };
            line(ui, pos2(x + size_w - 10.0, cy), &size, 12.5, t.dim, size_w, Align2::RIGHT_CENTER);
            x += size_w;
            line(ui, pos2(x + 6.0, cy), &util::time_text(if recent && e.used > 0 { e.used } else { e.mtime }), 12.5, t.dim, date_w - 8.0, Align2::LEFT_CENTER);
            x += date_w;
            if type_w > 0.0 {
                let said = if trash { e.origin.as_ref().and_then(|o| o.parent()).map(util::tilde).unwrap_or_default() } else if mixed { e.path.parent().map(util::tilde).unwrap_or_default() } else if e.is_dir { "Folder".to_string() } else { mime::db().describe(&e.mime, &e.name) };
                line(ui, pos2(x + 6.0, cy), &said, 12.5, t.dim, type_w - 10.0, Align2::LEFT_CENTER);
            }
            item_events(ui, pane, sh, id, i, &e, &resp);
        }
        background_drop(ui, pane, sh, &bg);
        bg.context_menu(|ui| background_menu(ui, pane, sh, id));
    });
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
            "Looking…".into()
        } else if pane.search.is_some() {
            format!("Nothing here or in its folders matches “{}”", pane.filter.trim())
        } else if !pane.filter.is_empty() {
            format!("Nothing here matches “{}”", pane.filter)
        } else if pane.place == Place::Trash {
            "The trash is empty".into()
        } else if pane.place == Place::Recent {
            "Nothing was opened lately".into()
        } else if pane.place == Place::Starred {
            "Nothing is starred yet: right-click a file or folder, then Star".into()
        } else if !pane.entries.is_empty() {
            "Only hidden files here (Ctrl+H shows them)".into()
        } else {
            "This folder is empty".into()
        };
        let rect = ui.available_rect_before_wrap();
        let bg = ui.interact(rect, ui.scope_id().with(("empty", id)), Sense::click());
        if bg.clicked() {
            sh.act(Action::Focus(id));
        }
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, said, FontId::proportional(14.0), t.dim);
        background_drop(ui, pane, sh, &bg);
        if pane.error.is_none() {
            bg.context_menu(|ui| background_menu(ui, pane, sh, id));
        }
        return;
    }
    match sh.settings.view {
        View::Icons => icons_view(ui, pane, sh, id),
        View::List => list_view(ui, pane, sh, id),
        View::Compact => compact_view(ui, pane, sh, id),
    }
}

/// the path as steps to click (a click beside them: type a path)
fn path_bar(ui: &mut Ui, pane: &mut Pane, sh: &mut Sh, id: PaneId, rect: Rect) {
    let t = sh.theme.clone();
    let r = round(&t, rect.height());
    let typing = pane.edit_path.is_some();
    let edge = if typing { Stroke::new(t.frame.max(1.0), alpha(t.accent, 0.8)) } else if t.frame > 0.0 { card_stroke(&t) } else { Stroke::NONE };
    ui.painter().rect(rect, r, if typing { t.raised } else { t.bg }, edge, StrokeKind::Inside);
    if let Some((text, fresh)) = pane.edit_path.as_mut() {
        let resp = ui.put(rect.shrink2(vec2(12.0, 3.0)), egui::TextEdit::singleline(text).id(Id::unique(("path", id))).frame(egui::Frame::NONE).desired_width(rect.width() - 24.0).hint_text("A folder: ~/Music, /mnt/games…"));
        if *fresh {
            *fresh = false;
            resp.request_focus();
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), resp.id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), resp.id);
        } else if resp.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
                let typed = text.trim();
                sh.act(Action::Go(id, Place::Dir(util::path_of_uri(typed).unwrap_or_else(|| util::expand(typed)))));
            }
            pane.edit_path = None;
        }
        return;
    }
    let back = ui.interact(rect, Id::unique(("pathbar", id)), Sense::click());
    // the steps: Home › Music › Album, or / › mnt › games
    let mut steps: Vec<(String, Option<PathBuf>)> = Vec::new();
    match &pane.place {
        Place::Trash | Place::Recent | Place::Starred => steps.push((pane.place.title(), None)),
        Place::Dir(d) => {
            let home = util::home();
            let (mut at, rest) = match d.strip_prefix(&home) {
                Ok(r) if !home.as_os_str().is_empty() => {
                    steps.push(("Home".into(), Some(home.clone())));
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
        ui.painter().text(pos2(x + 6.0, rect.center().y), Align2::LEFT_CENTER, "…", font.clone(), t.dim);
        x += 22.0;
    }
    let last = steps.len() - 1;
    for (i, (name, path)) in steps.iter().enumerate().skip(from) {
        let w = widths[i].min(room.max(60.0));
        let r2 = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(w, rect.height() - 6.0));
        let resp = ui.interact(r2, Id::unique(("crumb", id, i)), Sense::click());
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
    icon(ui, sh, &names_all, pic, Color32::WHITE);
    line(ui, pos2(pic.right() + 8.0, rect.center().y), name, 13.0, t.text, (rect.right() - pic.right() - 12.0).max(10.0), Align2::LEFT_CENTER);
    let on_arrow = resp.interact_pointer_pos().is_some_and(|p| p.x < arrow.right() + 2.0);
    if resp.clicked() {
        if on_arrow {
            if open {
                sh.tree.open.remove(dir);
            } else {
                sh.tree.open.insert(dir.to_path_buf());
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
    resp.on_hover_text(util::tilde(dir)).context_menu(|ui| {
        if ui.button("Open in a new tab").clicked() {
            sh.act(Action::NewTab(Place::Dir(d2.clone())));
            ui.close();
        }
    });
    if open && depth < 16 {
        let hidden = sh.settings.hidden;
        let ctx = ui.ctx().clone();
        match sh.tree.kids_of(dir, hidden, &ctx) {
            Some(v) => {
                for k in v.iter().take(400) {
                    let n = k.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    tree_ui(ui, sh, id, here, k, &n, &[], depth + 1, here_row);
                }
            }
            None => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                egui::Spinner::new().size(12.0).color(t.dim).paint_at(ui, Rect::from_center_size(pos2(r.left() + 6.0 + (depth + 1) as f32 * 14.0 + 26.0, r.center().y), vec2(12.0, 12.0)));
            }
        }
    }
}

fn side_row(ui: &mut Ui, sh: &mut Sh, icons: &[String], name: &str, active: bool, dim: bool) -> Response {
    let t = sh.theme.clone();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), SIDE_ROW), Sense::click());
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
    icon(ui, sh, icons, pic, if dim { Color32::WHITE.gamma_multiply(0.5) } else { Color32::WHITE });
    line(ui, pos2(pic.right() + 10.0, rect.center().y), name, 13.5, if dim { t.dim } else { t.text }, rect.right() - pic.right() - 18.0, Align2::LEFT_CENTER);
    resp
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
            egui::Shape::rect_filled(line, CornerRadius::same(2), mark.gamma_multiply(shown)),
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
            egui::Shape::rect_filled(mark_rect, CornerRadius::same(2), mark.gamma_multiply(shown)),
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
            let kind = if d.removable { "plugged in" } else { "inside the computer" };
            let about = if d.at.is_empty() { kind.to_string() } else { format!("{kind} · mounted at {}", d.at) };
            (d.id.clone(), d.name.clone(), about)
        })
        .collect();
    for (id, name) in &s.automount_only {
        if !rows.iter().any(|r| &r.0 == id) {
            rows.push((id.clone(), name.clone(), "not plugged in now".into()));
        }
    }
    ui.indent("pick-drives", |ui| {
        if rows.is_empty() {
            ui.label(egui::RichText::new("No drives to pick: plug one in and it shows here.").size(12.0).color(t.dim));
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
            ui.label(egui::RichText::new("Drives inside the computer also need \"Mount the computer's other drives at login\".").size(11.5).color(t.dim));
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
    let k = ease(ui.ctx().animate_bool_with_time(resp.id.with("on"), *on, 0.18));
    let track = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(42.0, 24.0));
    let off_fill = mix(t.bg, t.text, if t.dark { 0.18 } else { 0.22 });
    ui.painter().rect_filled(track, round(t, 24.0), mix(off_fill, t.accent, k).gamma_multiply(dim));
    let x = egui::lerp(track.left() + 12.0..=track.right() - 12.0, k);
    let knob = mix(mix(t.text, t.bg, 0.1), t.on_accent, k).gamma_multiply(dim);
    // (pressed: the knob stretches a little, as switches do)
    let stretch = if resp.is_pointer_button_down_on() { 4.0 } else { 0.0 };
    let kr = Rect::from_center_size(pos2(x, track.center().y), vec2(17.0 + stretch, 17.0));
    ui.painter().rect_filled(kr, round(t, 17.0), knob);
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
    let x = ui.ctx().animate_value_with_time(id.with("x"), now as f32 * seg, 0.2);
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
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *n, FontId::proportional(13.0), c);
    }
    picked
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
        .corner_radius(if t.radius < 1.0 { 0 } else { (t.radius + 4.0).min(24.0).round() as u8 })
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

/// Settings (the menu, Ctrl+,): how Strata looks and behaves, and the drives
fn settings_page(ui: &mut Ui, sh: &mut Sh) {
    let t = sh.theme.clone();
    ui.label(egui::RichText::new("Settings").size(19.0));
    let tall = ui.ctx().content_rect().height() * 0.7;
    egui::ScrollArea::vertical().max_height(tall).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(ui.available_width() - 10.0);
        let s = &mut sh.settings;
        let mut acts: Vec<Action> = Vec::new();
        section(ui, &t, "Look", |ui| {
            labelled(ui, "Colours", |ui| {
                egui::ComboBox::from_id_salt("colours").selected_text(s.colours.name()).show_ui(ui, |ui| {
                    for c in Colours::ALL {
                        if ui.selectable_label(s.colours == c, c.name()).clicked() {
                            acts.push(Action::Colours(c));
                        }
                    }
                });
            });
            ui.label(egui::RichText::new(format!("Now: {}   ·   Icons: {}", t.from, sh.icons.theme)).size(11.5).color(t.dim));
            ui.add_space(2.0);
            ui.label("Show folders as");
            let now = match s.view { View::Icons => 0, View::List => 1, View::Compact => 2 };
            if let Some(i) = segments(ui, &t, Id::unique("set-view"), &["Icons", "A list", "Compact"], now) {
                s.view = [View::Icons, View::List, View::Compact][i];
                acts.push(Action::Save);
            }
            ui.add_space(2.0);
            if switch(ui, &t, &mut s.per_folder, "Each folder remembers its own view", "Icons or a list, the size and the order, as last shown in it (the ones above are for the rest)", true)
                | switch(ui, &t, &mut s.previews, "Previews", "Pictures and videos show what is in them", true)
                | switch(ui, &t, &mut s.sidebar_shown, &format!("Side bar{}", paren(&crate::keys::hint(&s.keys, "sidebar"))), "Places, bookmarks and drives", true)
                | switch(ui, &t, &mut s.side_tree, "Folder tree in the side bar", "A Folders part under the places: every folder, opened one inside another", true)
                | switch(ui, &t, &mut s.info, &format!("Details panel{}", paren(&crate::keys::hint(&s.keys, "details"))), "What is selected, at the right", true)
                | switch(ui, &t, &mut s.restore_tabs, "Open the tabs from last time", "Starting Strata on its own opens the folders that were open when it closed", true)
            {
                acts.push(Action::Save);
            }
            ui.add_space(2.0);
            ui.label("Dates");
            let now = crate::util::now();
            let shown: Vec<String> = (0..4u8).map(|k| {
                let was = crate::util::DATE_STYLE.swap(k, Ordering::Relaxed);
                let x = util::time_text(now - 3 * 86400);
                crate::util::DATE_STYLE.store(was, Ordering::Relaxed);
                x
            }).collect();
            for (k, kind) in ["Short", "ISO", "Long", "Your language's"].iter().enumerate() {
                if ui.radio(s.date_style.min(3) as usize == k, format!("{kind}:  {}", shown[k])).clicked() {
                    s.date_style = k as u8;
                    acts.push(Action::Save);
                }
            }
        });
        section(ui, &t, "Status bar", |ui| {
            if switch(ui, &t, &mut s.status_size, "Size", "Of what is selected", true)
                | switch(ui, &t, &mut s.status_bytes, "The size in bytes too", "1.2 MB (1 234 567 bytes)", s.status_size)
                | switch(ui, &t, &mut s.status_type, "Type", "What kind of file it is", true)
                | switch(ui, &t, &mut s.status_date, "Date", "When it was changed", true)
            {
                acts.push(Action::Save);
            }
        });
        section(ui, &t, "Toolbar", |ui| {
            ui.label(egui::RichText::new("The buttons beside the path (going places at the left, the rest at the right). The arrows change their order.").size(12.0).color(t.dim));
            let mut order: Vec<&str> = s.tools.iter().filter_map(|x| crate::settings::TOOLS.iter().find(|(k, _)| k == x).map(|(k, _)| *k)).collect();
            for (k, _) in crate::settings::TOOLS {
                if !order.contains(&k) {
                    order.push(k);
                }
            }
            let mut changed: Option<Vec<String>> = None;
            for (i, key) in order.iter().enumerate() {
                let label = crate::settings::TOOLS.iter().find(|(k, _)| k == key).map(|(_, l)| *l).unwrap_or(key);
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
                let _ = i;
            }
            if let Some(v) = changed {
                s.tools = v;
                acts.push(Action::Save);
            }
            if ui.button("As they were").clicked() {
                s.tools = crate::settings::TOOLS_SHOWN.iter().map(|x| x.to_string()).collect();
                acts.push(Action::Save);
            }
        });
        section(ui, &t, "Files", |ui| {
            labelled(ui, "Sort by", |ui| {
                egui::ComboBox::from_id_salt("sort").selected_text(s.sort.name()).show_ui(ui, |ui| {
                    for by in SortBy::ALL {
                        if ui.selectable_label(s.sort == by, by.name()).clicked() {
                            s.sort = by;
                            acts.push(Action::Resort);
                        }
                    }
                });
            });
            if switch(ui, &t, &mut s.descending, "Backwards", "Z to A, biggest or newest first", true)
                | switch(ui, &t, &mut s.folders_first, "Folders first", "", true)
                | switch(ui, &t, &mut s.hidden, "Show hidden files", "The ones whose names start with a dot (Ctrl+H)", true)
            {
                acts.push(Action::Resort);
            }
            if switch(ui, &t, &mut s.single_click, "One click opens", "Instead of two", true) {
                acts.push(Action::Save);
            }
            if switch(ui, &t, &mut s.deep_search, "Search the folders inside too", "Ctrl+F finds what is in the folders below as well, not only in the one open", true)
                | switch(ui, &t, &mut s.folder_sizes, "Folder sizes in the list", "How much each folder holds, all the way down (added up in the background)", true)
            {
                acts.push(Action::Save);
            }
        });
        section(ui, &t, "Converting", |ui| {
            ui.label("Quality");
            if let Some(q) = segments(ui, &t, Id::unique("set-quality"), &["Smaller files", "Balanced", "Best"], s.quality as usize) {
                s.quality = q as u8;
                acts.push(Action::Save);
            }
            ui.add_space(2.0);
            if switch(ui, &t, &mut s.rest, "Bring the other files along", "Converting what is inside a folder: the files that aren't converted are copied too", true) {
                acts.push(Action::Save);
            }
        });
        let ok = sh.udisks.unwrap_or(false);
        section(ui, &t, "Drives", |ui| {
            if !ok {
                ui.label(egui::RichText::new("Mounting needs udisks (udisks2), which isn't here.").color(t.error).size(12.5));
            }
            if switch(ui, &t, &mut s.automount, "Mount drives when they're plugged in", "USB sticks, memory cards and other drives, as they come, and the ones in already when you log in", ok)
                | switch(ui, &t, &mut s.automount_internal, "Mount the computer's other drives at login", "The drives inside it that aren't mounted yet. Asks for your password", ok)
            {
                acts.push(Action::Automount);
            }
            if switch(ui, &t, &mut s.automount_pick, "Only the drives I pick", "The others are left for you to mount", ok && (s.automount || s.automount_internal)) {
                acts.push(Action::Save);
            }
            if ok && s.automount_pick && (s.automount || s.automount_internal) {
                pick_drives(ui, &t, s, &sh.pickable, &mut acts);
            }
            if switch(ui, &t, &mut s.automount_open, "Open a window for each drive plugged in", "", ok && s.automount)
                | switch(ui, &t, &mut s.autorun_photos, "Offer to copy a camera's photos", "A camera, a phone or its memory card: copied into Pictures when you say so", ok && s.automount)
                | switch(ui, &t, &mut s.autorun_video, "Play video discs", "A DVD or Blu-ray put in plays in mpv or VLC", ok && s.automount)
                | switch(ui, &t, &mut s.autorun_program, "Ask about a drive's own program", "A drive with an autorun program: you are asked before it runs (it never runs on its own)", ok && s.automount)
            {
                acts.push(Action::Save);
            }
            ui.label(egui::RichText::new("This goes on while you're logged in, with Strata closed too.").size(11.5).color(t.dim));
        });
        section(ui, &t, "Your own menu items", |ui| {
            customs_editor(ui, &t, &mut sh.customs, &mut sh.editing, &mut acts);
        });
        section(ui, &t, "Keys", |ui| {
            keys_editor(ui, &t, &mut sh.settings, &mut sh.recording, &mut acts);
        });
        for a in acts {
            sh.act(a);
        }
    });
}

/// " (keys)" after a name, when there are some
fn paren(k: &str) -> String {
    if k.is_empty() { String::new() } else { format!(" ({k})") }
}

/// Settings → Your own menu items: a name, a command, and what it is for
fn customs_editor(ui: &mut Ui, t: &Theme, all: &mut Vec<crate::actions::Custom>, editing: &mut Option<usize>, acts: &mut Vec<Action>) {
    ui.label(egui::RichText::new("They show in the right-click menu of the things they are for. In the command, %f is the file (%F all of them), %d its folder, %n its name (%N all the names).").size(12.0).color(t.dim));
    let mut changed = false;
    let mut remove = None;
    for (i, c) in all.iter_mut().enumerate() {
        if *editing == Some(i) {
            egui::Frame::new().fill(t.bg).corner_radius(round(t, 40.0)).inner_margin(10).show(ui, |ui| {
                egui::Grid::new(("custom", i)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Name").color(t.dim));
                    changed |= ui.add(egui::TextEdit::singleline(&mut c.name).hint_text("Make a GIF").desired_width(f32::INFINITY)).changed();
                    ui.end_row();
                    ui.label(egui::RichText::new("Command").color(t.dim));
                    changed |= ui.add(egui::TextEdit::singleline(&mut c.command).hint_text("ffmpeg -i %f %n.gif").desired_width(f32::INFINITY).font(egui::TextStyle::Monospace)).changed();
                    ui.end_row();
                    ui.label(egui::RichText::new("Names").color(t.dim));
                    changed |= ui.add(egui::TextEdit::singleline(&mut c.patterns).hint_text("*.mp4; *.mkv   (* is any)").desired_width(f32::INFINITY)).changed();
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("For").color(t.dim));
                    for (on, w) in [(&mut c.folders, "Folders"), (&mut c.text, "Text"), (&mut c.images, "Pictures"), (&mut c.audio, "Sound"), (&mut c.video, "Videos"), (&mut c.other, "Other files")] {
                        changed |= ui.checkbox(on, w).changed();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Done").clicked() {
                        *editing = None;
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("Remove").color(t.error))).clicked() {
                        remove = Some(i);
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(if c.name.is_empty() { "(no name)" } else { c.name.as_str() });
                ui.label(egui::RichText::new(&c.command).size(11.5).color(t.dim).monospace());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Change").clicked() {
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
    if ui.button("Add one").clicked() {
        all.push(crate::actions::Custom::default());
        *editing = Some(all.len() - 1);
        changed = true;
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
    ui.label(egui::RichText::new("Click a command's keys, then press the new ones (Escape: leave them, Backspace: none).").size(12.0).color(t.dim));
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
        let says = |n: &'static str| -> &'static str { crate::keys::COMMANDS.iter().find(|c| c.0 == n).map(|c| c.1).unwrap_or(n) };
        ui.label(egui::RichText::new(format!("{keys} is for both “{}” and “{}”: the first one gets it", says(a), says(b))).size(12.0).color(t.error));
    }
    egui::Grid::new("keys").num_columns(2).spacing([14.0, 3.0]).striped(true).show(ui, |ui| {
        for (name, says, _) in crate::keys::COMMANDS {
            ui.label(*says);
            let now = crate::keys::keys_text(&s.keys, name);
            let on = *recording == Some(*name);
            ui.horizontal(|ui| {
                let label = if on { "Press the keys…".to_string() } else if now.is_empty() { "(none)".to_string() } else { now.clone() };
                if ui.add(egui::Button::new(egui::RichText::new(label).monospace().size(12.0)).selected(on).min_size(vec2(170.0, 0.0))).clicked() {
                    *recording = if on { None } else { Some(*name) };
                }
                if s.keys.contains_key(*name) && ui.small_button("↺").on_hover_text("As it was").clicked() {
                    s.keys.remove(*name);
                    acts.push(Action::Save);
                }
            });
            ui.end_row();
        }
    });
    if !s.keys.is_empty() && ui.button("All as they were").clicked() {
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
            ui.painter().text(band.center(), Align2::CENTER_CENTER, "Administrator: whatever is changed here is changed for everyone", FontId::proportional(12.5), Color32::WHITE);
        }
        let t = self.sh.theme.clone();
        // (the window is the side bar's and the bars' colour; the folders and the details are
        // rounded cards on it)
        // (in the shell's style: its menus' background, material, effects and all (skin.rs))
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
        self.preview_ui(&ctx);
        self.dialogs(&ctx);
        self.toast_ui(&ctx);
        self.drag_badge(&ctx);
        self.drop_ask_ui(&ctx);
        // files dropped from another app (where the desktop passes them on): copied into this folder
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_absolute()).collect());
        if !dropped.is_empty() {
            let id = self.active();
            if let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) {
                self.sh.act(Action::Transfer { sources: dropped, dest: d, moving: false });
            }
        }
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
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(170.0);
                let n = sources.len();
                ui.label(egui::RichText::new(if n == 1 { "1 thing dropped".to_string() } else { format!("{n} things dropped") }).size(12.0).color(t.dim));
                if ui.button("Move here").clicked() {
                    self.sh.act(Action::Transfer { sources: sources.clone(), dest: dest.clone(), moving: true });
                    close = true;
                }
                if ui.button("Copy here").clicked() {
                    self.sh.act(Action::Transfer { sources: sources.clone(), dest: dest.clone(), moving: false });
                    close = true;
                }
                if ui.button("Link here").clicked() {
                    self.sh.act(Action::MakeLinks(sources.clone(), dest.clone()));
                    close = true;
                }
                ui.separator();
                if ui.button("Cancel").clicked() {
                    close = true;
                }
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
            for (i, s) in spots.iter().enumerate() {
                if i == fixed {
                    ui.add_space(8.0);
                }
                let on = here.as_ref() == Some(&s.place);
                let resp = side_row(ui, sh, &s.icons, &s.name, on, false);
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
                        Place::Trash => sh.act(Action::Trash(d.0.clone())),
                        Place::Dir(p) => drop_files(ui, sh, d.0.clone(), p.clone()),
                        Place::Starred => sh.act(Action::Star(d.0.clone(), true)),
                        Place::Recent => {}
                    }
                }
                resp.context_menu(|ui| {
                    if ui.button("Open in a new tab").clicked() {
                        sh.act(Action::NewTab(s.place.clone()));
                        ui.close();
                    }
                    if s.place == Place::Trash && ui.button("Empty the trash…").clicked() {
                        sh.act(Action::EmptyTrashAsk);
                        ui.close();
                    }
                    if let (true, Place::Dir(p)) = (s.bookmark, &s.place) {
                        if ui.button("Take out of the side bar").clicked() {
                            sh.act(Action::Bookmark(p.clone(), false));
                            ui.close();
                        }
                    }
                });
            }
            // (starred things, once there are any)
            if !sh.stars.is_empty() {
                let on = here == Some(Place::Starred);
                let resp = side_row(ui, sh, &[], "Starred", on, false);
                // (a star drawn: icon sets seldom have one)
                let lean = tween(ui.ctx(), resp.id.with("hover"), (resp.hovered() && !on) as u8 as f32, 0.16, OUT_CUBIC);
                star_shape(ui.painter(), pos2(resp.rect.left() + 20.0 + 3.0 * lean, resp.rect.center().y), 8.0, sh.theme.text, Color32::TRANSPARENT);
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
                    sh.act(Action::Star(d.0.clone(), true));
                }
            }
            // (the folder tree: home and the whole computer, opened down to where you are)
            if sh.settings.side_tree {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Folders").size(11.5).color(sh.theme.dim));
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
                for (root, name, icons) in [(home.clone(), "Home".to_string(), names(&["user-home", "folder-home", "folder"])), (PathBuf::from("/"), "Computer".to_string(), names(&["drive-harddisk-system", "computer", "drive-harddisk", "folder"]))] {
                    tree_ui(ui, sh, id, here_dir.as_deref(), &root, &name, &icons, 0, &mut here_row);
                }
            }
            if !sh.drives.is_empty() {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Drives").size(11.5).color(sh.theme.dim));
                });
            }
            for d in sh.drives.clone() {
                let icons = if d.removable { names(&["drive-removable-media", "media-removable", "drive-harddisk"]) } else { names(&["drive-harddisk", "drive-harddisk-system", "folder"]) };
                let active = d.mount.as_ref().is_some_and(|m| here.as_ref().and_then(|h| h.dir()).is_some_and(|h| if m == Path::new("/") { !sh.spots.iter().chain(sh.bookmarks.iter()).any(|s| s.place.dir().is_some_and(|x| h.starts_with(x))) && !sh.drives.iter().any(|o| o.mount.as_ref().is_some_and(|om| om != m && h.starts_with(om))) } else { h.starts_with(m) }));
                let resp = side_row(ui, sh, &icons, &d.name, active, d.mount.is_none());
                if active {
                    here_row = Some(resp.rect);
                }
                let can_eject = d.mount.as_ref().is_some_and(|m| m != Path::new("/")) && !d.device.is_empty();
                // (a mounted drive that can be let go has an eject button at its right; one being
                // mounted or let go, a spinner)
                let eject = Rect::from_center_size(pos2(resp.rect.right() - 16.0, resp.rect.center().y), vec2(24.0, 24.0));
                let mut ejected = false;
                let busy = !d.device.is_empty() && sh.drive_busy.as_deref() == Some(d.device.as_str());
                if busy {
                    egui::Spinner::new().size(14.0).color(sh.theme.dim).paint_at(ui, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)));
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
                if resp.hovered() {
                    let tip = match &d.mount {
                        Some(m) => match places::space(m) {
                            Some((free, whole)) => format!("{}\n{} free of {}", m.display(), util::size_text(free), util::size_text(whole)),
                            None => m.display().to_string(),
                        },
                        None => format!("{} (not mounted: a click mounts it)", d.device),
                    };
                    resp.on_hover_text(tip);
                }
            }
            // servers: the ones kept and the ones connected, and a way to connect to another
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Network").size(11.5).color(sh.theme.dim));
            });
            for sv in sh.servers.clone() {
                let active = sv.mount.as_ref().is_some_and(|m| here.as_ref().and_then(|h| h.dir()).is_some_and(|h| h.starts_with(m)));
                let resp = side_row(ui, sh, &names(&["folder-remote", "network-server", "network-workgroup", "folder"]), &sv.name, active, sv.mount.is_none());
                if active {
                    here_row = Some(resp.rect);
                }
                let busy = sh.net_busy.as_deref() == Some(sv.url.as_str());
                let eject = Rect::from_center_size(pos2(resp.rect.right() - 16.0, resp.rect.center().y), vec2(24.0, 24.0));
                if busy {
                    egui::Spinner::new().size(14.0).color(sh.theme.dim).paint_at(ui, Rect::from_center_size(eject.center(), vec2(14.0, 14.0)));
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
                resp.context_menu(|ui| {
                    if mounted {
                        if ui.button("Disconnect").clicked() {
                            sh.act(Action::Disconnect(url.clone()));
                            ui.close();
                        }
                    } else if ui.button("Connect…").clicked() {
                        sh.act(Action::ConnectAsk(url.clone()));
                        ui.close();
                    }
                    if ui.button(if kept { "Take out of the side bar" } else { "Keep in the side bar" }).clicked() {
                        sh.act(Action::KeepServer(url.clone(), !kept));
                        ui.close();
                    }
                });
            }
            let add = side_row(ui, sh, &names(&["network-server", "folder-remote", "network-workgroup", "folder"]), "Connect…", false, true);
            if add.clicked() {
                sh.act(Action::ConnectAsk(String::new()));
            }
            add.on_hover_text("Connect to a server: SFTP (SSH), SMB, FTP or WebDAV");
            let near = side_row(ui, sh, &names(&["network-workgroup", "network-wired", "network-server", "folder"]), "On the network…", false, true);
            if near.clicked() {
                sh.act(Action::NearbyAsk);
            }
            near.on_hover_text("The computers and drives nearby that share files");
            // Recent: at the bottom
            ui.add_space(10.0);
            let on = here == Some(Place::Recent);
            let resp = side_row(ui, sh, &names(&["document-open-recent", "folder-recent", "appointment-recent", "folder"]), "Recent", on, false);
            if on {
                here_row = Some(resp.rect);
            }
            if resp.clicked() {
                sh.act(Action::Go(id, Place::Recent));
            }
            if resp.middle_clicked() {
                sh.act(Action::NewTab(Place::Recent));
            }
            resp.context_menu(|ui| {
                if ui.button("Clear Recent…").clicked() {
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
        let (tabs, sh) = (&mut self.tabs, &mut self.sh);
        let pane = &mut tabs[id.0].panes[id.1];
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 2.0;
        // (the buttons, as Settings → Toolbar has them: going places at the left, the rest at the right)
        let tools = sh.settings.tools.clone();
        let nav = |t: &str| matches!(t, "back" | "forward" | "up" | "home" | "reload");
        let tip = |sh: &Sh, words: &str, cmd: &str| {
            let k = hint(sh, cmd);
            if k.is_empty() { words.to_string() } else { format!("{words} ({k})") }
        };
        for tool in tools.iter().filter(|t| nav(t)) {
            match tool.as_str() {
                "back" => {
                    if glyph(ui, sh, &["go-previous-symbolic", "go-previous"], &tip(sh, "Back", "back"), !pane.back.is_empty(), false).clicked() {
                        sh.act(Action::Back(id));
                    }
                }
                "forward" => {
                    if glyph(ui, sh, &["go-next-symbolic", "go-next"], &tip(sh, "Forward", "forward"), !pane.forward.is_empty(), false).clicked() {
                        sh.act(Action::Forward(id));
                    }
                }
                "up" => {
                    if glyph(ui, sh, &["go-up-symbolic", "go-up"], &tip(sh, "Up a folder", "up"), pane.place.dir().is_some_and(|d| d.parent().is_some()) || pane.place.dir().is_none(), false).clicked() {
                        sh.act(Action::Up(id));
                    }
                }
                "home" => {
                    if glyph(ui, sh, &["go-home-symbolic", "user-home-symbolic", "go-home"], &tip(sh, "Home", "home"), true, false).clicked() {
                        sh.act(Action::Go(id, Place::Dir(util::home())));
                    }
                }
                _ => {
                    if glyph(ui, sh, &["view-refresh-symbolic", "view-refresh"], &tip(sh, "Read again", "reload"), true, false).clicked() {
                        sh.act(Action::Reload);
                    }
                }
            }
        }
        ui.add_space(6.0);
        let can_deep = pane.place.dir().is_some();
        let right_n = tools.iter().filter(|t| !nav(t)).count() + 1;
        let right_w = right_n as f32 * 32.0 + if pane.filtering { 176.0 + if can_deep { 32.0 } else { 0.0 } } else { 0.0 } + 6.0;
        let path_w = (ui.available_width() - right_w).max(80.0);
        let (pr, _) = ui.allocate_exact_size(vec2(path_w, 30.0), Sense::hover());
        path_bar(ui, pane, sh, id, pr);
        ui.add_space(6.0);
        if pane.filtering {
            let deep = sh.settings.deep_search && can_deep;
            let resp = ui.add(egui::TextEdit::singleline(&mut pane.filter).id(Id::unique(("filter", id))).desired_width(160.0).hint_text(if deep { "Search here and below" } else { "Filter" }));
            if std::mem::take(&mut pane.focus_filter) {
                resp.request_focus();
            }
            if resp.changed() {
                let s = sh.settings.clone();
                pane.refilter(&s);
                pane.to_top = true;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) || (resp.lost_focus() && pane.filter.is_empty()) {
                pane.filtering = false;
                pane.filter.clear();
                let s = sh.settings.clone();
                pane.refilter(&s);
            }
            // (Enter: the keys go to what was found, the first one selected)
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !pane.shown.is_empty() {
                pane.select_only(0);
                pane.reveal = Some(0);
            }
            if can_deep && glyph(ui, sh, &["view-list-tree-symbolic", "folder-open-symbolic", "folder-saved-search-symbolic", "folder"], if deep { "Looking in the folders inside too (click: only this folder)" } else { "Only this folder (click: the folders inside too)" }, true, deep).clicked() {
                sh.settings.deep_search = !sh.settings.deep_search;
                sh.act(Action::Save);
            }
            ui.add_space(4.0);
        }
        for tool in tools.iter().filter(|t| !nav(t)) {
            match tool.as_str() {
                "search" => {
                    if glyph(ui, sh, &["edit-find-symbolic", "system-search-symbolic", "edit-find"], &tip(sh, "Filter what is shown", "find"), true, pane.filtering).clicked() {
                        pane.filtering = !pane.filtering;
                        pane.focus_filter = pane.filtering;
                        if !pane.filtering {
                            pane.filter.clear();
                            let s = sh.settings.clone();
                            pane.refilter(&s);
                        }
                    }
                }
                "newfolder" => {
                    if glyph(ui, sh, &["folder-new-symbolic", "folder-new"], &tip(sh, "New folder", "new_folder"), pane.place.dir().is_some(), false).clicked() {
                        sh.act(Action::NewFolder(id));
                    }
                }
                "newtab" => {
                    if glyph(ui, sh, &["tab-new-symbolic", "list-add-symbolic", "tab-new"], &tip(sh, "New tab", "new_tab"), true, false).clicked() {
                        sh.act(Action::NewTab(pane.place.clone()));
                    }
                }
                "terminal" => {
                    if glyph(ui, sh, &["utilities-terminal-symbolic", "terminal-symbolic", "utilities-terminal"], &tip(sh, "Open a terminal here", "terminal"), pane.place.dir().is_some(), false).clicked() {
                        if let Some(d) = pane.place.dir() {
                            sh.act(Action::Terminal(d.to_path_buf()));
                        }
                    }
                }
                "view" => {
                    // (round the three: icons, a list, compact)
                    let (next, names, words): (View, &[&str], &str) = match sh.settings.view {
                        View::Icons => (View::List, &["view-list-symbolic", "view-list-details-symbolic", "view-list"], "Show as a list"),
                        View::List => (View::Compact, &["view-list-compact-symbolic", "view-column-symbolic", "view-list-symbolic"], "Show compact"),
                        View::Compact => (View::Icons, &["view-grid-symbolic", "view-app-grid-symbolic", "view-list-icons-symbolic", "view-grid"], "Show as icons"),
                    };
                    let cmd = match next { View::Icons => "icons", View::List => "list", View::Compact => "compact" };
                    if glyph(ui, sh, names, &tip(sh, words, cmd), true, false).clicked() {
                        sh.settings.view = next;
                        pane.arrived = ui.input(|i| i.time);
                        sh.act(Action::Save);
                    }
                }
                "split" => {
                    if glyph(ui, sh, &["view-dual-symbolic", "view-split-left-right-symbolic", "view-dual"], &tip(sh, "Two folders side by side", "split"), true, split).clicked() {
                        sh.act(Action::Split);
                    }
                }
                _ => {}
            }
        }
        let menu = glyph(ui, sh, &["open-menu-symbolic", "application-menu-symbolic", "open-menu"], "Menu", true, false);
        let place = pane.place.clone();
        egui::Popup::menu(&menu).show(|ui| {
            ui.set_min_width(220.0);
            if ui.button("New tab").clicked() {
                sh.act(Action::NewTab(place.clone()));
                ui.close();
            }
            if ui.button("New window").clicked() {
                sh.act(Action::NewWindow);
                ui.close();
            }
            ui.separator();
            if ui.checkbox(&mut sh.settings.hidden, "Show hidden files").changed() {
                sh.act(Action::Resort);
            }
            ui.menu_button("Sort by", |ui| sort_menu(ui, sh));
            ui.separator();
            let undo = sh.undo.last().map(|u| u.says());
            if ui.add_enabled(undo.is_some(), egui::Button::new(undo.unwrap_or_else(|| "Undo".into())).shortcut_text(hint(sh, "undo"))).clicked() {
                sh.act(Action::Undo);
                ui.close();
            }
            let redo = sh.redo.last().map(|u| u.redo_says());
            if ui.add_enabled(redo.is_some(), egui::Button::new(redo.unwrap_or_else(|| "Redo".into())).shortcut_text(hint(sh, "redo"))).clicked() {
                sh.act(Action::Redo);
                ui.close();
            }
            if ui.add(egui::Button::new("Select by pattern…").shortcut_text(hint(sh, "select_pattern"))).clicked() {
                sh.act(Action::SelectPatternAsk(id));
                ui.close();
            }
            if ui.add(egui::Button::new("Invert the selection").shortcut_text(hint(sh, "invert"))).clicked() {
                sh.act(Action::Invert(id));
                ui.close();
            }
            ui.separator();
            if ui.button("Computers on the network…").clicked() {
                sh.act(Action::NearbyAsk);
                ui.close();
            }
            if ui.button("Empty the trash…").clicked() {
                sh.act(Action::EmptyTrashAsk);
                ui.close();
            }
            ui.separator();
            if ui.add(egui::Button::new("Settings").shortcut_text(hint(sh, "settings"))).clicked() {
                sh.act(Action::Settings);
                ui.close();
            }
            if ui.button("About Strata").clicked() {
                sh.act(Action::About);
                ui.close();
            }
        });
    }

    fn tab_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let n = self.tabs.len();
        let w = ((rect.width() - 16.0 - 34.0) / n as f32).min(220.0);
        let r = round(&t, rect.height() - 6.0);
        let copy = ui.input(|i| i.modifiers.command);
        let slot = ui.painter().add(egui::Shape::Noop);
        let mut on_rect = None;
        for i in 0..n {
            let pane = &self.tabs[i].panes[self.tabs[i].active];
            let (title, dest) = (pane.place.title(), pane.place.dir().map(Path::to_path_buf));
            let r2 = Rect::from_min_size(pos2(rect.left() + 8.0 + i as f32 * w, rect.top() + 2.0), vec2(w - 4.0, rect.height() - 6.0));
            let resp = ui.interact(r2, Id::unique(("tab", i)), Sense::click());
            let on = i == self.tab;
            let dropping = resp.dnd_hover_payload::<DragFiles>().is_some();
            if on {
                on_rect = Some(r2);
            }
            let over = fade(ui, resp.id.with("hover"), (resp.hovered() && !on) || dropping);
            if over > 0.0 {
                ui.painter().rect_filled(r2, r, if dropping { alpha(t.accent, 0.3 * over) } else { alpha(t.text, 0.06 * over) });
            }
            line(ui, pos2(r2.left() + 12.0, r2.center().y), &title, 13.0, if on { t.text } else { t.dim }, r2.width() - 40.0, Align2::LEFT_CENTER);
            let close = Rect::from_center_size(pos2(r2.right() - 14.0, r2.center().y), vec2(20.0, 20.0));
            let mut closed = false;
            if resp.hovered() || on {
                let px = (12.0 * ui.ctx().pixels_per_point()).round() as u32;
                if let Some(g) = self.sh.icons.glyph(ui.ctx(), &["window-close-symbolic", "window-close"], px) {
                    ui.painter().image(g, Rect::from_center_size(close.center(), vec2(12.0, 12.0)), UV, Color32::WHITE.gamma_multiply(0.8));
                }
                closed = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| close.contains(p));
            }
            if closed || resp.middle_clicked() {
                self.sh.act(Action::CloseTab(i));
            } else if resp.clicked() {
                self.sh.act(Action::SwitchTab(i));
            }
            if let (Some(dest), Some(p)) = (dest, resp.dnd_release_payload::<DragFiles>()) {
                self.sh.act(Action::Transfer { sources: p.0.clone(), dest, moving: !copy });
            }
        }
        tab_marker(ui, Id::unique("tab-marker"), slot, rect.min, on_rect, mix(t.bg, t.text, 0.08), t.accent, r);
        let plus = Rect::from_min_size(pos2(rect.left() + 8.0 + n as f32 * w, rect.top() + 2.0), vec2(30.0, rect.height() - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(plus).layout(Layout::left_to_right(Align::Center)));
        if glyph(&mut child, &mut self.sh, &["tab-new-symbolic", "list-add-symbolic", "list-add"], "New tab (Ctrl+T)", true, false).clicked() {
            let id = self.active();
            let place = self.pane(id).map(|p| p.place.clone()).unwrap_or(Place::Dir(util::home()));
            self.sh.act(Action::NewTab(place));
        }
    }

    fn panes(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let tab = self.tab;
        let n = self.tabs[tab].panes.len();
        let gap = 8.0;
        let w = (rect.width() - gap * (n as f32 - 1.0)) / n as f32;
        let active = self.tabs[tab].active;
        let pressed = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
        let (tabs, sh) = (&mut self.tabs, &mut self.sh);
        let ctx = ui.ctx().clone();
        for p in 0..n {
            let card = Rect::from_min_size(pos2(rect.left() + p as f32 * (w + gap), rect.top()), vec2(w, rect.height()));
            // (two folders: the one the keys go to has the accent round it, which moves softly)
            let focus = fade(ui, Id::unique(("pane-focus", tab, p)), n > 1 && p == active);
            let edge = card_stroke(&t);
            hard_shadow(ui, &t, card, card_round(&t));
            ui.painter().rect(card, card_round(&t), t.bg, Stroke::new(edge.width.max(if focus > 0.0 { 1.5 } else { 1.0 }), edge.color.lerp_to_gamma(alpha(t.accent, 0.9), focus)), StrokeKind::Inside);
            let mut r = card.shrink2(vec2(3.0, 4.0));
            if pressed.is_some_and(|pos| card.contains(pos)) && ui.rect_contains_pointer(card) && !egui::Popup::is_any_open(ui.ctx()) {
                tabs[tab].active = p;
            }
            let pane = &mut tabs[tab].panes[p];
            if n > 1 {
                // (two folders: each says which it is)
                let head = Rect::from_min_size(r.min, vec2(r.width(), 24.0));
                r.min.y += 26.0;
                let said = match &pane.place {
                    Place::Dir(d) => util::tilde(d),
                    other => other.title(),
                };
                line(ui, pos2(head.left() + 12.0, head.center().y), &said, 12.0, mix(t.dim, t.text, focus), head.width() - 24.0, Align2::LEFT_CENTER);
                ui.painter().hline(head.shrink2(vec2(8.0, 0.0)).x_range(), head.bottom() + 1.0, Stroke::new(1.0, alpha(t.outline, 0.5)));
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
    }

    fn status_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let t = self.sh.theme.clone();
        let id = self.active();
        let Some(pane) = self.tabs.get(id.0).and_then(|tb| tb.panes.get(id.1)) else { return };
        let sel = pane.sel_info(ui.ctx().input(|i| i.time));
        let st = &self.sh.settings;
        let size_of = |b: u64| if st.status_bytes { format!("{} ({b} bytes)", util::size_text(b)) } else { util::size_text(b) };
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
                format!("{} selected  ·  {}", sel.count, size_of(bytes))
            } else {
                format!("{} selected", sel.count)
            }
        } else if let Some(sr) = &pane.search {
            let n = pane.shown.len();
            let found = format!("{n} found");
            if !sr.done || pane.search_due.is_some() {
                format!("Looking in {}…  {found}", util::tilde(&sr.root))
            } else if sr.capped {
                format!("{found} here and below (the first {}: type more to narrow it)", crate::search::MOST)
            } else {
                format!("{found} here and below")
            }
        } else if pane.loading && pane.entries.is_empty() {
            "Reading…".to_string()
        } else {
            let dirs = pane.shown.iter().filter(|&&i| pane.entries[i].is_dir).count();
            let files = pane.shown.len() - dirs;
            let hidden = pane.entries.len() - pane.shown.len();
            let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
            let mut s = match (dirs, files) {
                (0, 0) => "Nothing".to_string(),
                (d, 0) => plural(d, "folder"),
                (0, f) => plural(f, "file"),
                (d, f) => format!("{}, {}", plural(d, "folder"), plural(f, "file")),
            };
            if hidden > 0 && pane.filter.is_empty() {
                s.push_str(&format!("  ·  {hidden} hidden"));
            }
            s
        };
        let free = pane.place.dir().and_then(places::space).map(|(f, _)| format!("{} free", util::size_text(f))).unwrap_or_default();
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 2.0))).layout(Layout::right_to_left(Align::Center)));
        let ui = &mut child;
        // work going on: how far, and a way to stop it
        if let Some(j) = self.sh.jobs.last().cloned() {
            if glyph(ui, &mut self.sh, &["window-close-symbolic", "window-close"], "Stop", true, false).clicked() {
                j.cancel.store(true, Ordering::Relaxed);
                j.paused.store(false, Ordering::Relaxed);
            }
            let paused = j.paused.load(Ordering::Relaxed);
            if glyph(ui, &mut self.sh, if paused { &["media-playback-start-symbolic", "media-playback-start"] } else { &["media-playback-pause-symbolic", "media-playback-pause"] }, if paused { "Go on" } else { "Pause" }, true, paused).clicked() {
                j.paused.store(!paused, Ordering::Relaxed);
            }
            let (bar, _) = ui.allocate_exact_size(vec2(110.0, 6.0), Sense::hover());
            ui.painter().rect_filled(bar, 3.0, t.raised);
            match j.fraction() {
                Some(f) => {
                    // (it moves along smoothly, not in jumps)
                    let f = ui.ctx().animate_value_with_time(Id::unique(("job", j.title.as_str())), f, 0.3);
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f, bar.height())), 3.0, t.accent);
                }
                None => {
                    // (no telling how far: a piece that goes back and forth)
                    let k = ((ui.input(|i| i.time) * 1.4).sin() * 0.5 + 0.5) as f32;
                    ui.painter().rect_filled(Rect::from_min_size(pos2(bar.left() + (bar.width() - 30.0) * k, bar.top()), vec2(30.0, bar.height())), 3.0, t.accent);
                }
            }
            let more = self.sh.jobs.len() - 1;
            let note = j.note.lock().unwrap().clone();
            let said = if more > 0 { format!("{} (+{more})", j.title) } else if note.is_empty() { j.title.clone() } else { format!("{}: {note}", j.title) };
            let said = if paused { format!("Paused: {said}") } else { said };
            let w = (ui.available_width() * 0.5).max(60.0);
            let (r, _) = ui.allocate_exact_size(vec2(w.min(360.0), 20.0), Sense::hover());
            line(ui, pos2(r.right(), r.center().y), &said, 12.0, t.text, r.width(), Align2::RIGHT_CENTER);
        } else {
            ui.label(egui::RichText::new(free).size(12.0).color(t.dim));
            ui.add_space(8.0);
            ui.spacing_mut().slider_width = 84.0;
            let mut z = self.sh.settings.zoom;
            if ui.add(egui::Slider::new(&mut z, 32.0..=256.0).show_value(false)).on_hover_text("Size (Ctrl + wheel)").changed() {
                self.sh.settings.zoom = z.round();
                self.sh.act(Action::Save);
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
        ui.painter().rect(rect, card_round(&t), t.bg, card_stroke(&t), StrokeKind::Inside);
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
                row("Type", if e.is_dir { "Folder".into() } else { mime::db().describe(&e.mime, &e.name) });
                row("Size", if e.is_dir { e.count.map(|c| format!("{c} things")).unwrap_or_default() } else { util::size_text(e.size) });
                row("Modified", util::time_text(e.mtime));
                row("In", e.origin.as_ref().and_then(|o| o.parent()).or(e.path.parent()).map(util::tilde).unwrap_or_default());
            }
            None => {
                ui.add_space(30.0);
                let bytes = sel.bytes;
                ui.label(egui::RichText::new(format!("{} things", sel.count)).size(15.0));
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
            .corner_radius(if t.radius < 1.0 { 0 } else { (t.radius + 10.0).min(30.0).round() as u8 })
            .inner_margin(22)
            .shadow(float_shadow(&t, egui::Shadow { offset: [0, 10], blur: 36, spread: 0, color: Color32::from_black_alpha(if t.dark { 110 } else { 50 }) }));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let danger = |ui: &mut Ui, text: &str| ui.add(egui::Button::new(egui::RichText::new(text).color(t.error))).clicked();
        let list = |ui: &mut Ui, names: &[String]| {
            for n in names.iter().take(6) {
                ui.label(egui::RichText::new(n).color(t.dim));
            }
            if names.len() > 6 {
                ui.label(egui::RichText::new(format!("and {} more", names.len() - 6)).color(t.dim));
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
            ui.set_width(if wide { 470.0 } else { 380.0 });
            ui.spacing_mut().item_spacing.y = 8.0;
            match d {
                Dialog::Delete(paths) => {
                    ui.label(egui::RichText::new(if paths.len() == 1 { "Delete this for good?".to_string() } else { format!("Delete these {} things for good?", paths.len()) }).size(15.0));
                    list(ui, &paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect::<Vec<_>>());
                    ui.label(egui::RichText::new("They don't go to the trash: they can't be brought back.").color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, "Delete") || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Keep").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Purge(entries) => {
                    ui.label(egui::RichText::new(if entries.len() == 1 { "Delete this for good?".to_string() } else { format!("Delete these {} things for good?", entries.len()) }).size(15.0));
                    list(ui, &entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>());
                    ui.horizontal(|ui| {
                        if danger(ui, "Delete") || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Keep").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::EmptyTrash => {
                    ui.label(egui::RichText::new("Empty the trash?").size(15.0));
                    ui.label(egui::RichText::new("Everything in it is deleted for good.").color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, "Empty it") || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Keep").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Conflict { names, dest, moving, .. } => {
                    let folder = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
                    ui.label(egui::RichText::new(if names.len() == 1 { format!("“{folder}” has one of these already") } else { format!("“{folder}” has {} of these already", names.len()) }).size(15.0));
                    list(ui, names);
                    ui.horizontal(|ui| {
                        if ui.button("Keep both").on_hover_text("The new ones get a number after their name").clicked() {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button("Skip those").on_hover_text(if *moving { "Only the others are moved" } else { "Only the others are copied" }).clicked() {
                            answer = Some(Some(Conflict::Skip));
                        }
                        if danger(ui, "Replace") {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Properties(p) => {
                    let e = p.entries.clone();
                    let title = if e.len() == 1 { e[0].name.clone() } else { format!("{} things", e.len()) };
                    ui.label(egui::RichText::new(title).size(15.0));
                    let in_trash = e.iter().any(|x| x.origin.is_some());
                    let song = matches!(e.as_slice(), [one] if one.kind == Kind::Audio && one.origin.is_none());
                    // (what can be looked at: about it, its rights, its emblems, a song's tags)
                    let mut tabs: Vec<(u8, &str)> = vec![(0, "About")];
                    if !in_trash {
                        tabs.push((1, "Rights"));
                        tabs.push((2, "Emblems"));
                    }
                    if song {
                        tabs.push((3, "Tags"));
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
                    match p.tab {
                        1 => props_rights(ui, &t, &e, &mut act),
                        2 => {
                            let mut names = vec!["emblem-important", "emblem-favorite", "emblem-urgent", "emblem-default", "emblem-new", "emblem-documents", "emblem-photos", "emblem-music", "emblem-videos", "emblem-downloads", "emblem-mail", "emblem-web", "emblem-package", "emblem-system", "emblem-readonly", "emblem-locked", "emblem-synchronizing", "emblem-shared"].into_iter().map(String::from).collect::<Vec<_>>();
                            for n in self.sh.icons.all_names().iter() {
                                if n.starts_with("emblem-") && !names.contains(n) && !n.contains("symbolic") {
                                    names.push(n.clone());
                                }
                            }
                            let now: Vec<String> = self.sh.marks.get(&paths[0]).map(|m| m.emblems.clone()).unwrap_or_default();
                            ui.label(egui::RichText::new("Small pictures shown on its icon (the first three)").size(12.0).color(t.dim));
                            egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                                egui::Grid::new("emblems").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                                    for (k, n) in names.iter().enumerate() {
                                        let mut on = now.contains(n);
                                        ui.horizontal(|ui| {
                                            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                            icon(ui, &mut self.sh, &[n.clone()], r, Color32::WHITE);
                                            let label = n.trim_start_matches("emblem-").replace('-', " ");
                                            if ui.checkbox(&mut on, label).changed() {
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
                        3 => {
                            if p.tags.is_none() {
                                p.tags = Some(crate::tags::read(&paths[0]));
                            }
                            match p.tags.as_mut() {
                                Some(Ok(values)) => {
                                    egui::Grid::new("tags").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                                        for (k, (_, label)) in crate::tags::FIELDS.iter().enumerate() {
                                            ui.label(egui::RichText::new(*label).color(t.dim));
                                            ui.add(egui::TextEdit::singleline(&mut values[k]).desired_width(260.0));
                                            ui.end_row();
                                        }
                                    });
                                    if ui.button("Save the tags").clicked() {
                                        act = Some(Action::WriteTags(paths[0].clone(), values.clone()));
                                    }
                                }
                                Some(Err(err)) => {
                                    ui.label(egui::RichText::new(err.as_str()).color(t.error));
                                }
                                None => {}
                            }
                        }
                        _ => {
                            let total = p.size.load(Ordering::Relaxed);
                            let counted = p.done.load(Ordering::Relaxed);
                            let mut rows: Vec<(&str, String)> = Vec::new();
                            if let [one] = e.as_slice() {
                                rows.push(("Type", if one.is_dir { "Folder".into() } else { mime::db().describe(&one.mime, &one.name) }));
                                rows.push(("In", one.origin.as_ref().and_then(|o| o.parent()).or(one.path.parent()).map(util::tilde).unwrap_or_default()));
                                if one.link {
                                    rows.push(("Link to", std::fs::read_link(&one.path).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()));
                                }
                                rows.push((if one.origin.is_some() { "Deleted" } else { "Modified" }, util::time_text(one.mtime)));
                                if let Ok(m) = std::fs::metadata(&one.path) {
                                    if let Ok(a) = m.accessed() {
                                        let secs = a.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                                        rows.push(("Opened", util::time_text(secs)));
                                    }
                                }
                                if let Some(d) = (one.kind == Kind::Image).then(|| crate::exif::taken(&one.path)).flatten() {
                                    rows.push(("Taken", crate::exif::format(d, "%Y-%m-%d %H:%M")));
                                }
                                if let Some(st) = one.path.parent().and_then(|d| self.sh.repos.state(d, &one.path)) {
                                    rows.push(("Git", st.says().to_string()));
                                }
                            }
                            rows.push(("Size", if counted { format!("{} ({total} bytes)", util::size_text(total)) } else { "Counting…".into() }));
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
                                        if ui.button(if p.picking.is_some() { "Done" } else { "Change the icon…" }).clicked() {
                                            p.picking = if p.picking.is_some() { None } else { Some(String::new()) };
                                        }
                                        if own.is_some() && ui.button("Back to the usual one").clicked() {
                                            if let Err(err) = self.sh.marks.change(&paths, |m| m.icon = None) {
                                                act = Some(Action::Toast(err));
                                            }
                                        }
                                    });
                                    if let Some(f) = p.picking.as_mut() {
                                        ui.add(egui::TextEdit::singleline(f).hint_text("Find an icon, or a picture's full path").desired_width(f32::INFINITY));
                                        let word = f.trim().to_lowercase();
                                        if word.starts_with('/') {
                                            let ok = Path::new(&word).is_file();
                                            if ui.add_enabled(ok, egui::Button::new("Use this picture")).clicked() {
                                                let w = f.trim().to_string();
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
                                                            ui.painter().rect_filled(r, 6.0, alpha(t.accent, 0.18));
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
                    }
                    if ui.button("Close").clicked() || (enter && p.tab != 3 && p.picking.is_none()) {
                        answer = Some(None);
                    }
                }
                Dialog::SelectPattern { id, pattern, case, fresh } => {
                    ui.label(egui::RichText::new("Select by pattern").size(15.0));
                    let f = ui.add(egui::TextEdit::singleline(pattern).hint_text("*.jpg   or   report*;*.pdf").desired_width(f32::INFINITY));
                    if std::mem::take(fresh) {
                        f.request_focus();
                    }
                    ui.checkbox(case, "Only with the same capitals");
                    ui.label(egui::RichText::new("* is anything, ? one letter, [abc] one of those; ; between more than one. A word alone selects the names with it in them.").size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        let ok = !pattern.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Select")).clicked() || (ok && enter) {
                            act = Some(Action::SelectPattern(*id, pattern.clone(), *case));
                            answer = Some(None);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::GitCommit { root, message, all } => {
                    ui.label(egui::RichText::new(format!("Commit in {}", root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).size(15.0));
                    if let Some(r) = self.sh.repos.of(root) {
                        let mut names: Vec<String> = r.states.iter().map(|(p, st)| format!("{}  {}", st.letter(), p.strip_prefix(&r.root).unwrap_or(p).to_string_lossy())).collect();
                        names.sort();
                        list(ui, &names);
                    }
                    let f = ui.add(egui::TextEdit::multiline(message).hint_text("What changed").desired_rows(3).desired_width(f32::INFINITY));
                    if message.is_empty() && !f.has_focus() {
                        f.request_focus();
                    }
                    ui.checkbox(all, "Every changed file (not only the ones added)");
                    ui.horizontal(|ui| {
                        let ok = !message.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Commit")).clicked() {
                            act = Some(Action::Git(root.clone(), crate::git::Cmd::Commit { message: message.trim().to_string(), all: *all }));
                            answer = Some(None);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::GitRestore { paths, .. } => {
                    ui.label(egui::RichText::new("Take the changes back?").size(15.0));
                    list(ui, &paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect::<Vec<_>>());
                    ui.label(egui::RichText::new("They go back to how they were at the last commit. What was changed since is lost (new files are left alone).").color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, "Take them back") {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Keep").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Share { share, shared, error } => {
                    ui.label(egui::RichText::new(if *shared { "Shared on the network" } else { "Share this folder on the network" }).size(15.0));
                    ui.label(egui::RichText::new(util::tilde(&share.path)).color(t.dim));
                    let missing = crate::share::missing();
                    if let Some(m) = &missing {
                        ui.label(egui::RichText::new(m.as_str()).color(t.error));
                    }
                    ui.add_enabled_ui(missing.is_none(), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Name").color(t.dim));
                            ui.add_enabled(!*shared, egui::TextEdit::singleline(&mut share.name).desired_width(f32::INFINITY));
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("About it").color(t.dim));
                            ui.add(egui::TextEdit::singleline(&mut share.comment).hint_text("seen beside the name").desired_width(f32::INFINITY));
                        });
                        ui.checkbox(&mut share.writable, "Others can change what is in it");
                        ui.checkbox(&mut share.guests, "Without an account (guests)");
                    });
                    ui.label(egui::RichText::new("Windows, Macs and other file managers find it as smb://this-computer/name.").size(12.0).color(t.dim));
                    if let Some(e) = error {
                        ui.label(egui::RichText::new(e.as_str()).color(t.error));
                    }
                    ui.horizontal(|ui| {
                        let ok = missing.is_none() && !share.name.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new(if *shared { "Save" } else { "Share it" })).clicked() {
                            act = Some(Action::Share(share.clone()));
                        }
                        if *shared && danger(ui, "Stop sharing") {
                            act = Some(Action::Unshare(share.name.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Nearby { rx, found, error } => {
                    ui.label(egui::RichText::new("On the network").size(15.0));
                    if let Some(m) = crate::lan::missing() {
                        ui.label(egui::RichText::new(m).color(t.error));
                    } else if rx.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new("Looking…").color(t.dim));
                        });
                    } else if let Some(e) = error {
                        ui.label(egui::RichText::new(e.as_str()).color(t.error));
                    } else if found.is_empty() {
                        ui.label(egui::RichText::new("Nothing shares files here (or it doesn't say so).").color(t.dim));
                    }
                    egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
                        for f in found.iter() {
                            let resp = ui.add(egui::Button::new(format!("{}\n{} · {}", f.name, f.kind(), f.host.trim_end_matches('.'))).frame(false).min_size(vec2(ui.available_width(), 34.0)));
                            if resp.clicked() {
                                act = Some(Action::ConnectAsk(f.url()));
                                answer = Some(None);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if rx.is_none() && ui.button("Look again").clicked() {
                            act = Some(Action::NearbyAsk);
                        }
                        if ui.button("Close").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Import { from, to, n } => {
                    ui.label(egui::RichText::new("A camera or phone is plugged in").size(15.0));
                    ui.label(if *n == 1 { "It has 1 photo or video.".to_string() } else { format!("It has {n} photos and videos.") });
                    ui.label(egui::RichText::new("Copy them into").color(t.dim));
                    let mut text = util::tilde(to);
                    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).changed() {
                        *to = util::expand(&text);
                    }
                    ui.label(egui::RichText::new(format!("From {}. Nothing is taken off it.", util::tilde(from))).size(12.0).color(t.dim));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(*n > 0, egui::Button::new("Copy them")).clicked() || (*n > 0 && enter) {
                            answer = Some(Some(Conflict::KeepBoth));
                        }
                        if ui.button("Just show them").clicked() {
                            act = Some(Action::NewTab(Place::Dir(from.clone())));
                            answer = Some(None);
                        }
                        if ui.button("Not now").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Autorun { program } => {
                    ui.label(egui::RichText::new("This drive has a program of its own").size(15.0));
                    ui.label(egui::RichText::new(util::tilde(program)).color(t.dim));
                    ui.label("It starts when you say so, with everything you can do. Only run it when you know where the drive is from.");
                    ui.horizontal(|ui| {
                        if danger(ui, "Run it") {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Don't").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::OpenWith { paths, mime, filter, always } => {
                    ui.label(egui::RichText::new("Open with").size(15.0));
                    let field = ui.add(egui::TextEdit::singleline(filter).hint_text("Find an app").desired_width(f32::INFINITY));
                    if !field.has_focus() && filter.is_empty() {
                        field.request_focus();
                    }
                    let f = filter.to_lowercase();
                    let mut chosen: Option<&'static open::App> = None;
                    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                        // (the apps made for this kind of file come first)
                        let fit = open::apps_for(mime);
                        let rest = open::apps().iter().filter(|a| a.shown && !fit.iter().any(|x| x.id == a.id));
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
                        ui.checkbox(always, format!("Always for {}", mime::db().describe(mime, "")));
                    }
                    if let Some(a) = chosen {
                        if *always && !mime.is_empty() {
                            if let Err(e) = open::set_default(a, mime) {
                                act = Some(Action::Toast(e));
                            }
                        }
                        if act.is_none() {
                            act = Some(Action::OpenWith(a.id.clone(), paths.clone()));
                        }
                        answer = Some(None);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(None);
                    }
                }
                Dialog::About => {
                    ui.label(egui::RichText::new(format!("Strata {}", env!("CARGO_PKG_VERSION"))).size(16.0));
                    ui.label("A small file manager that wears your desktop's colours and icons, and converts files into other formats.");
                    let tl = convert::tools();
                    let have = |b: bool, n: &str| format!("{} {n}", if b { "✓" } else { "–" });
                    ui.label(egui::RichText::new(format!("Converters here:  {}   {}   {}   {}   {}   {}", have(tl.ffmpeg, "ffmpeg"), have(tl.magick.is_some(), "ImageMagick"), have(tl.sevenz.is_some(), "7z"), have(tl.rar, "rar"), have(tl.office.is_some(), "LibreOffice"), have(tl.pandoc, "pandoc"))).color(t.dim).size(12.0));
                    ui.label(egui::RichText::new(format!("Colours: {}   ·   Icons: {}", t.from, self.sh.icons.theme)).color(t.dim).size(12.0));
                    ui.label(egui::RichText::new("Your own converters: ~/.config/strata/converters.json").color(t.dim).size(12.0));
                    if ui.button("Close").clicked() || enter {
                        answer = Some(None);
                    }
                }
                Dialog::ClearRecent => {
                    ui.label(egui::RichText::new("Clear Recent?").size(15.0));
                    ui.label(egui::RichText::new("The list of what was opened lately is emptied (other apps share it). The files stay where they are.").color(t.dim));
                    ui.horizontal(|ui| {
                        if danger(ui, "Clear it") || enter {
                            answer = Some(Some(Conflict::Replace));
                        }
                        if ui.button("Keep").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::RenameMany(rm) => {
                    use crate::rename::{Case, Mode};
                    ui.label(egui::RichText::new(format!("Rename {} things", rm.paths.len())).size(15.0));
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
                            field(ui, "Find", &mut r.find, if r.regex { "a pattern, as (\\d+)" } else { "what to change" });
                            field(ui, "Replace with", &mut r.with, if r.regex { "$1 is what the first ( ) found" } else { "nothing: it is taken out" });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut r.match_case, "Only with the same capitals");
                                ui.checkbox(&mut r.regex, "As a pattern (regular expression)");
                            });
                            if let Some(err) = crate::rename::rule_error(r) {
                                ui.label(egui::RichText::new(err).size(12.0).color(t.error));
                            }
                        }
                        Mode::Date => {
                            ui.horizontal(|ui| {
                                caption(ui, "The date");
                                egui::ComboBox::from_id_salt("date-from").selected_text(r.date.name()).show_ui(ui, |ui| {
                                    for d in crate::rename::DateFrom::ALL {
                                        if ui.selectable_label(r.date == d, d.name()).clicked() {
                                            r.date = d;
                                        }
                                    }
                                });
                            });
                            field(ui, "Written as", &mut r.date_format, "%Y-%m-%d ");
                            ui.horizontal(|ui| {
                                caption(ui, "Put");
                                if ui.radio(r.date_first, "Before the name").clicked() {
                                    r.date_first = true;
                                }
                                if ui.radio(!r.date_first, "After it").clicked() {
                                    r.date_first = false;
                                }
                            });
                            ui.label(egui::RichText::new("%Y year, %m month, %d day, %H hour, %M minute, %S second").size(12.0).color(t.dim));
                        }
                        Mode::Number => {
                            field(ui, "New name", &mut r.template, "Photo #");
                            ui.horizontal(|ui| {
                                caption(ui, "From");
                                ui.add(egui::DragValue::new(&mut r.start).range(0..=999_999));
                            });
                            ui.label(egui::RichText::new("# is where the number goes, in the order they are shown (### gives 001, 002…)").size(12.0).color(t.dim));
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
                            field(ui, "Before", &mut r.before, "at the start");
                            field(ui, "After", &mut r.after, "at the end (before .jpg)");
                        }
                    }
                    ui.checkbox(&mut r.ext_too, "Change the endings too (.jpg, .txt…)");
                    let new = crate::rename::new_names_at(&rm.paths, &rm.names, &rm.rule);
                    let problems = crate::rename::problems(&rm.paths, &new);
                    let changed = rm.names.iter().zip(&new).filter(|(a, b)| a != b).count();
                    let bad = problems.iter().filter(|p| p.is_some()).count();
                    ui.add_space(2.0);
                    egui::Frame::new().fill(t.bg).corner_radius(round(&t, 40.0)).inner_margin(10).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                            // (two even columns: the name now, and the new one)
                            let col = ((ui.available_width() - 34.0) / 2.0).max(60.0);
                            for ((old, n), p) in rm.names.iter().zip(&new).zip(&problems) {
                                let (row, _) = ui.allocate_exact_size(vec2(col * 2.0 + 34.0, 22.0), Sense::hover());
                                let cy = row.center().y;
                                line(ui, pos2(row.left(), cy), old, 13.0, t.dim, col, Align2::LEFT_CENTER);
                                line(ui, pos2(row.left() + col + 17.0, cy), "→", 13.0, t.dim, 20.0, Align2::CENTER_CENTER);
                                match p {
                                    Some(why) => line(ui, pos2(row.left() + col + 34.0, cy), &format!("{n}  ({why})"), 13.0, t.error, col, Align2::LEFT_CENTER),
                                    None => line(ui, pos2(row.left() + col + 34.0, cy), n, 13.0, if n == old { t.dim } else { t.text }, col, Align2::LEFT_CENTER),
                                };
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let ok = bad == 0 && changed > 0;
                        let label = if bad > 0 { format!("{bad} won't do") } else { format!("Rename {changed}") };
                        if ui.add_enabled(ok, egui::Button::new(label)).clicked() || (ok && enter) {
                            act = Some(Action::RenameManyDone(rm.id, rm.paths.clone(), new.clone()));
                            answer = Some(None);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                }
                Dialog::Connect(c) => {
                    ui.label(egui::RichText::new("Connect to a server").size(15.0));
                    let addr = ui.add(egui::TextEdit::singleline(&mut c.url).hint_text("sftp://me@server/home/me   or   smb://nas/share").desired_width(f32::INFINITY));
                    if std::mem::take(&mut c.fresh) {
                        addr.request_focus();
                    }
                    ui.add(egui::TextEdit::singleline(&mut c.password).password(true).hint_text("Password (none: your SSH keys)").desired_width(f32::INFINITY));
                    ui.checkbox(&mut c.keep, "Keep it in the side bar");
                    ui.label(egui::RichText::new("SFTP (SSH), SMB (Windows sharing), FTP and WebDAV. The password is used to connect and never saved.").size(12.0).color(t.dim));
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
                    ui.horizontal(|ui| {
                        let ok = !c.busy && missing.is_none() && parsed.as_ref().is_some_and(|p| p.is_ok());
                        if ui.add_enabled(ok, egui::Button::new(if c.busy { "Connecting…" } else { "Connect" })).clicked() || (ok && enter) {
                            act = Some(Action::Connect { url: c.url.trim().to_string(), password: std::mem::take(&mut c.password), keep: c.keep });
                        }
                        if c.busy {
                            ui.spinner();
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                    if let Some(Err(e)) = &parsed {
                        if c.error.is_none() && !addr.has_focus() {
                            ui.label(egui::RichText::new(e).size(12.0).color(t.dim));
                        }
                    }
                }
                Dialog::Settings => {
                    settings_page(ui, &mut self.sh);
                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new("Done").min_size(vec2(88.0, 30.0))).clicked() || enter {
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

    /// a line at the bottom about what just happened, with Undo when it can be taken back
    fn toast_ui(&mut self, ctx: &egui::Context) {
        let t = self.sh.theme.clone();
        let Some(toast) = &self.sh.toast else { return };
        let (text, error, undo) = (toast.text.clone(), toast.error, toast.undo && !self.sh.undo.is_empty());
        let now = ctx.input(|i| i.time);
        let come = since(ctx, toast.at, 0.22);
        let go = ease(((toast.until - now) as f32 / 0.25).clamp(0.0, 1.0));
        let k = come.min(go);
        if go < 1.0 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((toast.until - 0.25 - now).max(0.0)));
        }
        let mut act = None;
        let mut close = false;
        egui::Area::new(Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(STATUS + 14.0) + (1.0 - k) * 18.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.multiply_opacity(k);
            let corner = if t.radius < 1.0 { 0 } else { (t.radius + 4.0).min(20.0).round() as u8 };
            let edge = if error { Stroke::new(t.frame.max(1.0), t.error) } else if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, t.outline) };
            egui::Frame::new().fill(mix(t.raised, t.text, 0.04)).stroke(edge).corner_radius(corner).inner_margin(egui::Margin::symmetric(16, 9)).shadow(float_shadow(&t, egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(60) })).show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&text).color(if error { t.error } else { t.text })).wrap());
                    if undo && ui.button("Undo").clicked() {
                        act = Some(Action::Undo);
                        close = true;
                    }
                    if error && ui.button("OK").clicked() {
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
        let Some(pv) = &self.preview else { return };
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
            let corner = if t.radius < 1.0 { CornerRadius::ZERO } else { CornerRadius::same((t.radius + 10.0).min(30.0).round() as u8) };
            let shadow = float_shadow(&t, egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(if t.dark { 120 } else { 60 }) });
            ui.painter().add(shadow.as_shape(card, corner));
            ui.painter().rect(card, corner, t.panel, if t.frame > 0.0 { card_stroke(&t) } else { Stroke::new(1.0, alpha(t.outline, 0.8)) }, StrokeKind::Inside);
            // the name and what it is
            let head = Rect::from_min_size(card.min + vec2(22.0, 16.0), vec2(card.width() - 44.0, 44.0));
            line(ui, pos2(head.left(), head.top() + 11.0), &e.name, 16.0, t.text, head.width() - 50.0, Align2::LEFT_CENTER);
            let kind = if e.is_dir { "Folder".to_string() } else { mime::db().describe(&e.mime, &e.name) };
            let mut about = vec![kind];
            if !e.is_dir {
                about.push(util::size_text(e.size));
            }
            about.push(util::time_text(e.mtime));
            if let crate::preview::Shown::Picture { facts, .. } | crate::preview::Shown::Sound { facts, .. } = &pv.shown {
                for (_, v) in facts.iter().filter(|(k, _)| ["Size", "Length", "Pages"].contains(&k.as_str())) {
                    about.push(v.clone());
                }
            }
            line(ui, pos2(head.left(), head.top() + 33.0), &about.join("   ·   "), 12.5, t.dim, head.width() - 50.0, Align2::LEFT_CENTER);
            let x = Rect::from_center_size(pos2(card.right() - 30.0, card.top() + 30.0), vec2(30.0, 30.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(x).layout(Layout::left_to_right(Align::Center)));
            if glyph(&mut child, &mut self.sh, &["window-close-symbolic", "window-close"], "Close (Space)", true, false).clicked() {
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
                    egui::Spinner::new().size(28.0).color(t.dim).paint_at(ui2, Rect::from_center_size(body.center(), vec2(28.0, 28.0)));
                }
                crate::preview::Shown::Picture { tex, .. } => {
                    let size = tex.size_vec2();
                    let kz = (body.width() / size.x).min(body.height() / size.y).min(if e.kind == Kind::Image { 4.0 } else { 1.0 });
                    let r = Rect::from_center_size(body.center(), size * kz);
                    let corner = CornerRadius::same((t.radius * 0.6).min(12.0).round() as u8);
                    ui2.painter().add(egui::epaint::RectShape::filled(r, corner, Color32::WHITE).with_texture(tex.id(), UV));
                }
                crate::preview::Shown::Text { text, cut } => {
                    egui::ScrollArea::both().auto_shrink([false, false]).show(ui2, |ui| {
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            let mut job = LayoutJob::single_section(text.clone(), TextFormat { font_id: FontId::monospace(12.5), color: t.text, ..Default::default() });
                            job.wrap.max_width = f32::INFINITY;
                            ui.add(egui::Label::new(job).selectable(true));
                            if *cut {
                                ui.label(egui::RichText::new("… (the rest: Enter opens it)").color(t.dim));
                            }
                        });
                    });
                }
                crate::preview::Shown::Folder { names, total } => {
                    ui2.add_space(8.0);
                    let (pic, _) = ui2.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                    big_icon(ui2, &mut self.sh, pic);
                    ui2.label(egui::RichText::new(if *total == 0 { "Empty".to_string() } else { format!("{total} thing{}", if *total == 1 { "" } else { "s" }) }).color(t.dim));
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
                    ui2.label(egui::RichText::new(if why.is_empty() { "No look inside this kind of file: Enter opens it" } else { why.as_str() }).color(t.dim));
                }
            }
            // the others, and the keys
            let foot = Rect::from_min_max(pos2(card.left() + 22.0, card.bottom() - 34.0), pos2(card.right() - 22.0, card.bottom() - 10.0));
            line(ui, foot.center(), "←  →  the others      Enter  opens it      Space  closes", 12.0, alpha(t.dim, 0.9), foot.width(), Align2::CENTER_CENTER);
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
        let copy = ctx.input(|i| i.modifiers.command);
        let n = p.0.len();
        let name = if n == 1 { p.0[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { format!("{n} things") };
        let text = format!("{} {name}", if copy { "Copy" } else { "Move" });
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drag-badge")));
        let g = painter.layout_job(text_job(&text, 12.5, t.on_accent, 260.0, 1, false));
        let r = Rect::from_min_size(pos + vec2(14.0, 16.0), g.size() + vec2(16.0, 8.0));
        painter.rect_filled(r, round(t, r.height()), t.accent);
        painter.galley(r.min + vec2(8.0, 4.0), g, t.on_accent);
        ctx.set_cursor_icon(if copy { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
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
        self.0.drag_out(ui.ctx());
        fps::frame(t);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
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
