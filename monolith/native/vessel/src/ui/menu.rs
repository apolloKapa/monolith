//! The menus (a tile's ⋯ and right-click menu, the icon menu). In Monolith's look they are drawn
//! as the shell's and Strata's are: rows 30 tall that light up inside the menu's edge, as round as
//! the theme's rows, a thin line between groups, an arrow where a menu opens beside its row, what
//! can't be taken back in the error colour; a square style's menus stay square. Without Monolith
//! they are the plain menus Vessel has always had.
//!
//! (The rows are taken from Strata, Monolith's file manager: monolith/native/strata/src/ui/menu.rs,
//! without its pictures. Keep in step with it.)

use egui::containers::menu::{MenuState, SubMenu};
use egui::{Align2, Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::{Theme, alpha, body};

/// a row's height
pub const ROW: f32 = 30.0;
/// the menu's edge to its rows
const EDGE: f32 = 5.0;
/// a row's edge to its words, and to what is at its right
const BARE: f32 = 12.0;

/// how round a row is: the theme's Roundness, half a row at most (0: a square style)
fn row_round(t: &Theme) -> u8 {
    t.corner(8.0, ROW).round() as u8
}

/// the menus' shape, given to a menu and through it to the menus inside it: room round the rows,
/// corners that go round the rows' own, a soft shadow (the style's hard one where it has one);
/// the fill and the outline stay the theme's
pub fn look(t: &Theme) -> impl Fn(&mut egui::Style) + Send + Sync + 'static {
    let (r, soft) = (row_round(t), t.hard_shadow <= 0.0);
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

/// the menu a click on a button opens under it
pub fn under(resp: &Response, t: &Theme, add: impl FnOnce(&mut Ui)) {
    if t.shell {
        egui::Popup::menu(resp).gap(4.0).style(look(t)).show(add);
    } else {
        egui::Popup::menu(resp).show(add);
    }
}

/// the menu a right click on something opens (where the pointer is)
pub fn on(resp: &Response, t: &Theme, add: impl FnOnce(&mut Ui)) {
    let pop = egui::Popup::context_menu(resp);
    // (not open, not asked for: nothing to make, for each of a library's tiles)
    if !pop.is_open() && !resp.secondary_clicked() {
        return;
    }
    if t.shell {
        pop.style(look(t)).show(add);
    } else {
        pop.show(add);
    }
}

/// a menu as it is being put together: whether anything is in it yet, and a line waiting to be
/// drawn
#[derive(Clone, Copy, Default)]
struct Rows {
    pass: u64,
    any: bool,
    line: bool,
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

/// a line between two groups of rows (in Monolith's look drawn once something follows it, so
/// never first, last or twice)
pub fn sep(ui: &mut Ui, t: &Theme) {
    if t.shell {
        rows(ui, |s| s.line = s.any);
    } else {
        ui.separator();
    }
}

/// before anything is put in a menu: the line that was waiting (4 px of air on each side of it)
fn lead(ui: &mut Ui, t: &Theme) {
    let due = rows(ui, |s| {
        let due = s.line;
        (s.line, s.any) = (false, true);
        due
    });
    if due {
        let (rect, _) = ui.allocate_at_least(vec2(8.0, 9.0), Sense::hover());
        ui.painter().hline(rect.shrink2(vec2(3.0, 0.0)).x_range(), rect.center().y, Stroke::new(1.0, alpha(t.border, 0.7)));
    }
}

/// a row as it is drawn (greyed whole when it can't be used)
struct Row<'a> {
    name: &'a str,
    words: std::sync::Arc<egui::Galley>,
    danger: bool,
    arrow: bool,
    open: bool,
    want: f32,
    ink: Color32,
    dim: Color32,
    r: u8,
}

impl egui::Widget for Row<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, resp) = ui.allocate_at_least(vec2(self.want, ROW), Sense::click());
        let enabled = ui.is_enabled();
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, self.name));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        // (pointed at, reached with the keys, or its menu open beside it: lit, inside the menu's
        // edge and as round as the theme's rows)
        let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), enabled && (resp.hovered() || resp.has_focus() || self.open), super::takes(0.08));
        if lit > 0.0 {
            let down = resp.is_pointer_button_down_on();
            let fill = if self.danger { alpha(self.ink, if down { 0.26 } else { 0.16 } * lit) } else { alpha(self.ink, if down { 0.15 } else { 0.09 } * lit) };
            ui.painter().rect_filled(rect, CornerRadius::same(self.r), fill);
        }
        let mid = rect.center().y;
        let at = Align2::LEFT_CENTER.align_size_within_rect(self.words.size(), Rect::from_min_max(pos2(rect.left() + BARE, mid), pos2(rect.left() + BARE, mid))).min;
        ui.painter().galley(at, self.words, self.ink);
        if self.arrow {
            let c = pos2(rect.right() - BARE - 2.0, mid);
            ui.painter().add(egui::Shape::line(vec![c + vec2(-2.5, -4.5), c + vec2(2.0, 0.0), c + vec2(-2.5, 4.5)], Stroke::new(1.5, self.dim)));
        }
        resp
    }
}

fn row(ui: &mut Ui, t: &Theme, label: &str, enabled: bool, danger: bool, arrow: bool, open: bool) -> Response {
    lead(ui, t);
    let ink = if danger { t.danger } else { t.text };
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), body(13.5), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(340.0);
    let words = ui.painter().layout_job(job);
    let want = BARE + words.size().x + if arrow { 24.0 } else { 0.0 } + BARE;
    ui.add_enabled(enabled, Row { name: label, words, danger, arrow, open, want, ink, dim: t.muted, r: row_round(t) })
}

/// a row
pub fn item(ui: &mut Ui, t: &Theme, label: &str) -> Response {
    item_if(ui, t, true, label)
}

/// a row, greyed when it can't be used
pub fn item_if(ui: &mut Ui, t: &Theme, enabled: bool, label: &str) -> Response {
    if !t.shell {
        return ui.add_enabled(enabled, egui::Button::new(label));
    }
    row(ui, t, label, enabled, false, false, false)
}

/// a row that throws something away: in the error colour
pub fn danger(ui: &mut Ui, t: &Theme, label: &str) -> Response {
    if !t.shell {
        return ui.button(label);
    }
    row(ui, t, label, true, true, false, false)
}

/// a row that opens a menu beside it (an arrow at its right edge)
pub fn sub(ui: &mut Ui, t: &Theme, label: &str, add: impl FnOnce(&mut Ui)) {
    if !t.shell {
        ui.menu_button(label, add);
        return;
    }
    // (lit while its menu is open, the pointer being in that one)
    let id = SubMenu::id_from_widget_id(ui.next_auto_id());
    let open = MenuState::from_ui(ui, |s, _| s.open_item == Some(id));
    let resp = row(ui, t, label, true, false, true, open);
    SubMenu::new().show(ui, &resp, add);
}
