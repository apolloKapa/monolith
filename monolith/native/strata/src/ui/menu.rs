//! The menus' look, the same in every one: a picture column, the words on one edge, the keys at
//! the right in a dimmer ink, an arrow where a menu opens beside its row. The colours and the
//! shape are the theme's (a square style's menus stay square).

use egui::containers::menu::{MenuState, SubMenu};
use egui::{Align2, Color32, CornerRadius, FontId, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::{Eases, UV, alpha, hint, text_job};
use crate::app::Sh;
use crate::theme::Theme;

/// a row's height
pub const ROW: f32 = 30.0;
/// the menu's edge to its rows
const EDGE: f32 = 5.0;
/// a row's edge to its picture, the picture, the picture to the words
const PAD: f32 = 9.0;
const PIC: f32 = 16.0;
const GAP: f32 = 10.0;
/// a row's edge to its words where the menu has no pictures, and to what is at its right
const BARE: f32 = 12.0;

/// the pictures of the rows (the icon set's symbolic ones, the first name it has; ours for the
/// first name of ours when it has none)
pub mod ic {
    pub type I = &'static [&'static str];
    pub const NONE: I = &[];
    pub const OPEN: I = &["document-open-symbolic", "folder-open-symbolic"];
    pub const OPEN_WITH: I = &["view-app-grid-symbolic", "view-grid-symbolic", "applications-other-symbolic"];
    pub const LOOK: I = &["view-reveal-symbolic", "view-preview-symbolic", "quickview-symbolic", "view-visible-symbolic"];
    pub const TAB: I = &["tab-new-symbolic", "list-add-symbolic"];
    pub const WINDOW: I = &["window-new-symbolic", "new-window-symbolic", "window-pop-out-symbolic"];
    pub const FOLDER_OPEN: I = &["folder-open-symbolic", "document-open-symbolic"];
    pub const RUN: I = &["system-run-symbolic", "media-playback-start-symbolic"];
    pub const CUT: I = &["edit-cut-symbolic"];
    pub const COPY: I = &["edit-copy-symbolic"];
    pub const PASTE: I = &["edit-paste-symbolic"];
    pub const DUPLICATE: I = &["edit-duplicate-symbolic", "document-duplicate-symbolic", "edit-copy-symbolic"];
    pub const PATH: I = &["edit-copy-path-symbolic", "edit-copy-symbolic"];
    pub const WALLPAPER: I = &["preferences-desktop-wallpaper-symbolic", "image-x-generic-symbolic", "folder-pictures-symbolic"];
    pub const LINK: I = &["insert-link-symbolic", "link-symbolic", "emblem-symbolic-link-symbolic"];
    pub const SEND: I = &["document-send-symbolic", "send-to-symbolic", "mail-send-symbolic"];
    pub const RENAME: I = &["document-edit-symbolic", "edit-rename-symbolic", "edit-symbolic"];
    pub const EDIT: I = &["image-crop-symbolic", "applications-graphics-symbolic", "document-edit-symbolic"];
    pub const CONVERT: I = &["document-export-symbolic", "media-playlist-repeat-symbolic", "view-refresh-symbolic"];
    pub const COMPRESS: I = &["archive-insert-symbolic", "package-x-generic-symbolic"];
    pub const EXTRACT: I = &["archive-extract-symbolic", "document-save-as-symbolic"];
    pub const FONT: I = &["preferences-desktop-font-symbolic", "font-x-generic-symbolic"];
    pub const FILLS: I = &["office-chart-pie-symbolic", "drive-harddisk-symbolic"];
    pub const FIND: I = &["edit-find-symbolic", "system-search-symbolic"];
    pub const TRASH: I = &["user-trash-symbolic", "edit-delete-symbolic"];
    pub const EMPTY: I = &["trash-empty-symbolic", "user-trash-full-symbolic", "user-trash-symbolic"];
    pub const DELETE: I = &["edit-delete-shred-symbolic", "edit-delete-remove-symbolic", "window-close-symbolic"];
    pub const BACK: I = &["edit-undo-symbolic", "view-restore-symbolic"];
    pub const REDO: I = &["edit-redo-symbolic"];
    pub const HIGHLIGHT: I = &["tag-symbolic", "color-select-symbolic"];
    pub const CLEAR: I = &["edit-clear-symbolic", "edit-clear-all-symbolic"];
    pub const OWN: I = &["system-run-symbolic", "applications-system-symbolic"];
    pub const GIT: I = &["vcs-branch-symbolic", "git-symbolic", "media-playlist-shuffle-symbolic"];
    pub const SHARE: I = &["emblem-shared-symbolic", "folder-publicshare-symbolic", "network-workgroup-symbolic"];
    pub const ADMIN: I = &["security-high-symbolic", "dialog-password-symbolic", "changes-allow-symbolic"];
    pub const STAR: I = &["starred-symbolic"];
    pub const UNSTAR: I = &["non-starred-symbolic"];
    pub const RECENT: I = &["document-open-recent-symbolic"];
    pub const BOOKMARK: I = &["bookmark-new-symbolic", "user-bookmarks-symbolic", "bookmarks-symbolic"];
    pub const UNBOOKMARK: I = &["bookmark-remove-symbolic", "list-remove-symbolic"];
    pub const PROPERTIES: I = &["document-properties-symbolic"];
    pub const NEW_FOLDER: I = &["folder-new-symbolic"];
    pub const NEW_FILE: I = &["document-new-symbolic"];
    pub const TEMPLATE: I = &["folder-templates-symbolic", "document-new-from-template-symbolic", "document-new-symbolic"];
    pub const SELECT_ALL: I = &["edit-select-all-symbolic"];
    pub const SELECT: I = &["edit-select-symbolic", "edit-find-symbolic"];
    pub const INVERT: I = &["edit-select-invert-symbolic", "edit-select-none-symbolic", "object-flip-horizontal-symbolic"];
    pub const TERMINAL: I = &["utilities-terminal-symbolic", "terminal-symbolic"];
    pub const GRID: I = &["view-grid-symbolic", "view-app-grid-symbolic"];
    pub const SORT: I = &["view-sort-symbolic", "view-sort-ascending-symbolic"];
    pub const MORE: I = &["view-more-horizontal-symbolic", "overflow-menu-symbolic", "open-menu-symbolic"];
    pub const PIN: I = &["view-pin-symbolic", "pin-symbolic", "window-pin-symbolic"];
    pub const LEFT: I = &["go-previous-symbolic"];
    pub const RIGHT: I = &["go-next-symbolic"];
    pub const CLOSE: I = &["window-close-symbolic"];
    pub const CONNECT: I = &["network-server-symbolic", "network-connect-symbolic"];
    pub const EJECT: I = &["media-eject-symbolic"];
    pub const NETWORK: I = &["network-workgroup-symbolic", "network-server-symbolic"];
    pub const SETTINGS: I = &["preferences-system-symbolic", "emblem-system-symbolic", "configure-symbolic"];
    pub const ABOUT: I = &["help-about-symbolic", "dialog-information-symbolic"];
    pub const DESKTOP: I = &["user-desktop-symbolic", "computer-symbolic"];
    pub const DRIVE: I = &["drive-removable-media-symbolic", "media-removable-symbolic", "drive-harddisk-symbolic"];
    pub const MAIL: I = &["mail-send-symbolic", "mail-message-new-symbolic"];
    pub const BLUETOOTH: I = &["bluetooth-symbolic", "bluetooth-active-symbolic"];
    pub const ADD: I = &["list-add-symbolic"];
    pub const UNCOLLECT: I = &["list-remove-symbolic"];
    pub const COMMIT: I = &["object-select-symbolic", "emblem-ok-symbolic"];
    pub const DOWN: I = &["go-down-symbolic"];
    pub const UP: I = &["go-up-symbolic"];
    pub const INFO: I = &["dialog-information-symbolic", "help-about-symbolic"];
    pub const HISTORY: I = &["document-open-recent-symbolic"];
    pub const MOVE: I = &["go-jump-symbolic", "go-next-symbolic"];
}

/// how round a row is: the theme's Roundness, half a row at most (0: a square style)
fn row_round(t: &Theme) -> u8 {
    t.corner(ROW).round() as u8
}

/// the menus' shape, given to a menu and through it to the menus inside it: room round the rows,
/// corners that go round the rows' own, a soft shadow (the style's hard one where it has one);
/// the fill and the outline stay the theme's
pub fn look(t: &Theme) -> impl Fn(&mut egui::Style) + Send + Sync + 'static {
    let r = row_round(t);
    let soft = t.hard_shadow <= 0.0;
    move |s: &mut egui::Style| {
        egui::containers::menu::menu_style(s);
        s.spacing.item_spacing = vec2(6.0, 0.0);
        s.spacing.menu_margin = egui::Margin::same(EDGE as i8);
        s.visuals.menu_corner_radius = CornerRadius::same(if r == 0 { 0 } else { r + EDGE as u8 });
        s.visuals.disabled_alpha = 0.42;
        // (a floating thing's shadow, as the dialogs have it, a little closer)
        if soft {
            s.visuals.popup_shadow = egui::Shadow { blur: 22, ..s.visuals.window_shadow };
        }
    }
}

/// the menu a right click on something opens (where the pointer is, inside the window)
pub fn on(resp: &Response, sh: &mut Sh, add: impl FnOnce(&mut Ui, &mut Sh)) {
    let pop = egui::Popup::context_menu(resp);
    // (not open, not asked for: nothing to make, for each of a folder's thousands of things)
    if !pop.is_open() && !resp.secondary_clicked() {
        return;
    }
    pop.style(look(&sh.theme)).show(|ui| body(ui, sh, add));
}

/// the menu a click on a button opens under it
pub fn under(resp: &Response, sh: &mut Sh, add: impl FnOnce(&mut Ui, &mut Sh)) {
    egui::Popup::menu(resp).gap(4.0).style(look(&sh.theme)).show(|ui| body(ui, sh, add));
}

/// what is in a menu: all of it in reach in a window too short for it (it scrolls)
pub fn body(ui: &mut Ui, sh: &mut Sh, add: impl FnOnce(&mut Ui, &mut Sh)) {
    let frame = egui::Frame::popup(ui.style()).total_margin().sum().y;
    let room = (ui.ctx().content_rect().height() - frame - 8.0).max(ROW * 2.0);
    // (as tall as the window lets it be, not as a new area is guessed to be: 400)
    ui.set_max_height(room);
    let glide = ui.layer_id().id.with("menu-glide");
    let mut area = egui::ScrollArea::vertical().max_height(room);
    if let Some(to) = ui.data_mut(|d| d.remove_temp::<f32>(glide)) {
        area = area.vertical_scroll_offset(to);
    }
    let out = area.show(ui, |ui| add(ui, sh));
    // (more of it past an edge: the rows fade out there under an arrow, and the pointer resting
    // on it brings them in, as the wheel does)
    let (view, past) = (out.inner_rect, out.content_size.y - out.inner_rect.height());
    if past <= 0.5 {
        return;
    }
    let (fill, at) = (ui.visuals().window_fill(), out.state.clamped_offset().y);
    for (way, more) in [(-1.0, at > 0.5), (1.0, at < past - 0.5)] {
        if !more {
            continue;
        }
        let (edge, far) = if way > 0.0 { (view.bottom(), view.bottom() - 26.0) } else { (view.top(), view.top() + 26.0) };
        let mut mesh = egui::epaint::Mesh::default();
        for (x, y, c) in [(view.left(), far, Color32::TRANSPARENT), (view.right(), far, Color32::TRANSPARENT), (view.right(), edge, fill), (view.left(), edge, fill)] {
            mesh.colored_vertex(pos2(x, y), c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
        let c = pos2(view.center().x, edge - way * 8.0);
        ui.painter().add(egui::Shape::line(vec![c + vec2(-4.5, -2.0 * way), c + vec2(0.0, 2.5 * way), c + vec2(4.5, -2.0 * way)], Stroke::new(1.5, sh.theme.dim)));
        if ui.rect_contains_pointer(Rect::from_two_pos(pos2(view.left(), far), pos2(view.right(), edge))) {
            let to = (at + way * 420.0 * ui.input(|i| i.stable_dt).min(0.05)).clamp(0.0, past);
            ui.data_mut(|d| d.insert_temp(glide, to));
            ui.ctx().request_repaint();
        }
    }
}

/// a menu as it is being put together: whether anything is in it yet, a line waiting to be
/// drawn, and whether its rows have a picture column
#[derive(Clone, Copy, Default)]
struct Rows {
    pass: u64,
    any: bool,
    line: bool,
    bare: bool,
}

fn rows<R>(ui: &Ui, f: impl FnOnce(&mut Rows) -> R) -> R {
    let (id, pass) = (ui.layer_id().id.with("menu-rows"), ui.ctx().cumulative_pass_nr());
    ui.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Rows>(id);
        if s.pass != pass {
            *s = Rows { pass, ..Default::default() };
        }
        f(s)
    })
}

/// a line between two groups of rows: drawn once something follows it, so never first, last or
/// twice whatever rows are left out
pub fn sep(ui: &mut Ui) {
    rows(ui, |s| s.line = s.any);
}

/// this menu's rows have no pictures (a list of formats, of names): their words start at its edge
pub fn bare(ui: &mut Ui) {
    rows(ui, |s| s.bare = true);
}

/// before anything is put in a menu: the line that was waiting (4 px of air on each side of it)
pub fn lead(ui: &mut Ui, sh: &Sh) {
    let due = rows(ui, |s| {
        let due = s.line;
        (s.line, s.any) = (false, true);
        due
    });
    if due {
        let (rect, _) = ui.allocate_at_least(vec2(8.0, 9.0), Sense::hover());
        ui.painter().hline(rect.shrink2(vec2(3.0, 0.0)).x_range(), rect.center().y, Stroke::new(1.0, alpha(sh.theme.outline, 0.7)));
    }
}

/// a group's name over its rows (small and dim)
pub fn title(ui: &mut Ui, sh: &Sh, text: &str) {
    lead(ui, sh);
    let left = if rows(ui, |s| s.bare) { BARE } else { PAD };
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.0), sh.theme.dim);
    let (rect, _) = ui.allocate_at_least(vec2(left + g.size().x + BARE, 24.0), Sense::hover());
    ui.painter().galley(pos2(rect.left() + left, rect.bottom() - 6.0 - g.size().y), g, sh.theme.dim);
}

/// a few words in a menu that aren't a row (what it is waiting for, why it is empty)
pub fn note(ui: &mut Ui, sh: &Sh, text: &str) {
    lead(ui, sh);
    let left = if rows(ui, |s| s.bare) { BARE } else { PAD };
    let g = ui.painter().layout_job(text_job(text, 12.0, sh.theme.dim, 260.0, 4, false));
    let (rect, _) = ui.allocate_at_least(vec2(left + g.size().x + BARE, (g.size().y + 12.0).max(ROW - 2.0)), Sense::hover());
    ui.painter().galley(pos2(rect.left() + left, rect.center().y - g.size().y / 2.0), g, sh.theme.dim);
}

/// The colour of a row made to stand out: the accent, when it is a colour. In a theme whose
/// accent is a grey (or white, or black) like its text, a row in it looks like every other one:
/// there Strata's own orange, as its highlights have it, a shade darker on a light theme
pub fn standout(t: &Theme) -> Color32 {
    let a = t.accent;
    let (hi, lo) = (a.r().max(a.g()).max(a.b()) as i32, a.r().min(a.g()).min(a.b()) as i32);
    if hi - lo >= 40 {
        a
    } else if t.dark {
        Color32::from_rgb(255, 152, 0)
    } else {
        Color32::from_rgb(214, 110, 0)
    }
}

/// one row of a menu
pub struct Item<'a> {
    icons: ic::I,
    /// a picture in its own colours instead (an app's icon, a file's)
    pic: Option<Vec<String>>,
    label: &'a str,
    keys: String,
    /// a tick (false) or a dot (true) in the picture column, and whether it is on
    mark: Option<(bool, bool)>,
    danger: bool,
    accent: bool,
    faint: bool,
    on: bool,
    arrow: bool,
    open: bool,
}

impl<'a> Item<'a> {
    pub fn new(icons: ic::I, label: &'a str) -> Item<'a> {
        Item { icons, pic: None, label, keys: String::new(), mark: None, danger: false, accent: false, faint: false, on: true, arrow: false, open: false }
    }

    /// the keys of a command, at the row's right
    pub fn keys(mut self, sh: &Sh, command: &str) -> Self {
        self.keys = hint(sh, command);
        self
    }

    pub fn pic(mut self, names: Vec<String>) -> Self {
        self.pic = Some(names);
        self
    }

    /// a few words at its right, where its keys would be, and its own words dimmed: something that
    /// isn't here yet, but the row says more when it's pressed
    pub fn wants(mut self, words: &str) -> Self {
        self.keys = words.to_string();
        self.faint = true;
        self
    }

    /// in the error colour: it can't be taken back, or not easily
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// in the accent colour, words and picture: a row to find at a glance (`yes`: the setting for
    /// it is on)
    pub fn accent(mut self, yes: bool) -> Self {
        self.accent = yes;
        self
    }

    /// greyed when not
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    fn mark(mut self, dot: bool, on: bool) -> Self {
        self.mark = Some((dot, on));
        self
    }

    pub fn show(self, ui: &mut Ui, sh: &mut Sh) -> Response {
        lead(ui, sh);
        let bare = rows(ui, |s| s.bare) && self.mark.is_none();
        let (text, dim, error, r) = (sh.theme.text, sh.theme.dim, sh.theme.error, row_round(&sh.theme));
        let ink = if self.danger { error } else if self.faint { dim } else if self.accent { standout(&sh.theme) } else { text };
        let px = (PIC * ui.ctx().pixels_per_point()).round() as u32;
        let tex = match (&self.pic, bare || self.mark.is_some()) {
            (_, true) => None,
            (Some(names), _) => sh.icons.get_in(ui.ctx(), &names.iter().map(|s| s.as_str()).collect::<Vec<_>>(), px, None),
            (None, _) if self.icons.is_empty() => None,
            (None, _) => sh.icons.glyph_in(ui.ctx(), self.icons, PIC as u32, px, [ink.r(), ink.g(), ink.b()]),
        };
        let words = ui.painter().layout_job(text_job(self.label, 13.5, ink, 340.0, 1, false));
        let keys = (!self.keys.is_empty()).then(|| ui.painter().layout_no_wrap(self.keys.clone(), FontId::proportional(12.5), dim));
        let left = if bare { BARE } else { PAD + PIC + GAP };
        let want = left + words.size().x + keys.as_ref().map_or(0.0, |k| 28.0 + k.size().x) + if self.arrow { 24.0 } else { 0.0 } + BARE;
        ui.add_enabled(self.on, Row { name: self.label, words, keys, tex, mark: self.mark, danger: self.danger, arrow: self.arrow, open: self.open, left, want, ink, dim, r })
    }
}

/// a row as it is drawn (greyed whole, picture too, when it can't be used)
struct Row<'a> {
    name: &'a str,
    words: std::sync::Arc<egui::Galley>,
    keys: Option<std::sync::Arc<egui::Galley>>,
    tex: Option<egui::TextureId>,
    mark: Option<(bool, bool)>,
    danger: bool,
    arrow: bool,
    open: bool,
    left: f32,
    want: f32,
    ink: Color32,
    dim: Color32,
    r: u8,
}

impl egui::Widget for Row<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, resp) = ui.allocate_at_least(vec2(self.want, ROW), Sense::click());
        let enabled = ui.is_enabled();
        resp.widget_info(|| match self.mark {
            Some((dot, on)) => WidgetInfo::selected(if dot { Role::RadioButton } else { Role::CheckBox }, enabled, on, self.name),
            None => WidgetInfo::labeled(Role::Button, enabled, self.name),
        });
        // (reached with the keys past the end of a menu that scrolls: brought into sight)
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        // (pointed at, reached with the keys, or its menu open beside it: lit, inside the menu's
        // edge and as round as the theme's rows)
        let lit = ui.ctx().ease_bool(resp.id.with("lit"), enabled && (resp.hovered() || resp.has_focus() || self.open), 0.08);
        if lit > 0.0 {
            let down = resp.is_pointer_button_down_on();
            let fill = if self.danger { alpha(self.ink, if down { 0.26 } else { 0.16 } * lit) } else { alpha(self.ink, if down { 0.15 } else { 0.09 } * lit) };
            ui.painter().rect_filled(rect, CornerRadius::same(self.r), fill);
        }
        let mid = rect.center().y;
        let pic = Rect::from_center_size(pos2(rect.left() + PAD + PIC / 2.0, mid), vec2(PIC, PIC));
        match self.mark {
            Some((true, true)) => {
                ui.painter().circle_filled(pic.center(), 3.5, self.ink);
            }
            Some((false, true)) => {
                let at = |x: f32, y: f32| pic.min + vec2(x, y);
                ui.painter().add(egui::Shape::line(vec![at(3.2, 8.4), at(6.4, 11.4), at(12.8, 4.6)], Stroke::new(1.7, self.ink)));
            }
            Some(_) => {}
            None => {
                if let Some(id) = self.tex {
                    ui.painter().image(id, pic, UV, Color32::WHITE);
                }
            }
        }
        let at = Align2::LEFT_CENTER.align_size_within_rect(self.words.size(), Rect::from_min_max(pos2(rect.left() + self.left, mid), pos2(rect.left() + self.left, mid))).min;
        ui.painter().galley(at, self.words, self.ink);
        if self.arrow {
            let c = pos2(rect.right() - BARE - 2.0, mid);
            ui.painter().add(egui::Shape::line(vec![c + vec2(-2.5, -4.5), c + vec2(2.0, 0.0), c + vec2(-2.5, 4.5)], Stroke::new(1.5, self.dim)));
        }
        if let Some(k) = self.keys {
            ui.painter().galley(pos2(rect.right() - BARE - k.size().x, mid - k.size().y / 2.0), k, self.dim);
        }
        // (the hand over a row that can be picked, as in the shell's menus)
        if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
    }
}

/// a row: its picture and its words
pub fn item(ui: &mut Ui, sh: &mut Sh, icons: ic::I, label: &str) -> Response {
    Item::new(icons, label).show(ui, sh)
}

/// a row with the keys of its command at the right
pub fn item_keys(ui: &mut Ui, sh: &mut Sh, icons: ic::I, label: &str, command: &str) -> Response {
    Item::new(icons, label).keys(sh, command).show(ui, sh)
}

/// a row that throws something away: in the error colour, words and picture
pub fn danger(ui: &mut Ui, sh: &mut Sh, icons: ic::I, label: &str, command: &str) -> Response {
    Item::new(icons, label).keys(sh, command).danger().show(ui, sh)
}

/// a row that is on or off: a tick in the picture column when on
pub fn check(ui: &mut Ui, sh: &mut Sh, on: bool, label: &str) -> Response {
    Item::new(ic::NONE, label).mark(false, on).show(ui, sh)
}

/// as `check`, greyed when it can't be changed
pub fn check_if(ui: &mut Ui, sh: &mut Sh, can: bool, on: bool, label: &str) -> Response {
    Item::new(ic::NONE, label).mark(false, on).on(can).show(ui, sh)
}

/// one of several to pick from: a dot in the picture column on the one picked
pub fn radio(ui: &mut Ui, sh: &mut Sh, on: bool, label: &str) -> Response {
    Item::new(ic::NONE, label).mark(true, on).show(ui, sh)
}

/// a row that opens a menu beside it (an arrow at its right edge)
pub fn sub(ui: &mut Ui, sh: &mut Sh, icons: ic::I, label: &str, add: impl FnOnce(&mut Ui, &mut Sh)) -> Response {
    sub_of(ui, sh, Item::new(icons, label), add)
}

pub fn sub_of(ui: &mut Ui, sh: &mut Sh, mut item: Item, add: impl FnOnce(&mut Ui, &mut Sh)) -> Response {
    lead(ui, sh);
    // (lit while its menu is open, the pointer being in that one)
    let id = SubMenu::id_from_widget_id(ui.next_auto_id());
    item.open = MenuState::from_ui(ui, |s, _| s.open_item == Some(id));
    item.arrow = true;
    let resp = item.show(ui, sh);
    SubMenu::new().show(ui, &resp, |ui| body(ui, sh, add));
    resp
}
