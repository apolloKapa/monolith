//! A game's page: what it is, how long it takes, its saves and their copies, its achievements.

use super::*;
use crate::about::{self, About, Found};
use crate::achievements::{self, Achievement};
use crate::saves::{self, Backup, From, Made, Places};
use crate::ui::pics::{self, to_color_image};
use egui::{PointerButton, TextureOptions};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};

type Draw = Box<dyn FnOnce() -> Option<RgbaImage> + Send>;

/// the page's pictures, fetched and made on threads of their own (they end with the page)
struct Shown {
    have: HashMap<String, Option<TextureHandle>>,
    jobs: Sender<(String, Draw)>,
    done: Receiver<(String, Option<RgbaImage>)>,
}

impl Shown {
    fn new(ctx: &egui::Context) -> Shown {
        let (jobs, rx) = channel::<(String, Draw)>();
        let (tx, done) = channel();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, tx, ctx) = (rx.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let Ok((key, draw)) = rx.lock().unwrap_or_else(|e| e.into_inner()).recv() else { return };
                if tx.send((key, draw())).is_err() {
                    return;
                }
                ctx.request_repaint();
            });
        }
        Shown { have: HashMap::new(), jobs, done }
    }

    /// a picture, once it's there (None: not yet, or it can't be had)
    fn get(&mut self, ctx: &egui::Context, key: String, draw: impl FnOnce() -> Option<RgbaImage> + Send + 'static) -> Option<TextureHandle> {
        while let Ok((k, img)) = self.done.try_recv() {
            let tex = img.map(|i| ctx.load_texture(format!("page-{k}"), to_color_image(&i), TextureOptions::LINEAR));
            self.have.insert(k, tex);
        }
        if let Some(t) = self.have.get(&key) {
            return t.clone();
        }
        self.have.insert(key.clone(), None);
        let _ = self.jobs.send((key, Box::new(draw)));
        None
    }

    /// one from the web, no bigger than it's shown; blurred when it's private
    fn web(&mut self, ctx: &egui::Context, urls: &[&str], most: u32, blur: bool) -> Option<TextureHandle> {
        let urls: Vec<String> = urls.iter().filter(|u| !u.is_empty()).map(|u| u.to_string()).collect();
        self.get(ctx, format!("{blur}-{most}-{}", urls.join(" ")), move || {
            let img = urls.iter().find_map(|u| about::picture(u))?;
            let img = if img.width() > most { image::imageops::thumbnail(&img, most, (img.height() * most / img.width()).max(1)) } else { img };
            Some(if blur { imaging::blurred(&img) } else { img })
        })
    }
}

/// fills `rect` with a picture, cut where its shape is another one
fn fill(ui: &egui::Ui, tex: &TextureHandle, rect: Rect, r: f32) {
    let (s, want) = (tex.size_vec2(), rect.width() / rect.height().max(1.0));
    let is = s.x / s.y.max(1.0);
    let uv = if is > want { vec2(want / is, 1.0) } else { vec2(1.0, is / want) };
    egui::Image::from_texture((tex.id(), rect.size())).uv(Rect::from_center_size(pos2(0.5, 0.5), uv)).corner_radius(r).paint_at(ui, rect);
}

type Kept = (Places, Vec<Backup>);
type Got = (Option<Vec<Achievement>>, HashMap<String, f64>);

pub struct Page {
    pub eid: String,
    pics: Shown,
    /// Steam's word on it, for the number it was asked with
    look: Option<Result<Found, String>>,
    look_job: Option<Job<(String, Found)>>,
    looked_for: Option<String>,
    /// which game is it? (what's typed, what was found)
    asking: bool,
    find: String,
    hits: Option<Result<Vec<(String, String)>, String>>,
    hits_job: Option<Job<Vec<(String, String)>>>,
    kept: Option<Kept>,
    kept_job: Option<Job<Kept>>,
    got: Option<Got>,
    got_job: Option<Job<Got>>,
    /// the screenshot shown big
    big: Option<usize>,
    /// pictures for adults were asked for
    adult: bool,
    all_kept: bool,
    all_got: bool,
    /// what is typed for how long it takes
    beat: Option<String>,
    close: bool,
}

impl Page {
    pub fn new(eid: &str, ctx: &egui::Context) -> Page {
        Page {
            eid: eid.into(), pics: Shown::new(ctx), look: None, look_job: None, looked_for: None, asking: false, find: String::new(), hits: None,
            hits_job: None, kept: None, kept_job: None, got: None, got_job: None, big: None, adult: false, all_kept: false, all_got: false,
            beat: None, close: false,
        }
    }

    /// its saves and achievements are looked at again (it was played, or something was copied)
    pub fn again(&mut self) {
        self.kept_job = None;
        self.got_job = None;
        self.got = None;
    }

    fn look_up(&mut self, ctx: &egui::Context, e: &Entry, again: bool) {
        let e = e.clone();
        self.looked_for = Some(e.steam.clone());
        self.look = None;
        self.look_job = Some(Job::start(ctx, move |_| about::look(&e, again)));
    }

    #[cfg(test)]
    pub fn big(&self) -> Option<usize> {
        self.big
    }

    /// (for the pictures of it)
    #[cfg(test)]
    pub fn ask_which(&mut self) {
        self.asking = true;
        self.hits = Some(Ok(vec![("1".into(), "Glass Orchard: Remastered".into()), ("2".into(), "The Glass Orchard".into())]));
    }

    fn about(&self) -> Option<&About> {
        match &self.look {
            Some(Ok(Found::Game(a))) => Some(a),
            _ => None,
        }
    }
}

/// hours and minutes as people type them: "12", "12.5", "12h 30m", "12:30", "45m". None: it isn't one
fn minutes(s: &str) -> Option<i64> {
    let s: String = s.to_lowercase().replace(',', ".").split_whitespace().collect();
    let num = |t: &str| if t.is_empty() { Some(0.0) } else { t.parse::<f64>().ok().filter(|n| (0.0..100_000.0).contains(n)) };
    let whole = |h: f64, m: f64| Some((h * 60.0 + m).round() as i64);
    if s.is_empty() {
        return Some(0);
    }
    if let Some((h, m)) = s.split_once(':') {
        return whole(num(h)?, num(m)?);
    }
    let (h, rest) = match s.split_once('h') {
        Some((h, r)) => (num(h).filter(|_| !h.is_empty())?, r.trim_start_matches("ours").trim_start_matches("our")),
        None if s.contains('m') => (0.0, s.as_str()),
        None => return whole(num(&s)?, 0.0),
    };
    whole(h, num(rest.trim_end_matches("inutes").trim_end_matches("in").trim_end_matches('m'))?)
}

/// "Today 13:40", "3 May 2026, 13:40"
fn exactly(ts: i64) -> String {
    let clock = util::strftime("%H:%M", ts);
    match util::human_when(ts).as_str() {
        "today" => format!("Today {clock}"),
        "yesterday" => format!("Yesterday {clock}"),
        _ => format!("{}, {clock}", util::strftime("%-d %b %Y", ts)),
    }
}

fn day(ts: i64) -> String {
    util::strftime("%-d %b %Y", ts)
}

/// a small heading over a value
fn fact(ui: &mut egui::Ui, t: &Theme, what: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        super::super::label(ui, what, body(12.0), t.muted);
        super::super::label(ui, value, bold(14.5), t.text);
    });
}

fn card<R>(ui: &mut egui::Ui, t: &Theme, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    panel_frame(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 9.0;
        h2(ui, t, title);
        add(ui)
    }).inner
}

impl VesselApp {
    pub fn open_page(&mut self, ctx: &egui::Context, eid: &str) {
        self.opening = None;
        if self.entries.iter().any(|e| e.id == eid) {
            self.page = Some(Page::new(eid, ctx));
        }
    }

    /// a click on a cover opens its page, once it's clear it wasn't the first half of a double-click
    pub(super) fn open_soon(&mut self, ui: &egui::Ui, resp: &egui::Response, eid: &str) {
        if resp.double_clicked() {
            self.opening = None;
        } else if resp.clicked() {
            let wait = ui.ctx().options(|o| o.input_options.max_double_click_delay);
            self.opening = Some((eid.into(), ui.input(|i| i.time) + wait));
        }
    }

    pub(super) fn page_poll(&mut self, ctx: &egui::Context) {
        if let Some((eid, at)) = self.opening.clone() {
            let left = at - ctx.input(|i| i.time);
            if !self.dialogs.is_empty() || self.launcher.is_starting(&eid) {
                self.opening = None;
            } else if left <= 0.0 {
                self.open_page(ctx, &eid);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
        // (removed, or made private meanwhile: the page goes with it)
        let gone = self.page.as_ref().is_some_and(|p| !self.entries.iter().any(|e| e.id == p.eid && !(e.nsfw && self.nsfw_private())));
        if gone {
            self.page = None;
        }
    }

    /// Escape and the mouse's Back: out of the big picture, then out of the page
    pub(super) fn page_keys(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.page else { return };
        let menu = egui::Popup::is_any_open(ctx);
        let typing = ctx.egui_wants_keyboard_input();
        let back = ctx.input(|i| i.pointer.button_pressed(PointerButton::Extra1)) || (!menu && !typing && ctx.input(|i| i.key_pressed(Key::Escape)));
        if let Some(n) = p.big {
            let all = p.about().map_or(0, |a| a.shots.len());
            let step = ctx.input(|i| i.key_pressed(Key::ArrowRight) as usize + (i.key_pressed(Key::ArrowLeft) as usize) * (all.max(1) - 1));
            p.big = if back || all == 0 { None } else { Some((n + step) % all) };
        } else if back {
            self.page = None;
        } else if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::F))) {
            self.page = None;
            self.focus_search = true;
        }
    }

    /// the page in place of the library; false: there's none open
    pub(super) fn page(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(mut p) = self.page.take() else { return false };
        let Some(e) = self.entries.iter().find(|e| e.id == p.eid).cloned() else { return false };
        self.on_page = true;
        self.page_work(ui.ctx(), &mut p, &e);
        let t = self.t;
        if Btn::new("‹  Library").tip("Back to the library (Escape)").show(ui, &t).clicked() {
            p.close = true;
        }
        const AIR: f32 = 10.0;
        let list_h = ui.available_height() - 34.0;
        let at = ui.cursor().min;
        let area = Rect::from_min_size(pos2(at.x - AIR, at.y - 4.0), vec2(ui.available_width() + AIR * 2.0, list_h + 4.0));
        self.hit.clear();
        self.hit.push((e.id.clone(), area));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().id_salt(("page", &e.id)).auto_shrink([false, false]).max_height(list_h + 4.0).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: AIR as i8, right: AIR as i8, top: 4, bottom: 14 }).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 4.0);
                    self.page_head(ui, &mut p, &e);
                    self.page_cards(ui, &mut p, &e);
                });
            });
        });
        let y = ui.cursor().min.y;
        let row = Rect::from_min_max(pos2(at.x, y), pos2(at.x + area.width() - AIR * 2.0, ui.max_rect().bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(row), |ui| self.status_row(ui));
        self.big_picture(ui.ctx(), &mut p, &e);
        self.on_page = false;
        if !p.close {
            self.page = Some(p);
        }
        true
    }

    /// what the page needs is looked up on threads; what they found is taken in
    fn page_work(&mut self, ctx: &egui::Context, p: &mut Page, e: &Entry) {
        // (by itself for games only, and never for private ones: their names stay here unless you ask)
        let by_itself = self.s.look_up && e.kind == "game" && !e.nsfw;
        if p.looked_for.as_ref() != Some(&e.steam) && (by_itself || about::cached(&e.steam).is_some()) {
            p.look_up(ctx, e, false);
        }
        if let Some(r) = p.look_job.as_mut().and_then(|j| j.poll()) {
            p.look_job = None;
            p.look = Some(r.map(|(id, found)| {
                if id != e.steam {
                    p.looked_for = Some(id.clone());
                    self.mark(&e.id, move |x| x.steam = id);
                }
                found
            }));
            p.got = None;
            p.got_job = None;
        }
        if let Some(r) = p.hits_job.as_mut().and_then(|j| j.poll()) {
            p.hits_job = None;
            p.hits = Some(r);
        }
        if p.kept_job.is_none() && p.kept.is_none() {
            p.kept_job = Some(self.look_for_saves(ctx, e));
        }
        if let Some(r) = p.kept_job.as_mut().and_then(|j| j.poll()) {
            p.kept_job = None;
            p.kept = Some(r.unwrap_or_default());
        }
        if p.got.is_none() && p.got_job.is_none() && about::is_number(&e.steam) {
            let id = e.steam.clone();
            p.got_job = Some(Job::start(ctx, move |_| {
                let all = achievements::of(&id);
                let shares = if all.is_some() { about::shares(&id) } else { HashMap::new() };
                Ok((all, shares))
            }));
        }
        if let Some(r) = p.got_job.as_mut().and_then(|j| j.poll()) {
            p.got_job = None;
            p.got = Some(r.unwrap_or_default());
        }
    }

    fn look_for_saves(&self, ctx: &egui::Context, e: &Entry) -> Job<Kept> {
        let (e, s) = (e.clone(), self.s.clone());
        Job::start(ctx, move |_| {
            let list = if e.saves.is_empty() { saves::list(s.look_up || s.save_backups) } else { None };
            Ok((saves::places(&e, &s, list.as_deref()), saves::backups(&e, &s)))
        })
    }

    fn page_head(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let w = ui.available_width();
        let small = w < 620.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, if small { 150.0 } else { (w * 0.2).clamp(170.0, 280.0) }), Sense::hover());
        let r = t.card(14.0);
        let blur = self.blur(e);
        // (first its own cover, soft; Steam's wide picture once it's there)
        ui.painter().rect_filled(rect, r, t.surface2);
        let key = pics::Key { id: e.id.clone(), name: e.name.clone(), cover: e.cover.clone(), icon: e.icon.clone(), w: 480, h: 130, shape: Shape::Cover, blur: true };
        if let Some(tex) = p.pics.get(&ctx, format!("under-{}-{}", e.cover, e.icon), move || Some(pics::make(&key).0)) {
            fill(ui, &tex, rect, r);
        }
        if let Some(a) = p.about().cloned() {
            if let Some(tex) = p.pics.web(&ctx, &[&a.wide[0], &a.wide[1]], 1920, (blur || (a.adult && !e.nsfw && !p.adult)) && !(blur && resp.hovered())) {
                let in_ = ctx.animate_bool_with_time(Id::unique(("page-wide", &e.id, &a.app)), true, super::super::takes(0.25));
                // (beside the page's flow: nothing under it moves when it comes)
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                child.multiply_opacity(in_);
                fill(&child, &tex, rect, r);
            }
        }
        if t.frame > 0.0 {
            ui.painter().rect_stroke(rect, r, t.card_stroke(), StrokeKind::Inside);
        }
        let cw = if small { 96.0 } else { 150.0 };
        let over = if small { 84.0 } else { 126.0 };
        let cover = Rect::from_min_size(pos2(rect.left() + if small { 12.0 } else { 22.0 }, rect.bottom() - over), vec2(cw, cw * 1.5));
        ui.horizontal_top(|ui| {
            ui.add_space(cover.right() - rect.left() + 18.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let name = format!("{}{}", if e.favorite { "★ " } else { "" }, e.name);
                elided_label(ui, &name, bold(if small { 20.0 } else { 26.0 }), t.text, ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    self.running_badge(ui, e);
                    let rl = runners::runner_label_kept(e, &self.s);
                    if e.runner != "native" { badge_accent(ui, &t, &rl) } else { badge_plain(ui, &t, &rl) };
                    if e.nsfw {
                        badge_nsfw(ui, &t, "NSFW");
                    }
                    if e.vr {
                        badge_accent(ui, &t, "VR");
                    }
                    if e.hidden {
                        badge_plain(ui, &t, "Hidden");
                    }
                });
                ui.horizontal(|ui| {
                    self.play_button(ui, e, false);
                    if Btn::new("Edit…").show(ui, &t).clicked() {
                        self.edit(&e.id);
                    }
                    self.more_button(ui, e);
                });
            });
        });
        // (over the wide picture's edge)
        t.lift_shadow(ui.painter(), cover, t.corner(10.0, cover.height()), 0.4);
        let pointed = ui.rect_contains_pointer(cover);
        self.pics.paint(ui, e, cover, Shape::Cover, blur && !pointed, t.corner(10.0, cover.height()), t.surface2);
        let edge = if t.frame > 0.0 { t.card_stroke() } else { Stroke::new(1.0, super::super::alpha(Color32::WHITE, if t.light { 0.0 } else { 0.08 })) };
        ui.painter().rect_stroke(cover, t.corner(10.0, cover.height()), edge, StrokeKind::Inside);
        let below = cover.bottom() + 10.0 - ui.cursor().min.y;
        if below > 0.0 {
            ui.add_space(below);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(30.0, 8.0);
            ui.add_space(4.0);
            fact(ui, &t, "Played", &if e.playtime > 0 { util::human_time(e.playtime) } else { "Not yet".into() });
            fact(ui, &t, "Last played", &util::cap_first(&util::human_when(e.last_played)));
            if e.added > 0 {
                fact(ui, &t, "Added", &day(e.added));
            }
            if let Some(a) = p.about() {
                if !a.released.is_empty() {
                    fact(ui, &t, "Released", &a.released);
                }
                if a.score > 0 {
                    fact(ui, &t, "Metacritic", &a.score.to_string());
                }
            }
        });
        ui.add_space(4.0);
    }

    fn page_cards(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        let w = ui.available_width();
        if w < 760.0 {
            self.about_card(ui, p, e);
            self.time_card(ui, p, e);
            self.saves_card(ui, p, e);
            self.got_card(ui, p, e);
            return;
        }
        let gap = 14.0;
        let right = (w * 0.40).clamp(330.0, 460.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(w - right - gap, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w - right - gap);
                self.about_card(ui, p, e);
            });
            ui.allocate_ui_with_layout(vec2(right, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right);
                self.time_card(ui, p, e);
                self.saves_card(ui, p, e);
                self.got_card(ui, p, e);
            });
        });
    }

    // ---- what it is --------------------------------------------------------------------------------

    fn about_card(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let what = if e.kind == "game" { "About the game" } else { "About it" };
        card(ui, &t, what, |ui| {
            if p.asking {
                muted_wrap(ui, &t, "Which game is it on Steam?");
                self.which_one(ui, p, e, None);
                return;
            }
            if p.look_job.is_some() {
                muted(ui, &t, "Asking Steam…");
                return;
            }
            match p.look.clone() {
                Some(Ok(Found::Game(a))) => self.about_text(ui, p, e, &a),
                Some(Ok(Found::Ask(list))) => {
                    muted_wrap(ui, &t, &format!("Nothing on Steam is called just “{}”. Is it one of these?", e.name));
                    self.which_one(ui, p, e, Some(list));
                }
                Some(Ok(Found::Nowhere)) => {
                    muted_wrap(ui, &t, if e.steam == "-" { "You said it isn't on Steam, so there's nothing to show about it here." }
                        else { "Steam has nothing by this name, so there's nothing to show about it here." });
                    if Btn::new("Look for it…").show(ui, &t).clicked() {
                        p.asking = true;
                    }
                }
                Some(Err(why)) => {
                    muted_wrap(ui, &t, &format!("Steam couldn't be asked: {}.", why.trim_end_matches('.')));
                    super::super::flow(ui, &t, |ui| {
                        if Btn::new("Try again").show(ui, &t).clicked() {
                            p.look_up(&ctx, e, true);
                        }
                        if Btn::new("Look for it…").show(ui, &t).clicked() {
                            p.asking = true;
                        }
                    });
                }
                None => {
                    muted_wrap(ui, &t, &format!("Its description, screenshots and playing time can come from Steam. That sends its name ({}) there.", e.name));
                    super::super::flow(ui, &t, |ui| {
                        if Btn::new("Look it up on Steam").show(ui, &t).clicked() {
                            p.look_up(&ctx, e, false);
                        }
                    });
                }
            }
        });
    }

    fn about_text(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry, a: &About) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        if !a.text.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(&a.text).font(body(14.0)).color(t.text)).wrap());
        }
        if !a.genres.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for g in &a.genres {
                    badge_plain(ui, &t, g);
                }
            });
        }
        let by = if a.publishers.is_empty() || a.publishers == a.makers { a.makers.clone() } else { format!("{} · published by {}", a.makers, a.publishers) };
        if !by.is_empty() {
            muted_wrap(ui, &t, &format!("By {by}"));
        }
        if !a.shots.is_empty() {
            ui.add_space(2.0);
            let private = self.blur(e);
            let adult = a.adult && !e.nsfw && !p.adult;
            if adult {
                super::super::flow(ui, &t, |ui| {
                    muted(ui, &t, "Its pictures are for adults.");
                    if Btn::new("Show them").show(ui, &t).clicked() {
                        p.adult = true;
                    }
                });
            }
            let (w, gap) = (ui.available_width(), 8.0);
            let cols = ((w / 230.0) as usize).clamp(2, 4);
            let sw = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
            let size = vec2(sw, (sw * 9.0 / 16.0).round());
            let rows: Vec<(usize, &(String, String))> = a.shots.iter().enumerate().collect();
            for row in rows.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (i, (thumb, _)) in row {
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let r = t.corner(9.0, size.y);
                        ui.painter().rect_filled(rect, r, t.surface2);
                        let hide = adult || (private && !resp.hovered());
                        if let Some(tex) = p.pics.web(&ctx, &[thumb], 600, hide) {
                            fill(ui, &tex, rect, r);
                        }
                        if resp.hovered() {
                            ui.painter().rect_stroke(rect, r, Stroke::new(2.0, t.accent), StrokeKind::Inside);
                        }
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Screenshot {}", i + 1)));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !adult {
                            p.big = Some(*i);
                        }
                    }
                });
            }
        }
        ui.add_space(2.0);
        super::super::flow(ui, &t, |ui| {
            if Btn::new("Open on Steam").tip("Its page in your browser").show(ui, &t).clicked() {
                runners::open_path(&format!("https://store.steampowered.com/app/{}", a.app));
            }
            if Btn::new("Not this game?").tip(format!("Steam calls it “{}”. Pick another one, or none", a.name)).show(ui, &t).clicked() {
                p.asking = true;
            }
        });
    }

    /// picking the game on Steam: what was found, a name or an address to look for, or none of them
    fn which_one(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry, found: Option<Vec<(String, String)>>) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let mut picked: Option<String> = None;
        let list = match &p.hits {
            Some(Ok(l)) => Some(l.clone()),
            Some(Err(why)) => {
                muted_wrap(ui, &t, &format!("Steam couldn't be asked: {}.", why.trim_end_matches('.')));
                None
            }
            None => found,
        };
        if let Some(list) = &list {
            if list.is_empty() {
                muted(ui, &t, "Nothing found by that name.");
            }
            for (id, name) in list.iter().take(8) {
                if Btn::new(name.clone()).show(ui, &t).clicked() {
                    picked = Some(id.clone());
                }
            }
        }
        let mut go = false;
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            go = Btn::new("Look").enabled(p.hits_job.is_none()).show(ui, &t).clicked();
            let r = ui.add(field(&mut p.find, "Its name, or the address of its page on Steam").desired_width(ui.available_width()));
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        }));
        if go && !p.find.trim().is_empty() {
            match about::number_in(&p.find).filter(|_| p.find.contains('/')) {
                Some(n) => picked = Some(n),
                None => {
                    let name = p.find.trim().to_string();
                    p.hits_job = Some(Job::start(&ctx, move |_| about::search(&name)));
                }
            }
        }
        super::super::flow(ui, &t, |ui| {
            if Btn::new("It isn't on Steam").show(ui, &t).clicked() {
                picked = Some("-".into());
            }
            if p.asking && Btn::new("Cancel").show(ui, &t).clicked() {
                p.asking = false;
                p.hits = None;
            }
        });
        if let Some(id) = picked {
            p.asking = false;
            p.hits = None;
            p.find.clear();
            p.kept = None;
            p.got = None;
            let new = Entry { steam: id.clone(), ..e.clone() };
            self.mark(&e.id, move |x| x.steam = id);
            p.look_up(&ctx, &new, false);
        }
    }

    fn big_picture(&mut self, ctx: &egui::Context, p: &mut Page, e: &Entry) {
        let t = self.t;
        let Some((n, shots)) = p.big.zip(p.about().map(|a| a.shots.clone())).filter(|(n, s)| *n < s.len()) else {
            p.big = None;
            return;
        };
        let _ = e;
        let (thumb, whole) = &shots[n];
        let all = ctx.content_rect();
        egui::Area::new(Id::unique("page-big")).order(egui::Order::Foreground).fixed_pos(all.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(all.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(225));
            let room = rect.shrink2(vec2(if rect.width() > 700.0 { 64.0 } else { 12.0 }, 34.0));
            let mut size = vec2(room.width(), room.width() * 9.0 / 16.0);
            if size.y > room.height() {
                size = vec2(room.height() * 16.0 / 9.0, room.height());
            }
            let at = Rect::from_center_size(rect.center(), size);
            let small = p.pics.web(ctx, &[thumb], 600, false);
            if let Some(tex) = p.pics.web(ctx, &[whole], 2560, false).or(small) {
                fill(ui, &tex, at, t.card(10.0));
            }
            ui.painter().text(pos2(rect.center().x, rect.bottom() - 16.0), egui::Align2::CENTER_CENTER, format!("{} of {}", n + 1, shots.len()), body(12.5), Color32::from_white_alpha(170));
            if shots.len() > 1 {
                for (sign, x, step, tip) in [("‹", rect.left() + 32.0, shots.len() - 1, "The one before"), ("›", rect.right() - 32.0, 1, "The next one")] {
                    let b = Rect::from_center_size(pos2(x, rect.center().y), vec2(38.0, 38.0));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(b));
                    if Btn::new(sign).kind(Kind::Round).size(18.0).tip(tip).show(&mut child, &t).clicked() {
                        p.big = Some((n + step) % shots.len());
                    }
                }
            }
            if resp.clicked() {
                p.big = None;
            }
        });
    }

    // ---- how long it takes ---------------------------------------------------------------------------

    fn time_card(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        if e.kind != "game" {
            return;
        }
        let t = self.t;
        card(ui, &t, "Time to beat", |ui| {
            if let Some(a) = p.about().filter(|a| a.typical > 0) {
                muted_wrap(ui, &t, &format!("On Steam, half of its players have played it for {} or more.", util::human_time(a.typical * 60)));
            }
            let shown = if e.beat > 0 { util::human_time(e.beat * 60) } else { String::new() };
            let mut text = p.beat.clone().unwrap_or_else(|| shown.clone());
            super::super::flow(ui, &t, |ui| {
                muted(ui, &t, "It takes");
                let r = ui.add(field(&mut text, "12h 30m").desired_width(84.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "How long it takes"));
                if r.has_focus() || r.changed() {
                    p.beat = Some(text.clone());
                }
                if r.lost_focus() {
                    match minutes(&text) {
                        Some(m) => {
                            p.beat = None;
                            if m != e.beat && text.trim() != shown {
                                self.mark(&e.id, move |x| x.beat = m);
                            }
                        }
                        None => {
                            p.beat = None;
                            self.say(format!("“{}” isn't a time: type hours, like 12, 12.5 or 12h 30m.", text.trim()), 10.0);
                        }
                    }
                }
                if Btn::new("HowLongToBeat").tip("Opens the site in your browser with this game's name, to see how long its story takes").show(ui, &t).clicked() {
                    runners::open_path(&format!("https://howlongtobeat.com/?q={}", net::quote(&e.name, false)));
                }
            });
            if e.beat > 0 {
                let part = e.playtime as f32 / (e.beat * 60) as f32;
                progress(ui, &t, Some(part), ui.available_width());
                let left = e.beat * 60 - e.playtime;
                muted(ui, &t, &if left > 59 { format!("{:.0} % · {} to go", part * 100.0, util::human_time(left)) } else { "You've played it that long".into() });
            }
        });
    }

    // ---- its saves ---------------------------------------------------------------------------------

    fn saves_card(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        card(ui, &t, "Save backups", |ui| {
            let Some((places, backups)) = p.kept.clone() else {
                muted(ui, &t, "Looking for its saves…");
                return;
            };
            let said = match places.from {
                From::You => "Where you said its saves are:",
                From::List => "Its saves are here:",
                From::Seen => "It seems to keep its saves here:",
                From::Nowhere if e.saves.is_empty() => "Its saves aren't found yet. Vessel looks again after you've played it, or you can say where they are.",
                From::Nowhere => "The folder you picked isn't there, or holds more than this game's saves.",
            };
            muted_wrap(ui, &t, said);
            for path in places.paths.iter().take(4) {
                let short = path.split_once("/drive_c/").map_or_else(|| path.replacen(&util::home(), "~", 1), |(_, x)| format!("C:/{x}"));
                let r = elided_left(ui, &short, body(12.5), t.text, ui.available_width()).interact(Sense::click());
                if r.on_hover_text(format!("{path}\nClick to open it")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    runners::open_path(&if isdir(path) { path.clone() } else { dirname(path) });
                }
            }
            if places.paths.len() > 4 {
                muted(ui, &t, &format!("and {} more", places.paths.len() - 4));
            }
            if places.registry && e.saves.is_empty() {
                muted_wrap(ui, &t, "Some of what it saves is in Windows' registry, which isn't copied.");
            }
            super::super::flow(ui, &t, |ui| {
                if Btn::new("Back up now").primary().enabled(!places.paths.is_empty()).show(ui, &t).clicked() {
                    self.back_up_now(&ctx, e, places.clone());
                }
                if Btn::new(if places.from == From::You { "Add a folder…" } else { "Choose the folder…" }).tip("The folder this game keeps its saves in").show(ui, &t).clicked() {
                    self.pick_saves(&ctx, e, &places);
                }
                if !e.saves.is_empty() && Btn::new("Find them again").tip("Forgets the folders you picked: Vessel looks for its saves by itself").show(ui, &t).clicked() {
                    self.mark(&e.id, |x| x.saves.clear());
                    p.kept = None;
                }
            });
            if self.s.save_backups {
                let mut on = !e.saves_off;
                if super::super::check(ui, &t, &mut on, "Back them up each time you've played", true).changed() || on == e.saves_off {
                    self.mark(&e.id, move |x| x.saves_off = !on);
                }
            } else {
                muted_wrap(ui, &t, "Backing up by itself is off (Settings → Game pages and saves).");
            }
            if backups.is_empty() {
                return;
            }
            ui.add_space(2.0);
            let many = if p.all_kept { backups.len() } else { 4 };
            for b in backups.iter().take(many) {
                self.backup_row(ui, e, b);
            }
            super::super::flow(ui, &t, |ui| {
                if backups.len() > many && Btn::new(format!("Show all {}", backups.len())).show(ui, &t).clicked() {
                    p.all_kept = true;
                }
                if Btn::new("Open their folder").show(ui, &t).clicked() {
                    runners::open_path(&dirname(&backups[0].dir));
                }
            });
        });
    }

    fn backup_row(&mut self, ui: &mut egui::Ui, e: &Entry, b: &Backup) {
        let t = self.t;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Btn::new("✕").kind(Kind::Tool).tip("Delete this backup").show(ui, &t).clicked() {
                    let (b, s, id) = (b.clone(), self.s.clone(), e.id.clone());
                    self.dialogs.push(Dialog::new("Delete this backup?", format!("The saves of {} from {}.", e.name, exactly(b.at)))
                        .info("The game's own saves stay as they are.")
                        .buttons(&[("Cancel", Kind::Normal), ("Delete", Kind::Stop)], None)
                        .then(move |app: &mut VesselApp, ans| {
                            if ans.button == Some(1) {
                                // (a big one on a slow drive takes its time: not in the window's own)
                                let Some(ctx) = app.wake.lock().unwrap().clone() else { return };
                                app.run_task(&ctx, "Deleting a backup…".into(), move |_| saves::delete(&b, &s).map(|_| String::new()), move |app, r| {
                                    if let Err(x) = r {
                                        app.warn("It wasn't deleted", format!("{}.", util::cap_first(&x)));
                                    }
                                    app.saves_changed(&id);
                                });
                            }
                        }));
                }
                if Btn::new("Put back").tip("Makes the game's saves what they were then").show(ui, &t).clicked() {
                    self.ask_put_back(e, b);
                }
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    elided_label(ui, &exactly(b.at), body(13.0), t.text, w);
                    let how = if b.before { "before one was put back" } else if b.auto { "after playing" } else { "made by you" };
                    elided_label(ui, &format!("{} · {how}", saves::size(b.bytes)), body(12.0), t.muted, w);
                });
            });
        });
    }

    fn saves_changed(&mut self, eid: &str) {
        if let Some(p) = self.page.as_mut().filter(|p| p.eid == eid) {
            if let (Some(ctx), Some(e)) = (self.wake.lock().unwrap().clone(), store::get_entry(eid)) {
                p.again();
                // (what's shown stays until the new list is there)
                let (e2, s) = (e, self.s.clone());
                p.kept_job = Some(Job::start(&ctx, move |_| {
                    let list = if e2.saves.is_empty() { saves::list(false) } else { None };
                    Ok((saves::places(&e2, &s, list.as_deref()), saves::backups(&e2, &s)))
                }));
            }
        }
    }

    /// Settings has another folder for the backups: they go there
    pub(super) fn saves_moved(&mut self, ctx: &egui::Context, before: String) {
        let s = self.s.clone();
        if saves::root(&s) == before || !isdir(&before) {
            return;
        }
        self.run_task(ctx, "Moving your save backups to their new folder…".into(), move |_| {
            saves::move_all(&before, &s).map(|n| n.to_string()).map_err(|x| format!("{}.\n\nWhat isn't moved is still in {before}", x))
        }, |app, r| {
            match r.as_deref() {
                Ok("0") => {}
                Ok(n) => app.say(format!("Your save backups ({n}) are in their new folder."), 10.0),
                Err(x) => app.warn("Not all of your save backups were moved", util::cap_first(x)),
            }
            if let Some(id) = app.page.as_ref().map(|p| p.eid.clone()) {
                app.saves_changed(&id);
            }
        });
    }

    fn back_up_now(&mut self, ctx: &egui::Context, e: &Entry, places: Places) {
        let (e2, s, id, name) = (e.clone(), self.s.clone(), e.id.clone(), e.name.clone());
        self.run_task(ctx, format!("Backing up the saves of {name}…"), move |_| {
            saves::back_up(&e2, &s, &places, false, false, None).map(|m| match m {
                Made::New(b) => format!("The saves of {} are backed up ({}).", e2.name, saves::size(b.bytes)),
                Made::Same => format!("The saves of {} haven't changed since the last backup.", e2.name),
                Made::Nothing => format!("{} has no saves there yet.", e2.name),
            })
        }, move |app, r| {
            match r {
                Ok(text) => app.say(text, 10.0),
                Err(x) => app.warn(format!("The saves of {name} aren't backed up"), format!("{}.", util::cap_first(&x))),
            }
            app.saves_changed(&id);
        });
    }

    fn ask_put_back(&mut self, e: &Entry, b: &Backup) {
        if self.launcher.is_running(&e.id) {
            self.warn(format!("{} is running", e.name), "Close it first: it would write its own saves over what is put back.");
            return;
        }
        let (e, b) = (e.clone(), b.clone());
        self.dialogs.push(Dialog::new("Put these saves back?", format!("The saves of {} become what they were on {}.", e.name, exactly(b.at)))
            .info("What's there now is backed up first, so you can go back to it. If the game also keeps its saves online, it may ask which ones to use.")
            .buttons(&[("Cancel", Kind::Normal), ("Put back", Kind::Primary)], Some(1))
            .then(move |app: &mut VesselApp, ans| {
                if ans.button != Some(1) {
                    return;
                }
                let Some(ctx) = app.wake.lock().unwrap().clone() else { return };
                let (l, s, id, name, when) = (app.launcher.clone(), app.s.clone(), e.id.clone(), e.name.clone(), exactly(b.at));
                app.run_task(&ctx, format!("Putting back the saves of {name}…"), move |_| {
                    if l.is_running(&e.id) {
                        return Err("the game is running".into());
                    }
                    let list = saves::list(false);
                    saves::put_back(&e, &s, &b, &saves::places(&e, &s, list.as_deref())).map(|_| String::new())
                }, move |app, r| {
                    match r {
                        Ok(_) => app.say(format!("The saves of {name} are as they were: {when}."), 10.0),
                        Err(x) => app.warn("They weren't put back", format!("{}.\n\nThe game's saves are as they were before.", util::cap_first(x.trim_end_matches('.')))),
                    }
                    app.saves_changed(&id);
                });
            }));
    }

    fn pick_saves(&mut self, ctx: &egui::Context, e: &Entry, places: &Places) {
        let start = places.paths.first().map(|p| dirname(p)).unwrap_or_else(|| {
            let users = join(&runners::wine_prefix(e, &self.s), "drive_c/users/steamuser");
            if e.runner != "native" && isdir(&users) { users } else { files::game_folder(e) }
        });
        let id = e.id.clone();
        self.pick = Some(Pick::start(PickOpts::folder(&format!("Where {} keeps its saves", e.name), &start), ctx, move |app: &mut VesselApp, dir| app.add_saves(&id, dir)));
    }

    fn add_saves(&mut self, eid: &str, dir: String) {
        let Some(mut e) = self.entry(eid) else { return };
        if !e.saves.contains(&dir) {
            e.saves = vec![dir.clone()];
            if saves::places(&e, &self.s, None).paths.is_empty() {
                self.warn("That folder can't be used", format!("{dir}\n\nIt holds more than this game's saves. Pick the folder inside it that has only them."));
                return;
            }
            self.mark(eid, move |x| x.saves.push(dir));
        }
        self.saves_changed(eid);
    }

    /// what became of the backup that's made after playing
    pub(super) fn saves_copied(&mut self, eid: &str, r: Result<Made, String>) {
        match r {
            Ok(Made::New(b)) => {
                // (after "closed after 2h", which is what it's about)
                let said = std::mem::take(&mut self.status);
                let text = format!("The saves of {} are backed up ({}).", b.name, saves::size(b.bytes));
                self.say(if said.starts_with(&format!("{} closed after", b.name)) { format!("{said} {text}") } else { text }, 8.0);
            }
            Ok(_) => {}
            Err(x) => {
                let name = store::get_entry(eid).map(|e| e.name).unwrap_or_default();
                self.say(format!("The saves of {name} aren't backed up: {}.", x.trim_end_matches('.')), 20.0);
            }
        }
        self.reload();
        self.saves_changed(eid);
    }

    // ---- achievements ------------------------------------------------------------------------------

    fn got_card(&mut self, ui: &mut egui::Ui, p: &mut Page, e: &Entry) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let total = p.about().map_or(0, |a| a.achievements);
        let Some((all, shares)) = p.got.clone() else { return };
        let Some(all) = all else {
            if total > 0 {
                card(ui, &t, "Achievements", |ui| {
                    muted_wrap(ui, &t, &format!("It has {total} on Steam. Which of them you have can be shown only for games your own Steam keeps them for on this PC, and it has none for this one."));
                });
            }
            return;
        };
        card(ui, &t, "Achievements", |ui| {
            let have = all.iter().filter(|a| a.got.is_some()).count();
            muted(ui, &t, &format!("{have} of {}", all.len()));
            progress(ui, &t, Some(have as f32 / all.len().max(1) as f32), ui.available_width());
            let many = if p.all_got { all.len() } else { 6 };
            for a in all.iter().take(many) {
                let secret = a.hidden && a.got.is_none();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                    if !ui.is_rect_visible(rect) {
                        ui.add_space(1.0);
                    }
                    let r = t.corner(7.0, 36.0);
                    ui.painter().rect_filled(rect, r, t.surface2);
                    if ui.is_rect_visible(rect) && !a.icon.is_empty() {
                        if let Some(tex) = p.pics.web(&ctx, &[&achievements::icon_url(&e.steam, &a.icon)], 64, false) {
                            fill(ui, &tex, rect, r);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let w = ui.available_width();
                        elided_label(ui, &a.name, bold(13.0), if a.got.is_some() { t.text } else { t.muted }, w);
                        let mut more = vec![];
                        if let Some(at) = a.got {
                            more.push(if at > 0 { day(at) } else { "Yours".into() });
                        }
                        if let Some(s) = shares.get(&a.key) {
                            more.push(format!("{s:.0} % of players"));
                        }
                        let text = if secret { "Secret until you have it" } else { a.text.as_str() };
                        if !text.is_empty() {
                            elided_label(ui, text, body(12.0), t.muted, w);
                        }
                        if !more.is_empty() {
                            super::super::label(ui, &more.join(" · "), body(11.5), if a.got.is_some() { t.accent } else { t.muted });
                        }
                    });
                });
            }
            if all.len() > many && Btn::new(format!("Show all {}", all.len())).show(ui, &t).clicked() {
                p.all_got = true;
            }
        });
    }
}

/// a path cut short at its start: its end says what it is
fn elided_left(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: Color32, width: f32) -> egui::Response {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), color).size().x <= width;
    let mut shown = text.to_string();
    if !fits(&shown) {
        let parts: Vec<&str> = text.split('/').collect();
        shown = (1..parts.len()).map(|n| format!("…/{}", parts[n..].join("/"))).find(|s| fits(s)).unwrap_or_else(|| format!("…/{}", basename(text)));
    }
    elided_label(ui, &shown, font.clone(), color, width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn window() -> (Harness<'static>, Rc<RefCell<VesselApp>>) {
        let (_tx, rx) = std::sync::mpsc::channel();
        let (launcher, lrx) = Launcher::new();
        let app = Rc::new(RefCell::new(VesselApp::new(launcher, lrx, rx, Default::default())));
        app.borrow_mut().checked_update = true;
        std::mem::forget(_tx);
        let a = app.clone();
        let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(vec2(1100.0, 1500.0)).with_step_dt(0.05).build_ui(move |ui| a.borrow_mut().frame(ui));
        *app.borrow().wake.lock().unwrap() = Some(h.ctx.clone());
        h.step();
        h.step();
        (h, app)
    }

    fn steps(h: &mut Harness, n: usize) {
        (0..n).for_each(|_| h.step());
    }

    fn until(h: &mut Harness, what: &str, mut ok: impl FnMut(&Harness) -> bool) {
        scratch::wait(what, || {
            h.step();
            ok(h)
        });
    }

    fn click(h: &mut Harness, at: egui::Pos2, button: PointerButton) {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() });
            h.step();
        }
    }

    #[test]
    fn a_page_opens_and_closes_and_a_double_click_still_plays() {
        let home = scratch::home();
        let run = scratch::script(&join(&home.dir, "Games/peak/run"), "exec sleep 60");
        store::put_entry(&Entry { id: "p".into(), name: "Hollow Peak".into(), exe: run, ..Entry::new() }).unwrap();
        let (mut h, app) = window();
        for view in ["grid", "list"] {
            app.borrow_mut().set("view", view);
            steps(&mut h, 3);
            let at = app.borrow().hit[0].1.center();
            click(&mut h, at, PointerButton::Primary);
            assert!(app.borrow().page.is_none(), "it could be a double-click yet");
            steps(&mut h, 10);
            assert!(app.borrow().page.is_some(), "{view}");
            h.key_press(Key::Escape);
            steps(&mut h, 2);
            assert!(app.borrow().page.is_none());
            // the menu has it too, and the mouse's Back goes out again
            click(&mut h, at, PointerButton::Secondary);
            steps(&mut h, 3);
            h.get_by_label("Its page").click();
            steps(&mut h, 3);
            assert!(app.borrow().page.is_some());
            click(&mut h, at, PointerButton::Extra1);
            assert!(app.borrow().page.is_none());
            steps(&mut h, 2);
            assert_eq!(app.borrow().hit.len(), 1, "back in the library");
        }
        let at = app.borrow().hit[0].1.center();
        steps(&mut h, 12);
        click(&mut h, at, PointerButton::Primary);
        click(&mut h, at, PointerButton::Primary);
        steps(&mut h, 12);
        assert!(app.borrow().page.is_none() && app.borrow().launcher.is_running("p"));
        app.borrow().launcher.stop("p");
        until(&mut h, "it ends", |_| !app.borrow().launcher.is_running("p"));
    }

    #[test]
    fn a_private_games_page_goes_when_it_is_locked() {
        let _home = scratch::home();
        store::put_entry(&Entry { id: "p".into(), name: "Hollow Peak".into(), nsfw: true, ..Entry::new() }).unwrap();
        let (mut h, app) = window();
        let ctx = h.ctx.clone();
        app.borrow_mut().open_page(&ctx, "p");
        steps(&mut h, 3);
        // (its name isn't sent anywhere unasked)
        assert!(app.borrow().page.as_ref().is_some_and(|p| p.look.is_none() && p.look_job.is_none()));
        h.get_by_label("Look it up on Steam");
        store::save_settings(&[("nsfw_hidden", true.into())]).unwrap();
        app.borrow_mut().reload();
        steps(&mut h, 2);
        assert!(app.borrow().page.is_none());
    }

    #[test]
    fn saves_are_backed_up_and_put_back_from_the_page() {
        let home = scratch::home();
        let sav = scratch::put(&join(&home.dir, "Games/peak/saves/one"), "first");
        let e = Entry { id: "p".into(), name: "Hollow Peak".into(), exe: scratch::script(&join(&home.dir, "Games/peak/run"), "true"), ..Entry::new() };
        store::put_entry(&e).unwrap();
        let (mut h, app) = window();
        let ctx = h.ctx.clone();
        app.borrow_mut().open_page(&ctx, "p");
        let kept = |app: &Rc<RefCell<VesselApp>>, n: usize| app.borrow().page.as_ref().unwrap().kept.as_ref().is_some_and(|k| k.1.len() == n);
        until(&mut h, "it's looked for", |_| kept(&app, 0));
        // a folder that's more than its saves isn't taken
        app.borrow_mut().add_saves("p", join(&home.dir, "Games"));
        assert!(store::get_entry("p").unwrap().saves.is_empty() && app.borrow_mut().dialogs.pop().is_some());
        app.borrow_mut().add_saves("p", dirname(&sav));
        until(&mut h, "it's found", |_| !app.borrow().page.as_ref().unwrap().kept.as_ref().unwrap().0.paths.is_empty());
        steps(&mut h, 2);
        h.get_by_label("Back up now").click();
        until(&mut h, "it's backed up", |_| kept(&app, 1));
        steps(&mut h, 2);
        std::fs::write(&sav, "second").unwrap();
        h.get_by_label("Put back").click();
        steps(&mut h, 3);
        let asked = app.borrow_mut().dialogs.pop().unwrap();
        asked.answer(&mut app.borrow_mut(), 1, false, 0);
        until(&mut h, "it's put back", |_| kept(&app, 2));
        assert_eq!(std::fs::read_to_string(&sav).unwrap(), "first");
        steps(&mut h, 2);
        // not after playing, for this one
        h.get_by_label("Back them up each time you've played").click();
        steps(&mut h, 3);
        assert!(store::get_entry("p").unwrap().saves_off);
        h.get_by_label("Back them up each time you've played").click();
        steps(&mut h, 3);
        assert!(!store::get_entry("p").unwrap().saves_off);
        // and after playing, by itself (this one ends at once)
        std::fs::write(&sav, "third").unwrap();
        app.borrow_mut().play(&ctx, "p");
        until(&mut h, "it's backed up after playing", |_| kept(&app, 3));
        // the saves' folder moved in Settings: the backups go along
        let (old, new) = (saves::root(&app.borrow().s), join(&home.dir, "synced"));
        store::save_settings(&[("saves_dir", new.clone().into())]).unwrap();
        app.borrow_mut().reload();
        app.borrow_mut().saves_moved(&ctx, old);
        until(&mut h, "they've moved", |_| app.borrow().tasks.is_empty());
        until(&mut h, "they're listed", |_| app.borrow().page.as_ref().unwrap().kept.as_ref().is_some_and(|k| k.1.len() == 3 && k.1[0].dir.starts_with(&new)));
    }

    #[test]
    fn how_long_it_takes_is_typed_in() {
        let _home = scratch::home();
        store::put_entry(&Entry { id: "p".into(), name: "Hollow Peak".into(), playtime: 36_000, ..Entry::new() }).unwrap();
        let (mut h, app) = window();
        let ctx = h.ctx.clone();
        app.borrow_mut().open_page(&ctx, "p");
        steps(&mut h, 3);
        for (typed, m) in [("20", 1200), ("nonsense", 1200)] {
            let b = h.get_by_label("How long it takes");
            b.click();
            h.step();
            h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
            h.event(egui::Event::Text(typed.into()));
            steps(&mut h, 2);
            h.key_press(Key::Enter);
            steps(&mut h, 3);
            assert_eq!(store::get_entry("p").unwrap().beat, m);
        }
        h.get_by_label("50 % · 10h 0m to go");
        assert!(app.borrow().status.contains("isn't a time"));
    }

    #[test]
    fn times_are_read_as_they_are_typed() {
        for (s, m) in [("", 0), ("12", 720), ("12.5", 750), ("12,5", 750), ("12h 30m", 750), ("12h30", 750), ("12:30", 750), ("45m", 45), ("45 min", 45), ("2 hours", 120), ("1 hour 5 minutes", 65)] {
            assert_eq!(minutes(s), Some(m), "{s}");
        }
        for s in ["long", "h", "-3", "12 days", "1e9", "nan"] {
            assert_eq!(minutes(s), None, "{s}");
        }
    }
}
