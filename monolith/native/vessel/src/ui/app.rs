//! The main window: the library as a grid of covers or a list, and everything you can do from there.

use super::dialogs::{Dialog, Pick, PickOpts, poll_pick, show_stack};
use super::edit::{EditDialog, KINDS};
use super::pics::{Pictures, Shape};
use super::settings::{SIZES, SettingsDialog, parse_shortcut};
use super::{Btn, Kind, Theme, badge_accent, badge_nsfw, badge_plain, badge_run, bold, body, elided_label, field, h2, menu, muted,
            muted_wrap, panel_frame, progress};
use crate::{files, imaging};
use crate::instance::Install;
use crate::launcher::{self, Launcher};
use crate::net::{self, UpdateInfo};
use crate::runners::{self, is_windows};
use crate::shortcuts;
use crate::store::{self, Entry, LibraryError, Settings, VERSION};
use crate::task::Job;
use crate::util::{self, basename, dirname, isdir, isfile, join};
use egui::{Align, Color32, Id, Key, Layout, Rect, Sense, Stroke, StrokeKind, TextureHandle, UiBuilder, pos2, vec2};
use std::collections::VecDeque;
use std::process::Child;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

#[path = "page.rs"]
pub mod page;

pub const TABS: &[(&str, &str)] = &[("library", "Library"), ("favorites", "Favourites"), ("vr", "VR"), ("nsfw", "NSFW"), ("hidden", "Hidden")];
pub const SORTS: &[(&str, &str)] = &[("name", "Name"), ("recent", "Last played"), ("playtime", "Most played"), ("added", "Recently added")];
const TIP: &str = "Tip: drop a program, folder or archive (.zip/.rar/.7z) on this window to add it · drop files on a game to put them in its folder";

/// what reaches the window from outside: another Vessel start, the tray
pub enum AppEvent {
    Show(Vec<String>),
    /// an installer, as it was set up in the run window
    Install(Install),
    TrayActivate,
    TrayOpen,
    TrayQuit,
}

/// what an edit window was opened for (what happens once it's closed)
enum Purpose {
    Add,
    Edit,
    /// what an installer put in this entry's prefix
    Installer(Box<Entry>),
}

/// what was dropped on the window or opened with Vessel, by what is done with it
#[derive(Debug, Default, PartialEq)]
struct Sorted {
    archives: Vec<String>,
    folders: Vec<String>,
    installers: Vec<String>,
    programs: Vec<String>,
    images: Vec<String>,
    /// nothing Vessel can add
    others: Vec<String>,
}

/// what the automatic check put in, and whether games with nothing picked use it now (`default`: the default
/// Proton in Settings, "" is the newest GE-Proton)
fn installed_text(got: &[String], default: &str) -> String {
    let kind = |begins: &str| got.iter().filter(|n| n.to_lowercase().starts_with(begins)).cloned().collect::<Vec<_>>();
    [(kind("ge-proton"), default.is_empty()), (kind("dwproton"), default == runners::NEWEST_DW)].into_iter().filter_map(|(l, now)| {
        let newest = l.last()?;
        Some(match (l.len(), now) {
            (1, true) => format!("{newest} is installed and is now the default."),
            (1, false) => format!("{newest} is installed."),
            (_, true) => format!("{} are installed; {newest} is now the default.", l.join(", ")),
            (_, false) => format!("{} are installed; {newest} is the newest.", l.join(", ")),
        })
    }).collect::<Vec<_>>().join(" ")
}

fn sort_paths(paths: &[String]) -> Sorted {
    let mut out = Sorted::default();
    for p in paths {
        let to = if isdir(p) {
            &mut out.folders
        } else if !isfile(p) || files::is_later_part(p) {
            continue;
        } else if files::is_archive(p) {
            &mut out.archives
        } else if files::is_image(p) {
            &mut out.images
        } else if is_windows(p) {
            if files::is_installer(p) { &mut out.installers } else { &mut out.programs }
        } else if files::is_native_program(p) || util::is_executable(p) || paths.len() == 1 {
            // (one file on its own is taken for a program whatever it looks like: it was picked for that)
            &mut out.programs
        } else {
            &mut out.others
        };
        to.push(p.clone());
    }
    out
}

/// archives unpacked at the same time (the others wait)
const UNPACK_AT_ONCE: usize = 2;

struct BgTask {
    text: String,
    job: Job<String>,
    then: Option<Box<dyn FnOnce(&mut VesselApp, Result<String, String>)>>,
}

struct Installer {
    /// (None: a Vessel that has quit since started it. It's followed by what runs in its prefix, #974)
    child: Option<Child>,
    e: Entry,
    started: f64,
    /// when its prefix was last looked at
    checked: f64,
}

/// what comes after the folder `from` in a path that's in it (None: it isn't)
fn in_moved(p: &str, from: &str) -> Option<String> {
    let p = util::expanduser(p.trim());
    [from.to_string(), util::resolve(from)].iter().find(|f| p.starts_with('/') && util::within(&p, f)).map(|f| p[f.trim_end_matches('/').len()..].to_string())
}

/// the installers that are running, written down: a Vessel opened later still asks what they installed (#974)
fn installing_file() -> String {
    join(&store::data_dir(), "installing.json")
}

fn note_installers(list: &[Installer], ended: &[(Entry, f64)]) {
    let path = installing_file();
    if list.is_empty() && ended.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let all: Vec<serde_json::Value> = list.iter().map(|i| (&i.e, i.started)).chain(ended.iter().map(|(e, at)| (e, *at)))
        .map(|(e, at)| serde_json::json!({"entry": e.to_json(), "started": at})).collect();
    if let Err(e) = store::write_json(&path, &serde_json::Value::Array(all)) {
        eprintln!("vessel: couldn't write down the installer that runs: {e}");
    }
}

fn noted_installers() -> Vec<(Entry, f64)> {
    let Some(v) = store::read_json(&installing_file()) else { return Vec::new() };
    v.as_array().into_iter().flatten()
        .filter_map(|i| Some((Entry::from_json(i.get("entry")?.as_object()?), i.get("started")?.as_f64()?)))
        .collect()
}

struct PendingDrop {
    paths: Vec<String>,
    at: f64,
    pos: Option<egui::Pos2>,
    /// `pos` is where they were let go, not just where the pointer was seen next
    sure: bool,
}

struct LogView {
    title: String,
    path: String,
    text: String,
    /// said above the text when it isn't the whole log (#956)
    note: String,
    /// it's being read, on a thread of its own (#955)
    job: Option<Job<store::LogText>>,
}

/// how much of a log the window reads and shows
const LOG_SHOWN: u64 = 400_000;

impl LogView {
    /// what was read of it, or why it couldn't be
    fn set(&mut self, read: Result<store::LogText, String>) {
        self.job = None;
        match read {
            Ok(l) if l.left_out == 0 => self.text = l.text,
            Ok(l) => {
                let kb = |n: u64| n.div_ceil(1024);
                self.note = format!("Only the end of this long log is shown: {} KB before it are left out. Open file has all of it.", kb(l.left_out));
                let gap = if l.head.is_empty() { "" } else { "\n" };
                self.text = format!("{}{gap}[… {} KB left out …]\n\n{}", l.head, kb(l.left_out), l.text);
            }
            Err(e) => self.text = format!("The log can't be read: {e}"),
        }
    }
}

pub struct VesselApp {
    pub s: Settings,
    pub t: Theme,
    entries: Vec<Entry>,
    pub launcher: Launcher,
    launcher_rx: Receiver<launcher::Event>,
    pub events: Receiver<AppEvent>,
    /// the window's context, for threads that need to wake it (None while it's closed)
    pub wake: Arc<Mutex<Option<egui::Context>>>,
    search: String,
    focus_search: bool,
    status: String,
    status_until: f64,
    tasks: Vec<BgTask>,
    dialogs: Vec<Dialog<VesselApp>>,
    edit: Option<(EditDialog, Purpose)>,
    edit_queue: Vec<(EditDialog, Purpose)>,
    /// programs to add once the ones before them are (with the picture dropped along for a cover)
    add_queue: VecDeque<(String, Option<String>)>,
    /// archives to unpack, and how many are being unpacked
    archive_queue: VecDeque<String>,
    unpacking: usize,
    /// why the library can't be read (None when it can): nothing is saved then
    library_error: Option<LibraryError>,
    settings: Option<SettingsDialog>,
    log: Option<LogView>,
    pics: Pictures,
    icon_tex: Option<TextureHandle>,
    nsfw_unlocked: bool,
    nsfw_shown: bool,
    unlock_text: String,
    unlock_err: String,
    unlock_focus: bool,
    update_job: Option<Job<UpdateInfo>>,
    update: Option<UpdateInfo>,
    opened_at: f64,
    checked_update: bool,
    installers: Vec<Installer>,
    /// the ones that ended, until what they installed is added or not: still written down, so a Vessel that
    /// quits before that asks again
    installed: Vec<(Entry, f64)>,
    pending_drop: Option<PendingDrop>,
    hit: Vec<(String, Rect)>,
    pick: Option<Pick<VesselApp>>,
    /// a game's page, in place of the library
    page: Option<page::Page>,
    /// a cover was clicked: its page opens then, unless a second click plays it
    opening: Option<(String, f64)>,
    /// the page is being drawn (its own menu doesn't offer it)
    on_page: bool,
    stopping: Option<(Job<String>, Entry)>,
    /// files to take in once the window is up
    pub pending_paths: Vec<String>,
    /// installers to run once the window is up (from the run window)
    pub pending_installers: Vec<Install>,
    /// the window is opening (again): textures, fonts and the theme are new
    pub new_window: bool,
    /// closing the window ends Vessel
    pub quit: bool,
    /// the window closed to the tray
    pub hidden: bool,
    /// Quit was clicked in the tray with a game running: asked about once the window is up
    ask_quit: bool,
    /// "Quit when it's done" was picked while something was unpacked or copied (#973)
    quit_when_done: bool,
    hide_now: bool,
    told_tray: bool,
    pub tray: Option<crate::tray::Handle>,
    /// the theme egui was last given
    applied_theme: Option<Theme>,
    applied_still: bool,
    was_minimized: bool,
    /// what the window is drawn with: Monolith's look where it is followed, else Vessel's theme
    look: super::shell::Look,
    /// the settings the look was made from (it is made again when they change)
    look_from: (String, String, String, bool, f32),
    /// the shell's files, looked at about once a second
    watch: super::shell::Watch,
    /// the window's background in the shell's style (skin)
    skin: crate::skin::Skin,
    /// the font family the window's fonts were set up with
    font: String,
    /// the window itself is see-through (made so when the shell's panels are: main.rs)
    pub clear: bool,
}

impl VesselApp {
    pub fn new(launcher: Launcher, launcher_rx: Receiver<launcher::Event>, events: Receiver<AppEvent>,
               wake: Arc<Mutex<Option<egui::Context>>>) -> Self {
        let s = store::settings();
        let look = super::current_look(&s);
        let mut app = VesselApp {
            t: look.theme,
            font: look.font.clone(),
            look,
            look_from: look_key(&s),
            watch: super::shell::Watch::new(),
            skin: Default::default(),
            clear: false,
            entries: vec![],
            s,
            launcher,
            launcher_rx,
            events,
            wake,
            search: String::new(),
            focus_search: false,
            status: String::new(),
            status_until: 0.0,
            tasks: vec![],
            dialogs: vec![],
            edit: None,
            edit_queue: vec![],
            add_queue: VecDeque::new(),
            archive_queue: VecDeque::new(),
            unpacking: 0,
            library_error: None,
            settings: None,
            log: None,
            pics: Pictures::new(),
            icon_tex: None,
            nsfw_unlocked: false,
            nsfw_shown: false,
            unlock_text: String::new(),
            unlock_err: String::new(),
            unlock_focus: true,
            update_job: None,
            update: None,
            opened_at: util::now(),
            checked_update: false,
            installers: vec![],
            installed: vec![],
            pending_drop: None,
            hit: vec![],
            pick: None,
            page: None,
            opening: None,
            on_page: false,
            stopping: None,
            pending_paths: vec![],
            pending_installers: vec![],
            new_window: true,
            quit: false,
            hidden: false,
            ask_quit: false,
            quit_when_done: false,
            hide_now: false,
            told_tray: false,
            tray: None,
            applied_theme: None,
            applied_still: false,
            was_minimized: false,
        };
        app.reload();
        app.resume_installers();
        app
    }

    // ---- helpers ---------------------------------------------------------------------------------

    pub fn say(&mut self, text: impl Into<String>, secs: f64) {
        self.status = text.into();
        self.status_until = util::now() + secs;
    }

    fn warn(&mut self, title: impl Into<String>, text: impl Into<String>) {
        self.dialogs.push(Dialog::new(title, text));
    }

    fn reload(&mut self) {
        self.s = store::settings();
        match store::read_library() {
            Ok(l) => {
                self.entries = l;
                self.library_error = None;
                // (the pictures of what isn't in it any more are let go, #938)
                self.pics.keep(&self.entries);
            }
            Err(e) => {
                // (what it last had stays on screen; said once, not at every look)
                if self.library_error.as_ref() != Some(&e) {
                    self.library_error = Some(e);
                    self.ask_library();
                }
            }
        }
        if self.s.tab == "nsfw" && !self.nsfw_tab_visible() {
            self.keep("tab", "library");
            // (whether or not that could be saved)
            self.s.tab = "library".into();
        }
    }

    /// the list of games can't be used: says so, and what can be done about it
    fn ask_library(&mut self) {
        let Some(err) = self.library_error.clone() else { return };
        const TITLE: &str = "Vessel can't read your library";
        self.dialogs.retain(|d| d.title != TITLE);
        let d = Dialog::new(TITLE, format!("{}.", util::cap_first(&err.to_string())));
        let keeps = "Your games and their saves are still where they were. Nothing can be added or changed until the list can be read again, so nothing in it gets lost.";
        let file = store::library_file();
        self.dialogs.push(match err {
            LibraryError::Unreadable(_) => d.info(format!("{keeps}\n\n{file}"))
                .buttons(&[("Close", Kind::Normal), ("Open its folder", Kind::Normal), ("Try again", Kind::Primary)], Some(2))
                .then(|app: &mut VesselApp, ans| match ans.button {
                    Some(1) => runners::open_path(&store::conf_dir()),
                    Some(2) => {
                        app.library_error = None;
                        app.reload();
                    }
                    _ => {}
                }),
            LibraryError::Damaged(_) => {
                let copy = store::backup_count();
                let (what, button) = match copy {
                    Some(n) => (format!("Vessel kept a copy of the list from the last time it was saved, with {n} in it."), "Use the copy"),
                    None => ("There is no copy of it. You can repair the file yourself, or start with an empty list.".to_string(), "Start an empty list"),
                };
                d.info(format!("{keeps}\n\n{what} The damaged file is kept beside it.\n\n{file}"))
                    .buttons(&[("Close", Kind::Normal), ("Open its folder", Kind::Normal), (button, if copy.is_some() { Kind::Primary } else { Kind::Stop })],
                             if copy.is_some() { Some(2) } else { Some(0) })
                    .then(move |app: &mut VesselApp, ans| match ans.button {
                        Some(1) => runners::open_path(&store::conf_dir()),
                        Some(2) => {
                            match store::replace_damaged(copy.is_some()) {
                                Ok(aside) => app.say(format!("The damaged list is now {aside}"), 15.0),
                                Err(e) => app.warn("Couldn't put it right", format!("{}.", util::cap_first(&e))),
                            }
                            app.reload();
                        }
                        _ => {}
                    })
            }
        });
    }

    /// an entry as it's stored now; when the library can't be read, that's said instead
    fn entry(&mut self, eid: &str) -> Option<Entry> {
        match store::read_library() {
            Ok(l) => l.into_iter().find(|e| e.id == eid),
            Err(_) => {
                self.library_error = None;
                self.reload();
                None
            }
        }
    }

    /// something wasn't saved: says so
    fn not_saved(&mut self, e: &str) {
        self.warn("Couldn't save that", format!("{}.\n\nNothing was changed.", util::cap_first(e)));
    }

    fn set(&mut self, key: &str, value: &str) {
        self.keep(key, value);
        self.reload();
    }

    /// saves a setting; says so when it can't
    fn keep(&mut self, key: &str, value: &str) {
        if let Err(e) = store::save_settings(&[(key, value.into())]) {
            self.say(format!("Couldn't save that: {e}"), 12.0);
        }
    }

    // ---- NSFW privacy ----------------------------------------------------------------------------

    fn nsfw_tab_visible(&self) -> bool {
        !self.s.nsfw_hidden || self.nsfw_shown
    }

    fn nsfw_locked(&self) -> bool {
        self.s.has_password() && !self.nsfw_unlocked
    }

    /// NSFW entries are kept out of every other tab and count while the tab is hidden or locked
    fn nsfw_private(&self) -> bool {
        !self.nsfw_tab_visible() || self.nsfw_locked()
    }

    fn toggle_nsfw_tab(&mut self) {
        let s = store::settings();
        if s.nsfw_hidden {
            self.nsfw_shown = !self.nsfw_shown;
            if !self.nsfw_shown {
                self.nsfw_unlocked = false;
                if s.tab == "nsfw" {
                    self.keep("tab", "library");
                }
            } else {
                self.keep("tab", "nsfw");
            }
        } else if s.tab == "nsfw" {
            self.nsfw_unlocked = false;
            self.keep("tab", "library");
        } else {
            self.keep("tab", "nsfw");
        }
        self.unlock_focus = true;
        self.reload();
    }

    /// hiding Vessel locks NSFW again and hides a hidden tab
    pub fn lock_nsfw(&mut self) {
        if self.nsfw_unlocked || self.nsfw_shown {
            self.nsfw_unlocked = false;
            self.nsfw_shown = false;
            let s = store::settings();
            if s.tab == "nsfw" && s.nsfw_hidden {
                self.keep("tab", "library");
            }
            self.reload();
        }
    }

    fn in_tab(&self, e: &Entry, tab: &str) -> bool {
        if e.nsfw && tab != "nsfw" && self.nsfw_private() {
            return false;
        }
        if tab == "hidden" {
            return e.hidden;
        }
        if e.hidden {
            return false;
        }
        if tab == "nsfw" {
            return e.nsfw;
        }
        if e.nsfw && !self.s.show_nsfw {
            return false;
        }
        tab == "library" || (tab == "favorites" && e.favorite) || (tab == "vr" && e.vr)
    }

    fn visible_entries(&self) -> Vec<Entry> {
        let q = util::fold(self.search.trim());
        let mut out: Vec<Entry> = self.entries.iter()
            .filter(|e| e.kind == self.s.kind)
            .filter(|e| q.is_empty() || util::fold(&e.name).contains(&q) || util::fold(&e.exe).contains(&q))
            .filter(|e| self.in_tab(e, &self.s.tab))
            .cloned()
            .collect();
        out.sort_by(|a, b| util::natural_cmp(&a.name, &b.name));
        match self.s.sort.as_str() {
            "recent" => out.sort_by_key(|e| -e.last_played),
            "playtime" => out.sort_by_key(|e| -e.playtime),
            "added" => out.sort_by_key(|e| -e.added),
            _ => {}
        }
        out
    }

    fn blur(&self, e: &Entry) -> bool {
        e.nsfw && self.s.blur_nsfw
    }

    // ---- the frame -------------------------------------------------------------------------------

    fn init_window(&mut self, ctx: &egui::Context) {
        self.new_window = false;
        self.font = self.look.font.clone();
        super::install_fonts(ctx, &self.font);
        self.applied_theme = None;
        // (the background's picture belongs to the window that was)
        self.skin = Default::default();
        self.pics.reset(ctx);
        self.icon_tex = Some(super::pics::app_icon_texture(ctx, (42.0 * ctx.pixels_per_point() * 2.0) as u32));
        *self.wake.lock().unwrap() = Some(ctx.clone());
        let c = ctx.clone();
        self.launcher.on_event(move || c.request_repaint());
        self.reload();
        self.hidden = false;
        self.hide_now = false;
        self.unlock_focus = true;
    }

    /// whether the shell's panels are see-through right now (the window is made see-through then)
    pub fn sees_through(&self) -> bool {
        self.look.skin.as_ref().is_some_and(|s| s.fill.a() < 255)
    }

    fn apply_theme_if_changed(&mut self, ctx: &egui::Context) {
        // (the look as Settings has it while it is open, shown at once and kept with Save;
        // Monolith's own files are looked at about once a second)
        let from = match &self.settings {
            Some(d) => d.preview_look(),
            None => look_key(&self.s),
        };
        if self.watch.changed() || from != self.look_from {
            self.look = super::shell::load_with(&from.0, &from.1, &from.2, from.3, from.4);
            self.look_from = from;
        }
        let t = self.look.theme;
        if self.applied_theme != Some(t) || self.applied_still != self.look.still {
            self.applied_theme = Some(t);
            self.applied_still = self.look.still;
            super::apply_theme(ctx, &t);
        }
        if self.look.font != self.font {
            self.font = self.look.font.clone();
            super::install_fonts(ctx, &self.font);
        }
        // (Monolith is here: its colours, style and Roundness are seen changing without a click)
        if self.look.monolith {
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
        self.t = t;
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.new_window {
            self.init_window(&ctx);
        }
        self.apply_theme_if_changed(&ctx);
        self.poll(&ctx);
        self.page_poll(&ctx);
        self.handle_close(&ctx);
        self.shortcuts(&ctx);
        let t = self.t;
        // (in the shell's style: its menus' background, material, effects and all (skin))
        super::paint_background(ui, &t, self.look.skin.as_ref(), &mut self.skin, ctx.content_rect(), self.clear);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 10 }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 12.0);
                if self.page(ui) {
                    return;
                }
                self.header(ui);
                ui.add_space(2.0);
                self.bar(ui);
                self.hit.clear();
                // (the list a little wider than the rest, its own edge as much again inside it: the
                // covers line up with the header and their shadows and lift aren't cut off)
                const AIR: f32 = 10.0;
                let list_h = ui.available_height() - 34.0;
                let at = ui.cursor().min;
                let area = Rect::from_min_size(pos2(at.x - AIR, at.y - 4.0), vec2(ui.available_width() + AIR * 2.0, list_h + 4.0));
                ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h + 4.0).show(ui, |ui| {
                        egui::Frame::new().inner_margin(egui::Margin { left: AIR as i8, right: AIR as i8, top: 8, bottom: 14 }).show(ui, |ui| {
                            ui.set_width(ui.available_width() - 4.0);
                            self.list(ui);
                        });
                    });
                });
                // (back at the header's edge: the list's wider box moved the left edge out)
                let y = ui.cursor().min.y;
                let row = Rect::from_min_max(pos2(at.x, y), pos2(at.x + area.width() - AIR * 2.0, ui.max_rect().bottom()));
                ui.scope_builder(UiBuilder::new().max_rect(row), |ui| self.status_row(ui));
            });
        self.drop_overlay(&ctx);
        self.modals(&ctx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // the window's own: minimised locks NSFW
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimized && !self.was_minimized {
            self.lock_nsfw();
        }
        self.was_minimized = minimized;
        while let Ok(ev) = self.launcher_rx.try_recv() {
            match ev {
                launcher::Event::Started(eid) => {
                    let name = store::get_entry(&eid).map(|e| e.name).unwrap_or_else(|| "It".into());
                    self.say(format!("{name} is up."), 5.0);
                }
                launcher::Event::Finished(eid, code, secs) => self.on_finished(&eid, code, secs),
                launcher::Event::Unsaved(eid, why) => {
                    // (from the list on screen: the library may be what can't be read)
                    let name = self.entry(&eid).map(|e| e.name).unwrap_or_else(|| "A game".into());
                    self.say(format!("{name}'s playtime isn't saved yet ({}). Vessel keeps it and tries again.", why.trim_end_matches('.')), 20.0);
                }
                launcher::Event::Saves(eid, r) => self.saves_copied(&eid, r),
                launcher::Event::Changed => self.reload(),
            }
        }
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                AppEvent::Show(paths) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.pending_paths.extend(paths);
                }
                AppEvent::Install(i) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.pending_installers.push(i);
                }
                AppEvent::TrayActivate => self.hide_to_tray(ctx),
                AppEvent::TrayOpen => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
                AppEvent::TrayQuit => self.quit_vessel(ctx),
            }
        }
        if std::mem::take(&mut self.ask_quit) {
            self.quit_vessel(ctx);
        }
        if !self.pending_paths.is_empty() {
            let paths = std::mem::take(&mut self.pending_paths);
            self.import_paths(ctx, paths);
        }
        for i in std::mem::take(&mut self.pending_installers) {
            self.run_installer(&i);
        }
        self.poll_work(ctx);
        if self.done_to_quit() {
            self.quit_vessel(ctx);
        }
        poll_pick(self, |a| &mut a.pick);
        // asks GitHub once, a few seconds after start
        if !self.checked_update && util::now() - self.opened_at > 3.0 {
            self.checked_update = true;
            self.update_job = Some(Job::start(ctx, |_| net::check_update()));
        }
        if let Some(job) = &mut self.update_job {
            if let Some(r) = job.poll() {
                self.update_job = None;
                if let Ok(info) = r {
                    self.update = Some(info);
                }
            }
        }
        // the automatic GE-Proton and DWProton check (a thread of its own, see net::watch_ge)
        let ge_status = net::GE_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some((text, _)) = ge_status {
            self.say(text, 3.0);
        }
        let got: Vec<String> = std::mem::take(&mut *net::GE_INSTALLED.lock().unwrap_or_else(|e| e.into_inner()));
        if !got.is_empty() {
            self.s = store::settings();
            let text = installed_text(&got, &self.s.proton);
            self.say(text, 12.0);
        }
        self.poll_drop(ctx);
        // timers: the status line, loading rings, the start check, installers
        if self.status_until > 0.0 {
            let left = self.status_until - util::now();
            if left <= 0.0 {
                self.status_until = 0.0;
                self.status.clear();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
        if self.launcher.any_starting() {
            // (its ring turns; with No animations it's only looked whether it's up)
            ctx.request_repaint_after(std::time::Duration::from_millis(if super::still() { 200 } else { 30 }));
        }
        if !self.checked_update || !self.installers.is_empty() || !self.tasks.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// the work that goes on whether the window is there or not: what's done is taken in, the next archive
    /// starts, a game that waited is started, an installer that ended is looked at. (In the tray none of it
    /// was, and a batch stopped after two archives, #975)
    fn poll_work(&mut self, ctx: &egui::Context) {
        let mut i = 0;
        while i < self.tasks.len() {
            if let Some(r) = self.tasks[i].job.poll() {
                let mut task = self.tasks.remove(i);
                if let Some(then) = task.then.take() {
                    then(self, r);
                }
            } else {
                i += 1;
            }
        }
        self.next_archives(ctx);
        self.poll_stopping();
        self.poll_installers();
    }

    /// something is being unpacked, copied, moved or deleted: quitting now would leave half of it (#973)
    fn working(&self) -> bool {
        !self.tasks.is_empty() || !self.archive_queue.is_empty() || !self.launcher.copying().is_empty()
    }

    /// "Quit when it's done" was picked, and it is done: true when Vessel can go now. With something to
    /// ask by then (the game that was copied, to be added) it stays for that instead
    fn done_to_quit(&mut self) -> bool {
        if !self.quit_when_done || self.working() {
            return false;
        }
        self.quit_when_done = false;
        self.edit.is_none() && self.edit_queue.is_empty() && self.add_queue.is_empty() && self.dialogs.is_empty()
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.edit.is_some() || self.settings.is_some() || !self.dialogs.is_empty() || self.log.is_some() {
            return;
        }
        self.page_keys(ctx);
        let ctrl = |k| egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k);
        if let Some(sc) = parse_shortcut(&self.s.nsfw_key).or_else(|| parse_shortcut("Ctrl+Shift+N")) {
            if ctx.input_mut(|i| i.consume_shortcut(&sc)) {
                self.toggle_nsfw_tab();
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&ctrl(Key::F))) {
            self.focus_search = true;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&ctrl(Key::N))) {
            self.add(ctx, "");
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F5)) {
            self.pics.reset(ctx);
            self.library_error = None;
            self.reload();
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if let Some(tex) = &self.icon_tex {
                ui.add(egui::Image::from_texture((tex.id(), vec2(42.0, 42.0))));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                super::label(ui, "Vessel", bold(24.0), t.text);
                let private = self.nsfw_private();
                let counted: Vec<&Entry> = self.entries.iter().filter(|e| !(private && e.nsfw)).collect();
                let games = counted.iter().filter(|e| e.kind == "game").count();
                let apps = counted.len() - games;
                let mut sub = format!("{games} game{} · {apps} app{}", if games != 1 { "s" } else { "" }, if apps != 1 { "s" } else { "" });
                let running = self.launcher.running_ids().len();
                if running > 0 {
                    sub += &format!(" · {running} running");
                }
                muted(ui, &t, &sub);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.look.bare {
                    if Btn::new("✕").kind(Kind::Tool).size(16.0).tip("Close").show(ui, &t).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if Btn::new("−").kind(Kind::Tool).size(16.0).tip("Minimise").show(ui, &t).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                }
                if Btn::new("⚙").kind(Kind::Tool).size(16.0).tip("Settings").show(ui, &t).clicked() {
                    self.open_settings(&ctx, false);
                }
                let upd = match &self.update {
                    Some(i) if i.newer => Btn::new(format!("⬆  Update to {}", i.version)).kind(Kind::Update).size(13.0)
                        .tip(format!("Vessel {} is out (you have {VERSION})", i.version)),
                    _ => Btn::new("⟳").kind(Kind::Tool).size(16.0).tip("Check for updates"),
                };
                if upd.show(ui, &t).clicked() {
                    self.open_settings(&ctx, true);
                }
                let add = if self.s.kind == "game" { "+  Add a game" } else { "+  Add an app" };
                if Btn::new(add).primary().show(ui, &t).clicked() {
                    self.add(&ctx, "");
                }
                ui.add_space(6.0);
                let private = self.nsfw_private();
                let opts: Vec<(&str, String)> = KINDS.iter().rev().map(|(k, label)| {
                    let n = self.entries.iter().filter(|e| !(private && e.nsfw) && e.kind == *k && !e.hidden).count();
                    (*k, if n > 0 { format!("{label}  {n}") } else { label.to_string() })
                }).collect::<Vec<_>>().into_iter().rev().collect();
                let sw = segments_width(ui, &opts);
                ui.allocate_ui_with_layout(vec2(sw, 38.0), Layout::left_to_right(Align::Center), |ui| {
                    if let Some(k) = super::segments(ui, &t, &opts, &self.s.kind) {
                        self.set("kind", &k);
                    }
                });
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        let opts = self.tab_names();
        let tools = segments_width(ui, &view_names()) + 130.0 + 160.0 + 40.0;
        if segments_width(ui, &opts) + tools <= ui.available_width() {
            ui.horizontal(|ui| {
                self.tabs(ui, &opts);
                self.tools(ui);
            });
        } else {
            // (a narrow window: the search, the order and the view on a row of their own. They lay
            // over the tabs)
            ui.horizontal(|ui| self.tabs(ui, &opts));
            ui.horizontal(|ui| self.tools(ui));
        }
    }

    fn tab_names(&self) -> Vec<(&'static str, String)> {
        TABS.iter().filter(|(k, _)| *k != "nsfw" || self.nsfw_tab_visible()).map(|(k, label)| {
            if *k == "nsfw" {
                // never says how many there are
                return (*k, format!("{}{label}", if self.nsfw_locked() { "🔒  " } else { "" }));
            }
            let n = self.entries.iter().filter(|e| e.kind == self.s.kind && self.in_tab(e, k)).count();
            (*k, if n > 0 && *k != "library" { format!("{label}  {n}") } else { label.to_string() })
        }).collect()
    }

    fn tabs(&mut self, ui: &mut egui::Ui, opts: &[(&'static str, String)]) {
        let t = self.t;
        if let Some(k) = super::segments(ui, &t, opts, &self.s.tab) {
            if k != "nsfw" {
                self.nsfw_unlocked = false;
            }
            self.unlock_focus = true;
            self.set("tab", &k);
        }
    }

    /// the search, the order and the view, from the right
    fn tools(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let vopts = view_names();
            let sw = segments_width(ui, &vopts);
            ui.allocate_ui_with_layout(vec2(sw, 38.0), Layout::left_to_right(Align::Center), |ui| {
                if let Some(k) = super::segments(ui, &t, &vopts, &self.s.view) {
                    self.set("view", &k);
                }
            });
            let cur = SORTS.iter().find(|(k, _)| *k == self.s.sort).map(|(_, v)| *v).unwrap_or("Name");
            let mut sort = self.s.sort.clone();
            egui::ComboBox::from_id_salt("sort").selected_text(cur).width(130.0).show_ui(ui, |ui| {
                for (k, v) in SORTS {
                    ui.selectable_value(&mut sort, k.to_string(), *v);
                }
            });
            if sort != self.s.sort {
                self.set("sort", &sort);
            }
            if !self.search.is_empty() && Btn::new("✕").kind(Kind::Tool).size(13.0).tip("Clear the search").show(ui, &t).clicked() {
                self.search.clear();
            }
            // (a glass at its left, lit with the accent while it's typed in)
            let r = ui.add(field(&mut self.search, "Search").margin(egui::Margin { left: 34, right: 10, top: 7, bottom: 7 })
                .desired_width(ui.available_width()));
            let ink = if r.has_focus() { t.accent } else { t.muted };
            super::search_glyph(ui.painter(), pos2(r.rect.left() + 18.0, r.rect.center().y), 15.0, ink);
            if self.focus_search {
                r.request_focus();
                self.focus_search = false;
            }
            if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.search.clear();
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        if self.s.tab == "nsfw" && self.nsfw_locked() {
            self.lock_panel(ui);
            return;
        }
        let shown = self.visible_entries();
        if shown.is_empty() {
            self.empty_state(ui);
            return;
        }
        let clip = ui.clip_rect();
        if self.s.view == "grid" {
            let w = SIZES.iter().find(|(k, _)| *k == self.s.size).map(|(_, w)| *w).unwrap_or(172.0);
            let avail = ui.available_width() - 2.0;
            // (as many columns as fit 18 apart; what is left over spread between them, up to 34
            // apart, so a row reaches across the window instead of leaving a strip at its right.
            // The covers keep their size: their pictures are made for it)
            let gap = 18.0;
            let cols = (((avail + gap) / (w + gap)) as usize).max(1);
            let gap = if cols > 1 && shown.len() >= cols { ((avail - w * cols as f32) / (cols - 1) as f32).clamp(gap, 34.0) } else { gap };
            for row in shown.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for e in row {
                        self.tile(ui, e, w, clip);
                    }
                });
                ui.add_space(10.0);
            }
        } else {
            ui.spacing_mut().item_spacing.y = 10.0;
            for e in &shown {
                self.card(ui, e, clip);
            }
        }
        let _ = t;
    }

    fn running_badge(&self, ui: &mut egui::Ui, e: &Entry) {
        if self.launcher.is_running(&e.id) {
            badge_run(ui, &self.t, if self.launcher.is_starting(&e.id) { "Starting" } else { "Running" });
        }
    }

    fn play_button(&mut self, ui: &mut egui::Ui, e: &Entry, round: bool) {
        let t = self.t;
        let time = ui.input(|i| i.time);
        let running = self.launcher.is_running(&e.id);
        let b = if self.launcher.is_starting(&e.id) {
            // loading: a ring until its window shows (a click still stops it)
            let b = if round { Btn::new("").kind(Kind::Round) } else { Btn::new("Starting").primary().min_width(92.0) };
            b.spin(time).tip("Starting… (click to stop)")
        } else if round {
            if running { Btn::new("■").kind(Kind::RoundStop).size(13.0).tip("Stop") } else { Btn::new("▶").kind(Kind::Round).size(15.0).tip("Play") }
        } else if running {
            Btn::new("■  Stop").kind(Kind::Stop).min_width(92.0)
        } else {
            Btn::new("▶  Play").primary().min_width(92.0)
        };
        if b.show(ui, &t).clicked() {
            self.play(ui.ctx(), &e.id);
        }
    }

    fn more_button(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let t = self.t;
        let r = Btn::new("⋯").kind(Kind::Tool).size(16.0).show(ui, &t);
        menu::under(&r, &t, |ui| self.entry_menu(ui, e));
    }

    fn tile(&mut self, ui: &mut egui::Ui, e: &Entry, w: f32, clip: Rect) {
        let t = self.t;
        let h = (w * 1.5).round();
        ui.allocate_ui_with_layout(vec2(w, h + 50.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 8.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
            let running = self.launcher.is_running(&e.id);
            // (pointed at, the play button over it included: the cover lifts a little, its shadow
            // grows and the play button fades in; a running game keeps its button)
            let pointed = resp.hovered() || ui.rect_contains_pointer(rect.intersect(clip));
            let lift = ui.ctx().animate_bool_with_time(resp.id.with("lift"), pointed, super::takes(0.14));
            let up = vec2(0.0, -3.0 * lift);
            let cover = rect.translate(up);
            if rect.intersects(clip) {
                self.hit.push((e.id.clone(), rect.intersect(clip)));
                let r = t.corner(10.0, h);
                let p = ui.painter();
                t.lift_shadow(p, cover, r, lift);
                // blurred covers show themselves while you point at them
                self.pics.paint(ui, e, cover, Shape::Cover, self.blur(e) && !pointed, r, t.surface2);
                // (its edge: the style's frame, or a faint line that keeps a dark cover off a dark
                // window; pointed at, the accent)
                let edge = t.card_stroke();
                let resting = if t.frame > 0.0 { edge } else { Stroke::new(1.0, super::alpha(Color32::WHITE, if t.light { 0.0 } else { 0.06 })) };
                let ring = if lift > 0.01 { Stroke::new(1.0 + lift, super::alpha(t.accent, if t.frame > 0.0 { 1.0 } else { 0.35 + 0.55 * lift })) } else { resting };
                p.rect_stroke(cover, r, ring, StrokeKind::Inside);
                // (a favourite: a star on a dark plate at its top right)
                if e.favorite {
                    let c = pos2(cover.right() - 18.0, cover.top() + 18.0);
                    p.rect_filled(Rect::from_center_size(c, vec2(24.0, 24.0)), t.small(12.0), Color32::from_black_alpha(150));
                    p.text(c + vec2(0.0, 0.5), egui::Align2::CENTER_CENTER, "★", body(13.0), Color32::from_rgb(0xff, 0xd3, 0x5c));
                }
            }
            let resp = resp.on_hover_text_at_pointer("Click for its page, double-click to play, right-click for more")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            self.open_soon(ui, &resp, &e.id);
            if resp.double_clicked() {
                self.play(ui.ctx(), &e.id);
            }
            menu::on(&resp, &t, |ui| self.entry_menu(ui, e));
            let shown = if running || self.launcher.is_starting(&e.id) { 1.0 } else { lift };
            if shown > 0.01 {
                let pb = Rect::from_min_size(cover.max - vec2(48.0, 48.0), vec2(38.0, 38.0));
                if t.hard_shadow <= 0.0 {
                    ui.painter().add(egui::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha((110.0 * shown) as u8) }
                        .as_shape(pb, egui::CornerRadius::same(t.pill(38.0) as u8)));
                }
                // on top of the cover, without moving what comes after it down
                let mut child = ui.new_child(UiBuilder::new().max_rect(pb));
                child.multiply_opacity(shown);
                self.play_button(&mut child, e, true);
            }
            if running {
                let br = Rect::from_min_size(cover.min + vec2(10.0, 10.0), vec2(w - 20.0, 20.0));
                let mut child = ui.new_child(UiBuilder::new().max_rect(br));
                self.running_badge(&mut child, e);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    let tw = w - 34.0;
                    elided_label(ui, &e.name, bold(14.0), if pointed { t.text } else { super::shell::mix(t.text, t.muted, 0.12) }, tw);
                    let mut sub = format!("{}{}", if e.vr { "VR · " } else { "" }, runners::runner_label_kept(e, &self.s));
                    if e.playtime > 0 {
                        sub += &format!(" · {}", util::human_time(e.playtime));
                    }
                    elided_label(ui, &sub, body(12.0), t.muted, tw);
                });
                self.more_button(ui, e);
            });
        });
    }

    fn card(&mut self, ui: &mut egui::Ui, e: &Entry, clip: Rect) {
        let t = self.t;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 74.0), Sense::click());
        if !rect.intersects(clip) {
            return;
        }
        self.hit.push((e.id.clone(), rect.intersect(clip)));
        let hovered = ui.rect_contains_pointer(rect.intersect(clip));
        let lift = ui.ctx().animate_bool_with_time(resp.id.with("lift"), hovered, super::takes(0.14));
        // (a card: the style's frame line and hard shadow in Monolith's look; pointed at, a
        // little lighter with a shadow under it and the accent round it)
        let edge = t.card_stroke();
        let r = t.card(14.0);
        if t.hard_shadow > 0.0 {
            t.hard_shadow_under(ui.painter(), rect, r);
        } else if lift > 0.01 {
            t.lift_shadow(ui.painter(), rect, r, lift * 0.6);
        }
        let fill = super::shell::mix(t.surface, t.text, 0.035 * lift);
        let ring = if lift > 0.01 { Stroke::new(edge.width, super::alpha(t.accent, if t.frame > 0.0 { 1.0 } else { 0.15 + 0.3 * lift })) } else { edge };
        ui.painter().rect(rect, r, fill, ring, StrokeKind::Inside);
        self.open_soon(ui, &resp, &e.id);
        if resp.double_clicked() {
            self.play(ui.ctx(), &e.id);
        }
        menu::on(&resp, &t, |ui| self.entry_menu(ui, e));
        let inner = Rect::from_min_max(rect.min + vec2(11.0, 11.0), rect.max - vec2(14.0, 11.0));
        // (a child of its own: what is in the card leaves the list's next row where it was)
        let mut inside = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        {
            let ui = &mut inside;
            ui.spacing_mut().item_spacing.x = 14.0;
            let (thumb, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
            self.pics.paint(ui, e, thumb, Shape::Icon, self.blur(e), t.corner(10.0, 52.0), t.surface2);
            let mid_w = ui.available_width() - 92.0 - 36.0 - 28.0;
            ui.allocate_ui_with_layout(vec2(mid_w, 52.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(3.0);
                let name = format!("{}{}", if e.favorite { "★ " } else { "" }, e.name);
                elided_label(ui, &name, bold(14.0), t.text, mid_w);
                ui.horizontal(|ui| {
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
                    let mut played = if e.playtime > 0 {
                        format!("Played {}", util::human_time(e.playtime))
                    } else if e.last_played > 0 {
                        "Played briefly".into()
                    } else {
                        "Not played yet".into()
                    };
                    if e.last_played > 0 {
                        played += &format!(" · last {}", util::human_when(e.last_played));
                    }
                    muted(ui, &t, &played);
                });
            });
            self.play_button(ui, e, false);
            self.more_button(ui, e);
        }
    }

    fn entry_menu(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let ctx = ui.ctx().clone();
        let t = self.t;
        let running = self.launcher.is_running(&e.id);
        let eid = e.id.clone();
        if menu::item(ui, &t, if running { "Stop" } else { "Play" }).clicked() {
            self.play(&ctx, &eid);
        }
        if self.page.is_none() && !self.on_page && menu::item(ui, &t, "Its page").clicked() {
            self.open_page(&ctx, &eid);
        }
        if menu::item(ui, &t, "Edit…").clicked() {
            self.edit(&eid);
        }
        if menu::item(ui, &t, if e.favorite { "Unfavourite" } else { "Favourite" }).clicked() {
            let v = !e.favorite;
            self.mark(&eid, move |x| x.favorite = v);
        }
        menu::sep(ui, &t);
        let target = if util::exists(&e.exe) { e.exe.clone() } else { String::new() };
        if menu::item_if(ui, &t, !target.is_empty(), "Open its folder").clicked() {
            runners::open_path(&if isfile(&target) { dirname(&target) } else { target.clone() });
        }
        if menu::item_if(ui, &t, !files::game_folder(e).is_empty(), "Add files to its folder…").clicked() {
            let opts = PickOpts::file(&format!("Put a file into {}'s folder", e.name), &util::home());
            let id = eid.clone();
            self.pick = Some(Pick::start(opts, &ctx, move |a: &mut VesselApp, p| a.add_to_game_folder(&id, vec![p])));
        }
        if e.runner != "native" {
            menu::sub(ui, &t, "Wine / Proton", |ui| {
                let pfx = runners::prefix_of(e, &self.s);
                if menu::item_if(ui, &t, isdir(&pfx), "Open the prefix folder").clicked() {
                    runners::open_path(&pfx);
                }
                if menu::item(ui, &t, "Open C: drive").clicked() {
                    runners::open_path(&join(&runners::wine_prefix(e, &self.s), "drive_c"));
                }
                menu::sep(ui, &t);
                if menu::item(ui, &t, "Wine settings (winecfg)").clicked() {
                    self.run_tool(e, "winecfg");
                }
                if menu::item(ui, &t, "Run an .exe in this prefix…").clicked() {
                    self.run_in_prefix(&ctx, e);
                }
                let wt = runners::which("winetricks");
                if menu::item_if(ui, &t, wt.is_some(), if wt.is_some() { "Winetricks" } else { "Winetricks (get it in Settings)" }).clicked() {
                    self.winetricks(e);
                }
                if menu::item(ui, &t, "Registry editor").clicked() {
                    self.run_tool(e, "regedit");
                }
                menu::sep(ui, &t);
                if menu::item(ui, &t, "Stop everything in this prefix").clicked() {
                    runners::kill_prefix(e, &self.s);
                    self.say("Stopped the prefix.", 7.0);
                }
            });
        }
        if menu::item(ui, &t, "Show the last log").clicked() {
            self.show_log(e);
        }
        menu::sep(ui, &t);
        if menu::item(ui, &t, if e.nsfw { "Not NSFW" } else { "Mark as NSFW" }).clicked() {
            let v = !e.nsfw;
            self.mark(&eid, move |x| x.nsfw = v);
        }
        if menu::item(ui, &t, if e.hidden { "Unhide" } else { "Hide" }).clicked() {
            let v = !e.hidden;
            self.mark(&eid, move |x| x.hidden = v);
        }
        let other = if e.kind == "game" { "app" } else { "game" };
        if menu::item(ui, &t, &format!("Move to {}", if other == "game" { "Games" } else { "Apps" })).clicked() {
            self.mark(&eid, move |x| x.kind = other.into());
            if let Some(e) = store::get_entry(&eid) {
                let left = shortcuts::refresh_shortcuts(&e);
                if !left.is_empty() {
                    self.warn(format!("{} is saved, but not all of it worked", e.name), left.join("\n"));
                }
            }
        }
        let has = shortcuts::has_shortcut(e, false);
        if menu::item(ui, &t, if has { "Remove from app menu" } else { "Add to app menu" }).clicked() {
            self.toggle_shortcut(&eid, false);
        }
        let has = shortcuts::has_shortcut(e, true);
        if menu::item(ui, &t, if has { "Remove desktop shortcut" } else { "Make a desktop shortcut" }).clicked() {
            self.toggle_shortcut(&eid, true);
        }
        menu::sep(ui, &t);
        if menu::danger(ui, &t, "Remove…").clicked() {
            self.remove(&eid);
        }
    }

    fn lock_panel(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            panel_frame(&t).inner_margin(30).show(ui, |ui| {
                ui.set_width(360.0);
                ui.vertical_centered(|ui| {
                    super::label(ui, "🔒", body(34.0), t.text);
                    h2(ui, &t, "NSFW is locked");
                    let r = ui.add(field(&mut self.unlock_text, "Password").password(true).desired_width(f32::INFINITY));
                    if self.unlock_focus {
                        r.request_focus();
                        self.unlock_focus = false;
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if !self.unlock_err.is_empty() {
                        muted(ui, &t, &self.unlock_err);
                    }
                    if Btn::new("Unlock").primary().min_width(360.0).show(ui, &t).clicked() || enter {
                        if store::password_ok(&self.unlock_text, &self.s.nsfw_pass) {
                            self.nsfw_unlocked = true;
                            self.unlock_err.clear();
                        } else {
                            self.unlock_err = "That's not the password".into();
                            self.unlock_focus = true;
                        }
                        self.unlock_text.clear();
                    }
                });
            });
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let what = if self.s.kind == "game" { "games" } else { "apps" };
        let (title, text) = if let Some(e) = &self.library_error {
            ("Vessel can't read your library".to_string(),
             format!("{}. Your games are still where they were. Press F5 to try again.", util::cap_first(&e.to_string())))
        } else if !self.search.trim().is_empty() {
            ("Nothing matches".to_string(), "Try another search.".to_string())
        } else {
            match self.s.tab.as_str() {
                "library" => {
                    let any = self.entries.iter().any(|e| e.kind == self.s.kind);
                    (if any { format!("All your {what} are hidden or NSFW") } else { format!("No {what} yet") },
                     format!("Add {what} you have outside Steam: Windows .exe files run through Proton or Wine, native \
                              programs and AppImages run as they are. You can also drop files on this window."))
                }
                "vr" => ("No VR games".into(), "Tick “VR game” in a game's settings; games that ship VR libraries get it ticked when you add them.".into()),
                "favorites" => ("No favourites".into(), format!("Mark {what} as favourite from their ⋯ menu.")),
                "nsfw" => ("Nothing marked NSFW".into(), "Mark entries as NSFW from their ⋯ menu; they then only show here.".into()),
                _ => ("Nothing hidden".into(), "Hidden entries only show in this tab.".into()),
            }
        };
        // (in the middle of the window, as the shell's own empty places are: Vessel's picture
        // faded on a round plate, a big title, a few words not wider than a reader's line)
        let top = ((ui.available_height() - 300.0) / 2.0).clamp(24.0, 140.0);
        ui.add_space(top);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let (plate, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
            ui.painter().circle_filled(plate.center(), 48.0, super::shell::mix(t.bg, t.text, if t.light { 0.06 } else { 0.07 }));
            if !self.search.trim().is_empty() {
                super::search_glyph(ui.painter(), plate.center(), 40.0, t.muted);
            } else if let Some(tex) = &self.icon_tex {
                egui::Image::from_texture((tex.id(), vec2(56.0, 56.0))).tint(Color32::from_white_alpha(225))
                    .paint_at(ui, Rect::from_center_size(plate.center(), vec2(56.0, 56.0)));
            }
            ui.add_space(4.0);
            super::label(ui, &title, bold(20.0), t.text);
            let tw = ui.available_width().min(460.0);
            ui.allocate_ui_with_layout(vec2(tw, 0.0), Layout::top_down(Align::Center), |ui| {
                ui.set_width(tw);
                let mut job = egui::text::LayoutJob::simple(text.clone(), body(13.5), t.muted, tw);
                job.halign = Align::Center;
                let g = ui.painter().layout_job(job);
                let (r, _) = ui.allocate_exact_size(vec2(tw, g.size().y), Sense::hover());
                ui.painter().galley(pos2(r.center().x, r.top()), g, t.muted);
            });
            {
                if self.library_error.is_some() {
                    ui.add_space(6.0);
                    if Btn::new("What can I do?").primary().show(ui, &t).clicked() {
                        self.ask_library();
                    }
                } else if self.s.tab == "library" && self.search.trim().is_empty() {
                    ui.add_space(6.0);
                    let add = if self.s.kind == "game" { "+  Add a game" } else { "+  Add an app" };
                    let no_proton = runners::proton_versions().is_empty();
                    let width = 140.0 + if no_proton { 150.0 } else { 0.0 };
                    ui.allocate_ui_with_layout(vec2(width, 34.0), Layout::left_to_right(Align::Center), |ui| {
                        if Btn::new(add).primary().show(ui, &t).clicked() {
                            self.add(&ctx, "");
                        }
                        if no_proton && Btn::new("Get GE-Proton").show(ui, &t).clicked() {
                            self.open_settings(&ctx, false);
                        }
                    });
                }
            }
        });
    }

    fn status_row(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        ui.horizontal(|ui| {
            let text = if let Some(task) = self.tasks.last() {
                if self.quit_when_done { format!("{}  Vessel quits when it's done.", task.text) } else { task.text.clone() }
            } else if self.status.is_empty() {
                if self.on_page { "Tip: Escape goes back to the library · drop files here to put them in its folder, or a picture for its cover".into() } else { TIP.to_string() }
            } else {
                self.status.clone()
            };
            let busy = !self.tasks.is_empty();
            // (a faint line between the list and this row; the tip quieter than news is)
            let line = ui.max_rect();
            ui.painter().hline(line.x_range(), line.top() - 6.0, Stroke::new(1.0, super::alpha(t.border, if t.shell { 0.5 } else { 0.8 })));
            let w = ui.available_width() - if busy { 232.0 } else { 0.0 };
            let quiet = self.tasks.is_empty() && self.status.is_empty();
            elided_label(ui, &text, body(if quiet { 12.5 } else { 13.0 }), if quiet { super::alpha(t.muted, 0.8) } else { t.text }, w);
            if busy {
                let frac = if self.tasks.len() == 1 { self.tasks[0].job.fraction() } else { None };
                progress(ui, &t, frac, 220.0);
            }
        });
    }

    // ---- dropping files ----------------------------------------------------------------------------

    fn poll_drop(&mut self, ctx: &egui::Context) {
        let (dropped, moved, now) = ctx.input(|i| {
            let dropped: Vec<String> = i.raw.dropped_files.iter().map(|f| util::path_str(f.path())).collect();
            let moved = i.events.iter().find_map(|e| match e {
                egui::Event::PointerMoved(p) => Some(*p),
                _ => None,
            });
            (dropped, moved, i.time)
        });
        if !dropped.is_empty() {
            match &mut self.pending_drop {
                Some(p) => p.paths.extend(dropped),
                None => self.pending_drop = Some(PendingDrop { paths: dropped, at: now, pos: moved, sure: moved.is_some() }),
            }
        }
        let Some(p) = &mut self.pending_drop else { return };
        // X11 says where the pointer is only once it moves again after the drop: wait a moment for that. (The
        // first place it's seen at: the nearest to where they were let go, though it may be the next game's)
        if p.pos.is_none() {
            p.pos = moved;
        }
        if p.pos.is_none() && now - p.at < 0.35 {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            return;
        }
        let p = self.pending_drop.take().unwrap();
        let paths: Vec<String> = p.paths.into_iter().filter(|x| util::exists(x) || x.contains('\u{FFFD}')).collect();
        if paths.is_empty() || self.edit.is_some() || self.settings.is_some() {
            return;
        }
        let target = p.pos.and_then(|pos| self.hit.iter().find(|(_, r)| r.contains(pos)).map(|(id, _)| id.clone()));
        match target {
            Some(eid) if paths.len() == 1 && files::is_image(&paths[0]) => {
                if p.sure { self.set_cover_file(&eid, &paths[0]) } else { self.ask_cover(&paths[0], Some(&eid)) }
            }
            // (asks, with the game's name, before anything goes in)
            Some(eid) => self.add_to_game_folder(&eid, paths),
            None => self.import_paths(ctx, paths),
        }
    }

    /// whose cover is this picture? (`guess`: the game it may have been dropped on)
    fn ask_cover(&mut self, path: &str, guess: Option<&str>) {
        let entries = if self.s.tab == "nsfw" && self.nsfw_locked() { vec![] } else { self.visible_entries() };
        let names = tell_apart(&entries);
        let shown: Vec<String> = entries.into_iter().map(|e| e.id).collect();
        if shown.is_empty() {
            self.say("No game is shown here to put that picture on.", 10.0);
            return;
        }
        let picked = guess.and_then(|g| shown.iter().position(|id| id == g)).map(|i| i + 1).unwrap_or(0);
        let mut items = vec!["Pick a game…".to_string()];
        items.extend(names);
        let path = path.to_string();
        self.dialogs.push(Dialog::new("Use it as a cover?", format!("{} becomes the cover of:", basename(&path)))
            .choice(items, picked)
            .buttons(&[("Cancel", Kind::Normal), ("Use as cover", Kind::Primary)], Some(1))
            .then(move |app: &mut VesselApp, ans| {
                if ans.button != Some(1) {
                    return;
                }
                match ans.choice.checked_sub(1).and_then(|i| shown.get(i)) {
                    Some(id) => app.set_cover_file(id, &path),
                    None => app.say("No game was picked, so no cover was changed.", 7.0),
                }
            }));
    }

    fn drop_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| i.raw.hovered_files.clone());
        let Some(first) = hovering.first() else { return };
        if first.path.as_ref().is_some_and(|p| files::is_image(&util::path_str(p))) && hovering.len() == 1 {
            return;
        }
        let t = self.t;
        let rect = ctx.content_rect().shrink(10.0);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
        p.rect(rect, t.panel(18.0), super::alpha(t.accent, 0.10), Stroke::new(2.0, t.accent), StrokeKind::Inside);
        p.rect_filled(rect.shrink(2.0), (t.panel(18.0) - 2.0).max(0.0), super::alpha(t.bg, 0.94));
        // (on as many lines as the window needs: in a narrow one they ran out past its sides)
        let wide = (rect.width() - 32.0).max(80.0);
        let lines = |text: &str, font, color| {
            let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, wide);
            job.halign = egui::Align::Center;
            p.layout_job(job)
        };
        let head = lines("Drop to add it", bold(22.0), t.text);
        let more = lines("or drop files on a game to put them in its folder (an image becomes its cover)", body(13.0), t.muted);
        let top = rect.center().y - (head.size().y + 8.0 + more.size().y) / 2.0;
        let under = top + head.size().y + 8.0;
        p.galley(egui::pos2(rect.center().x, top), head, t.text);
        p.galley(egui::pos2(rect.center().x, under), more, t.muted);
    }

    // ---- modal windows -----------------------------------------------------------------------------

    fn modals(&mut self, ctx: &egui::Context) {
        let t = self.t;
        if self.edit.is_none() {
            self.next_edit();
        }
        let waiting = self.add_queue.len() + self.edit_queue.iter().filter(|(_, p)| matches!(p, Purpose::Add)).count();
        if let Some((d, _)) = &mut self.edit {
            d.waiting = waiting;
            if let Some(saved) = d.show(ctx, &t) {
                let (d, purpose) = self.edit.take().unwrap();
                self.edit_closed(d, purpose, saved);
                if self.edit.is_none() {
                    self.next_edit();
                }
            } else if d.skip_rest {
                d.skip_rest = false;
                self.add_queue.clear();
                self.edit_queue.retain(|(_, p)| !matches!(p, Purpose::Add));
            }
        }
        if let Some(d) = &mut self.settings {
            // (what Settings says about Monolith: whether it is here, its Roundness and style)
            d.monolith = self.look.monolith;
            d.shell_round = self.look.round.clone();
            if let Some(saved) = d.show(ctx, &t) {
                let d = self.settings.take().unwrap();
                if d.restart {
                    self.restart_vessel(ctx);
                }
                let _ = saved;
                let before = crate::saves::root(&self.s);
                self.reload();
                self.saves_moved(ctx, before);
            }
        }
        // (a question waits under an open log: it's about what the log says)
        let reading = self.log.is_some();
        if let Some(log) = &mut self.log {
            if let Some(read) = log.job.as_mut().and_then(|j| j.poll()) {
                log.set(read);
            }
        }
        if let Some(log) = &self.log {
            let mut close = false;
            let size = ctx.content_rect().size();
            egui::Modal::new(Id::unique("log-view")).frame(super::float_frame(&t, ctx, panel_frame(&t).fill(t.bg).inner_margin(16))).show(ctx, |ui| {
                ui.set_width(860f32.min(size.x - 40.0));
                h2(ui, &t, &log.title);
                if !log.note.is_empty() {
                    muted(ui, &t, &log.note);
                }
                egui::ScrollArea::both().max_height(500f32.min(size.y - 140.0)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut log.text.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Btn::new("Close").primary().show(ui, &t).clicked() {
                            close = true;
                        }
                        if Btn::new("Open file").show(ui, &t).clicked() {
                            runners::open_path(&log.path);
                        }
                        muted(ui, &t, &log.path);
                    });
                });
            });
            if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.log = None;
            }
        }
        if !reading {
            show_stack(self, |a| &mut a.dialogs, ctx, &t);
        }
    }

    /// the next of what waits to be added, if anything does
    fn next_edit(&mut self) {
        if !self.edit_queue.is_empty() {
            self.edit = Some(self.edit_queue.remove(0));
        } else if let Some((exe, cover)) = self.add_queue.pop_front() {
            let mut d = EditDialog::new(None, &self.s.kind, &exe, None, "");
            if let Some(data) = cover.and_then(|c| std::fs::read(c).ok()) {
                d.set_cover(data);
            }
            self.edit = Some((d, Purpose::Add));
        }
    }

    fn open_edit(&mut self, d: EditDialog, purpose: Purpose) {
        if self.edit.is_some() {
            self.edit_queue.push((d, purpose));
        } else {
            self.edit = Some((d, purpose));
        }
    }

    fn edit_closed(&mut self, d: EditDialog, purpose: Purpose, saved: bool) {
        if let Purpose::Installer(e) = &purpose {
            self.installer_answered(e);
        }
        if saved {
            if !d.trouble.is_empty() {
                self.warn(format!("{} is saved, but not all of it worked", d.e.name), d.trouble.join("\n"));
            }
            self.pics.forget(&d.e.id);
            match purpose {
                Purpose::Edit => {}
                _ => {
                    if d.e.kind != self.s.kind {
                        self.keep("kind", &d.e.kind);
                    }
                    self.say(format!("Added {}.", d.e.name), 7.0);
                }
            }
            self.reload();
            return;
        }
        if let Purpose::Installer(e) = purpose {
            self.ask_installer_prefix(*e);
        }
    }

    /// nothing of an installer was added: its prefix can go
    fn ask_installer_prefix(&mut self, e: Entry) {
        if isdir(&e.prefix) {
            self.dialogs.push(Dialog::new("Delete the prefix?", format!("Not added. Delete the prefix the installer used, with everything it installed?\n{}", e.prefix))
                .buttons(&[("No", Kind::Primary), ("Yes", Kind::Stop)], Some(0)).then(move |a: &mut VesselApp, ans| {
                    if ans.button == Some(1) {
                        a.delete_prefix(e);
                    }
                }));
        }
    }

    /// deletes the prefix of an entry that isn't in the library (any more), once nothing runs in it
    fn delete_prefix(&mut self, e: Entry) {
        let pfx = runners::prefix_of(&e, &self.s);
        let kept = format!("{}'s prefix wasn't deleted", e.name);
        // (read now: an entry added since may use it. Unreadable, nobody knows)
        let free = store::read_library().map_err(|x| x.to_string()).and_then(|lib| runners::prefix_deletable(&e, &lib, &self.s));
        if let Err(why) = free {
            self.warn(kept, format!("{}.\n\n{pfx}", util::cap_first(&why)));
            return;
        }
        // (in the tray there's no window to wake: the work is done all the same, #975)
        let ctx = self.wake.lock().unwrap().clone().unwrap_or_default();
        let (s, p) = (self.s.clone(), pfx.clone());
        self.run_task(&ctx, format!("Deleting {}'s prefix…", e.name), move |_| {
            if !runners::wait_free(&e, &s, 10.0) {
                return Err("something still runs in it".into());
            }
            std::fs::remove_dir_all(&p).map_err(|x| x.to_string())?;
            Ok(String::new())
        }, move |app, r| {
            if let Err(why) = r {
                app.warn(kept, format!("Not all of it could be deleted: {why}.\n\n{pfx}"));
            }
        });
    }

    fn open_settings(&mut self, ctx: &egui::Context, check_updates: bool) {
        let mut d = SettingsDialog::new();
        if check_updates {
            d.check_updates(ctx);
            d.scroll_to_bottom = true;
        }
        self.settings = Some(d);
    }

    // ---- actions -----------------------------------------------------------------------------------

    fn add(&mut self, _ctx: &egui::Context, exe: &str) {
        let d = EditDialog::new(None, &self.s.kind, exe, None, "");
        self.open_edit(d, Purpose::Add);
    }

    fn edit(&mut self, eid: &str) {
        if let Some(e) = self.entry(eid) {
            self.open_edit(EditDialog::new(Some(e), "", "", None, ""), Purpose::Edit);
        }
    }

    fn run_task(&mut self, ctx: &egui::Context, text: String, f: impl FnOnce(&dyn Fn(files::Progress)) -> Result<String, String> + Send + 'static,
                then: impl FnOnce(&mut VesselApp, Result<String, String>) + 'static) {
        self.tasks.push(BgTask { text, job: Job::start(ctx, f), then: Some(Box::new(then)) });
    }

    /// what dropping on the window (or opening files with Vessel) does
    pub fn import_paths(&mut self, ctx: &egui::Context, mut paths: Vec<String>) {
        // (names out of an old archive, in letters of another time: such a file can't be named to Vessel)
        let odd: Vec<String> = paths.iter().filter(|p| p.contains('\u{FFFD}') && !util::exists(p)).map(|p| basename(p)).collect();
        if !odd.is_empty() {
            paths.retain(|p| !p.contains('\u{FFFD}') || util::exists(p));
            self.dialogs.push(Dialog::new("Can't open it", format!("The name of it, or of a folder it's in, has letters that can't be read:\n{}", odd.join("\n")))
                .info("It probably comes from an old archive. Rename it (and its folders) in your file manager, then try again."));
            if paths.is_empty() {
                return;
            }
        }
        let mut new = sort_paths(&paths);
        // a picture on its own is for a game that's there already; along with one program it's that one's
        let alone = new.archives.is_empty() && new.folders.is_empty() && new.installers.is_empty() && new.programs.is_empty();
        let mut cover = None;
        if new.images.len() == 1 && new.others.is_empty() && alone {
            self.ask_cover(&new.images[0], None);
            return;
        }
        if new.images.len() == 1 && new.programs.len() == 1 && new.archives.is_empty() && new.folders.is_empty() && new.installers.is_empty() {
            cover = new.images.pop();
        }
        let left: Vec<String> = new.images.iter().chain(&new.others).map(|p| basename(p)).collect();
        if !left.is_empty() {
            // (under the questions about the others: the last of them to be asked is on top)
            let more = left.len().saturating_sub(12);
            let names = left[..left.len() - more].join("\n") + &if more > 0 { format!("\nand {more} more") } else { String::new() };
            let mut d = Dialog::new(if alone { "Nothing to add" } else { "Not added" }, names);
            if !new.images.is_empty() {
                d = d.info("To use a picture as a cover, drop it on its own on the game.");
            }
            self.dialogs.push(d);
        }
        self.archive_queue.extend(new.archives);
        self.next_archives(ctx);
        // (the last one pushed is asked about first)
        for f in new.folders.iter().rev() {
            self.import_folder(f);
        }
        for p in new.installers.into_iter().rev() {
            self.dialogs.push(Dialog::new("Run the installer?", format!("{} looks like an installer.", basename(&p)))
                .info("Run it in a new prefix now? When it finishes, Vessel finds the installed game and adds it.\n\nNo adds the file itself as the program.")
                .yes_no().then(move |a: &mut VesselApp, ans| {
                    if ans.button == Some(1) {
                        a.run_installer(&Install::new(&p, &util::guess_name(&p), &a.s));
                    } else if ans.button == Some(0) {
                        a.add_queue.push_back((p, None));
                    }
                }));
        }
        // one window after the other, each made when its turn comes
        self.add_queue.extend(new.programs.into_iter().map(|p| (p, cover.take())));
    }

    /// unpacks the next archives that wait, a few at a time
    fn next_archives(&mut self, ctx: &egui::Context) {
        while self.unpacking < UNPACK_AT_ONCE {
            let Some(a) = self.archive_queue.pop_front() else { return };
            self.import_archive(ctx, &a);
        }
    }

    fn import_archive(&mut self, ctx: &egui::Context, archive: &str) {
        let name = util::archive_name(archive);
        let root = util::expanduser(&self.s.games_root);
        let dest = match files::claim_dir(&root, &name) {
            Ok(d) => d,
            Err(e) => {
                self.warn("Couldn't unpack it", format!("{}:\n\n{e}", basename(archive)));
                return;
            }
        };
        self.unpacking += 1;
        let (a, d) = (archive.to_string(), dest.clone());
        let wait = self.archive_queue.len();
        let text = format!("Unpacking {} into {dest}…{}", basename(archive), if wait > 0 { format!(" ({wait} more after it)") } else { String::new() });
        let a2 = archive.to_string();
        self.run_task(ctx, text, move |report| {
            files::extract(&a, &d, report)?;
            files::flatten(&d).map_err(|e| e.to_string())?;
            Ok(d)
        }, move |app, r| {
            app.unpacking -= 1;
            match r {
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&dest);
                    app.warn("Couldn't unpack it", format!("{}:\n\n{e}", basename(&a2)));
                }
                Ok(folder) => {
                    app.say(format!("Unpacked into {folder}"), 7.0);
                    app.add_from_folder(&folder, &name);
                }
            }
        });
    }

    fn import_folder(&mut self, folder: &str) {
        let root = util::expanduser(&self.s.games_root);
        let f = folder.trim_end_matches('/').to_string();
        if util::within(&util::resolve(&root), &util::resolve(&f)) {
            // (the games folder itself, or one it's in: it can't be put inside itself)
            self.dialogs.push(Dialog::new("Add a folder", format!("Add the game in {}?", basename(&f)))
                .info(format!("Your games folder ({root}) is in it, so it can only be used where it is. For one of the games in there, drop that game's own folder."))
                .buttons(&[("Cancel", Kind::Primary), ("Use where it is", Kind::Normal)], Some(0))
                .then(move |app: &mut VesselApp, ans| {
                    if ans.button == Some(1) {
                        app.add_from_folder(&f, &util::guess_name(&join(&f, "game.exe")));
                    }
                }));
            return;
        }
        // (where it would go, said before anything is done)
        let to = util::unique_dir(&root, &basename(&f));
        let there = [util::resolve(&dirname(&f)), dirname(&util::resolve(&f))].contains(&util::resolve(&root));
        let (info, mut buttons) = if there {
            (format!("It's in your games folder already. Copy makes a second one, {to}, and leaves this one as it is."),
             vec![("Cancel", Kind::Normal), ("Copy", Kind::Normal)])
        } else {
            (format!("Copy or move it into your games folder, to {to}, or use it where it is."),
             vec![("Cancel", Kind::Normal), ("Copy there", Kind::Normal), ("Move there", Kind::Normal)])
        };
        buttons.push(("Use where it is", Kind::Primary));
        let last = buttons.len() - 1;
        self.dialogs.push(Dialog::new("Add a folder", format!("Add the game in {}?", basename(&f)))
            .info(info)
            .buttons(&buttons, Some(last))
            .then(move |app: &mut VesselApp, ans| {
                let name = util::guess_name(&join(&f, "game.exe"));
                let choice = ans.button.unwrap_or(0);
                if choice == last {
                    app.add_from_folder(&f, &name);
                } else if choice > 0 {
                    app.bring_folder(&f, &root, &name, choice == 2);
                }
            }));
    }

    /// copies (or moves) a game's folder into the games folder `root`, and adds it from there
    fn bring_folder(&mut self, f: &str, root: &str, name: &str, mv: bool) {
        let Some(ctx) = self.wake.lock().unwrap().clone() else { return };
        let failed = if mv { "Couldn't move it" } else { "Couldn't copy it" };
        if mv {
            let there = |e: &&Entry| in_moved(&e.exe, f).is_some() || in_moved(&e.prefix, f).is_some();
            if let Some(e) = self.entries.iter().filter(there).find(|e| self.launcher.is_running(&e.id) || !runners::prefix_procs(e, &self.s).is_empty() || runners::native_runs(e)) {
                let name = runners::shown_name(e, &self.s);
                return self.warn(failed, format!("{name} is in that folder, and it's running. Close it first."));
            }
        }
        let dest = match files::claim_dir(root, &basename(f)) {
            Ok(d) => d,
            Err(e) => return self.warn(failed, e),
        };
        let text = format!("{} {} to {dest}…", if mv { "Moving" } else { "Copying" }, basename(f));
        let (src, d, f, name) = (f.to_string(), dest, f.to_string(), name.to_string());
        let stayed: Arc<Mutex<Vec<String>>> = Default::default();
        let s2 = stayed.clone();
        self.run_task(&ctx, text, move |_| {
            let done = if mv { files::move_folder(&src, &d) } else { files::copy_tree(&src, &d).map(|_| vec![]) };
            match done {
                Ok(left) => *s2.lock().unwrap() = left,
                Err(e) => {
                    // (the half that was copied goes; the folder itself is still all there)
                    let _ = std::fs::remove_dir_all(&d);
                    return Err(e.to_string());
                }
            }
            Ok(d)
        }, move |app, r| match r {
            Err(e) => app.warn(failed, e),
            Ok(path) => {
                // (one that's in the library already goes on from its new place)
                let names = if mv { app.follow_move(&f, &path) } else { vec![] };
                if names.is_empty() {
                    app.add_from_folder(&path, &name);
                } else {
                    app.say(format!("Moved to {path}. {} from there now.", if names.len() == 1 { format!("{} starts", names[0]) } else { format!("{} start", names.join(", ")) }), 12.0);
                }
                let left = std::mem::take(&mut *stayed.lock().unwrap());
                if !left.is_empty() {
                    app.dialogs.push(stayed_behind(&f, &path, &left));
                }
            }
        });
    }

    /// the entries with something in a folder that was moved, pointed at where it is now; their names
    fn follow_move(&mut self, from: &str, to: &str) -> Vec<String> {
        let (mut names, all) = (Vec::new(), self.entries.clone());
        for e in all {
            let at = |p: &str| in_moved(p, from).map(|rest| format!("{to}{rest}"));
            if [&e.exe, &e.cwd, &e.prefix].into_iter().chain(&e.saves).chain(&e.saves_seen).all(|p| at(p).is_none()) {
                continue;
            }
            let done = store::update_entry(&e.id, |x| {
                for p in [&mut x.exe, &mut x.cwd, &mut x.prefix].into_iter().chain(&mut x.saves).chain(&mut x.saves_seen) {
                    if let Some(new) = at(p) {
                        *p = new;
                    }
                }
            });
            match done {
                Ok(_) => names.push(runners::shown_name(&e, &self.s)),
                Err(x) => self.not_saved(&x),
            }
        }
        if !names.is_empty() {
            self.reload();
        }
        names
    }

    fn add_from_folder(&mut self, folder: &str, name: &str) {
        let programs = files::find_programs(folder, 0.0, 6);
        let best = programs.first().cloned().unwrap_or_default();
        if !best.is_empty() && files::is_installer(&best) && programs.iter().all(|p| files::is_installer(p)) {
            let (b, n, f) = (best.clone(), name.to_string(), folder.to_string());
            self.dialogs.push(Dialog::new("Run the installer?", format!("{name} comes as an installer ({}).", basename(&best)))
                .info("Run it in a new prefix now? When it finishes, Vessel finds the installed game and adds it.")
                .yes_no().then(move |app: &mut VesselApp, ans| {
                    if ans.button == Some(1) {
                        app.run_installer(&Install::new(&b, &n, &app.s));
                    } else if ans.button == Some(0) {
                        app.edit_from_folder(&f, &n, &b);
                    }
                }));
            return;
        }
        if best.is_empty() {
            self.say(format!("Couldn't find a program in {folder}: pick it with Browse."), 12.0);
        }
        self.edit_from_folder(folder, name, &best);
    }

    fn edit_from_folder(&mut self, folder: &str, name: &str, exe: &str) {
        let (n, x, wr) = (name.to_string(), exe.to_string(), self.s.windows_runner.clone());
        let preset = move |e: &mut Entry| {
            e.name = n.clone();
            if !x.is_empty() {
                e.exe = x.clone();
                e.runner = if is_windows(&x) { wr.clone() } else { "native".into() };
            }
        };
        let d = EditDialog::new(None, &self.s.kind, "", Some(&preset), folder);
        self.open_edit(d, Purpose::Add);
    }

    fn run_installer(&mut self, i: &Install) {
        let name = &i.name;
        let mut e = Entry::new();
        e.id = util::new_id();
        e.name = name.clone();
        e.kind = self.s.kind.clone();
        e.runner = i.runner.clone();
        e.version = i.version.clone();
        e.added = util::now_secs();
        e.prefix = runners::prefix_of(&Entry { id: String::new(), ..e.clone() }, &self.s);
        if util::lexists(&e.prefix) {
            e.prefix = util::unique_dir(&dirname(&e.prefix), &basename(&e.prefix));
        }
        let started = util::now();
        match runners::start_process(&e, &self.s, Some(&i.path), Some(&[]), false, Some(&format!("{}-install", e.id))) {
            Ok(child) => {
                self.say(format!("Installing {name}: finish the installer, then Vessel asks what to add. (A new prefix takes a minute to set up first.)"), 30.0);
                // (these are for the game, not for its installer)
                e.mangohud = i.mangohud;
                e.gamemode = i.gamemode;
                self.installers.push(Installer { child: Some(child), e, started, checked: 0.0 });
                note_installers(&self.installers, &self.installed);
            }
            Err(ex) => self.warn("Can't run the installer", ex.0),
        }
    }

    /// the installers a Vessel that has quit since left running: followed again, and asked about when they
    /// end, or now when they have (#974)
    fn resume_installers(&mut self) {
        for (e, started) in noted_installers() {
            // (its prefix is gone: there's nothing to look for)
            if e.runner != "native" && isdir(&e.prefix) {
                self.installers.push(Installer { child: None, e, started, checked: 0.0 });
            }
        }
        note_installers(&self.installers, &self.installed);
    }

    /// what an installer left was added, or won't be: it isn't asked about again
    fn installer_answered(&mut self, e: &Entry) {
        self.installed.retain(|(x, _)| x.prefix != e.prefix);
        note_installers(&self.installers, &self.installed);
    }

    fn poll_installers(&mut self) {
        let mut i = 0;
        while i < self.installers.len() {
            let inst = &mut self.installers[i];
            // (None: it still runs; else what went wrong with it, if anything did)
            let over = match &mut inst.child {
                Some(child) => match child.try_wait() {
                    Ok(None) => None,
                    ended => Some(installer_failed(&ended)),
                },
                // (not this Vessel's: it's over when nothing runs in its prefix any more, looked at every
                // two seconds. How it ended nobody knows, so the game is looked for)
                None if util::now() - inst.checked < 2.0 => None,
                None => {
                    inst.checked = util::now();
                    runners::prefix_procs(&inst.e, &self.s).is_empty().then_some(None)
                }
            };
            let Some(why) = over else {
                i += 1;
                continue;
            };
            let inst = self.installers.remove(i);
            self.installed.push((inst.e.clone(), inst.started));
            note_installers(&self.installers, &self.installed);
            // (in the tray nobody sees the window that asks)
            if self.hidden {
                let name = runners::shown_name(&inst.e, &self.s);
                match &why {
                    None => runners::notify(&format!("The installer of {name} has finished"), "Open Vessel to add the game."),
                    Some(_) => runners::notify(&format!("{name} wasn't installed"), "Open Vessel to see why."),
                }
            }
            match why {
                None => self.add_installed(inst.e, inst.started),
                Some(why) => self.ask_installer_failed(inst.e, inst.started, why),
            }
        }
    }

    /// looks for what an installer put into its prefix and opens the window to add it
    fn add_installed(&mut self, e: Entry, started: f64) {
        let drive = join(&runners::wine_prefix(&e, &self.s), "drive_c");
        let programs: Vec<String> = files::find_programs(&drive, started - 5.0, 7).into_iter()
            .filter(|x| !files::is_installer(x)).collect();
        if programs.is_empty() {
            self.say("Vessel couldn't tell what the installer installed: pick the program with Browse (it starts in the prefix's C: drive).", 15.0);
        }
        let e2 = e.clone();
        let exe = programs.first().cloned().unwrap_or_default();
        let preset = move |x: &mut Entry| {
            let (id, added) = (x.id.clone(), x.added);
            *x = e2.clone();
            x.id = id;
            x.added = added;
            x.exe = exe.clone();
        };
        let d = EditDialog::new(None, &e.kind, "", Some(&preset), &drive);
        self.open_edit(d, Purpose::Installer(Box::new(e)));
    }

    /// an installer that failed or was cancelled: there may be a part of the game, but nobody should take that
    /// for a finished one
    fn ask_installer_failed(&mut self, e: Entry, started: f64, why: String) {
        self.dialogs.push(Dialog::new(format!("{} wasn't installed", e.name), format!("Its installer {why}."))
            .info("It may have been cancelled, or something went wrong: its log can say what. If it did finish, Vessel can still look for the game. A part of one may not start.")
            .buttons(&[("Close", Kind::Primary), ("Show the log", Kind::Normal), ("Look for the game", Kind::Normal)], Some(0))
            .then(move |app: &mut VesselApp, ans| match ans.button {
                Some(1) => {
                    app.open_log(&e.name, &format!("{}-install", e.id));
                    app.ask_installer_failed(e, started, why);
                }
                Some(2) => app.add_installed(e, started),
                _ => {
                    app.installer_answered(&e);
                    app.ask_installer_prefix(e);
                }
            }));
    }

    pub fn add_to_game_folder(&mut self, eid: &str, paths: Vec<String>) {
        let Some(e) = self.entry(eid) else { return };
        let folder = files::game_folder(&e);
        if folder.is_empty() {
            self.say(format!("{} has no folder to put files in (it runs a command).", e.name), 7.0);
            return;
        }
        let archives = paths.iter().any(|p| isfile(p) && files::is_archive(p));
        let names = paths.iter().take(3).map(|p| basename(p.trim_end_matches('/'))).collect::<Vec<_>>().join(", ")
            + if paths.len() > 3 { " …" } else { "" };
        let buttons: Vec<(&str, Kind)> = if archives {
            vec![("Cancel", Kind::Normal), ("Copy as they are", Kind::Normal), ("Unpack into it", Kind::Primary)]
        } else {
            vec![("Cancel", Kind::Normal), ("Copy", Kind::Primary)]
        };
        let default = buttons.len() - 1;
        let ename = e.name.clone();
        self.dialogs.push(Dialog::new(format!("Add to {}", e.name), format!("Put {names} into {}'s folder?", e.name))
            .info(format!("{folder}\n\nFiles with the same names there are replaced."))
            .buttons(&buttons, Some(default))
            .then(move |app: &mut VesselApp, ans| {
                let Some(b) = ans.button.filter(|b| *b > 0) else { return };
                let unpack = archives && b == 2;
                let (f, p) = (folder.clone(), paths.clone());
                let all = paths.iter().map(|p| basename(p.trim_end_matches('/'))).collect::<Vec<_>>().join(", ");
                let Some(ctx) = app.wake.lock().unwrap().clone() else { return };
                app.run_task(&ctx, format!("Adding files to {ename}…"), move |report| files::copy_into(&p, &f, false, unpack, report).map(|there| there.join(", ")),
                             move |app, r| match r {
                                 Err(e) => app.warn("Couldn't add the files", e),
                                 Ok(there) if there.is_empty() => app.say(format!("Added {names} to {folder}"), 7.0),
                                 Ok(there) if there == all => app.say(format!("{there} is in {folder} already: nothing was copied"), 10.0),
                                 Ok(there) => app.say(format!("Added the files to {folder}. Already there, so left as it was: {there}"), 12.0),
                             });
            }));
    }

    pub fn play(&mut self, _ctx: &egui::Context, eid: &str) {
        let Some(e) = self.entry(eid) else { return };
        if self.launcher.is_running(eid) {
            // (a double click on Play: its second half isn't a Stop)
            if self.launcher.just_started(eid, 1.0) {
                return;
            }
            self.launcher.stop(eid);
            self.say(format!("Stopping {}…", e.name), 7.0);
            return;
        }
        if self.stopping.is_some() {
            return;
        }
        // anything still running in its prefix (it's open already, or its last run crashed or hung) would keep
        // it from starting (Proton waits for it to end): ask to stop that first
        if let Some(u) = runners::prefix_use(&e, &self.s) {
            self.dialogs.push(super::dialogs::in_use(&e, &u, &self.s)
                .then(move |app: &mut VesselApp, ans| {
                    if ans.button != Some(1) {
                        return;
                    }
                    let Some(ctx) = app.wake.lock().unwrap().clone() else { return };
                    let (e2, s) = (e.clone(), app.s.clone());
                    app.say(format!("Stopping what's running in {}'s prefix…", e.name), 7.0);
                    app.stopping = Some((Job::start(&ctx, move |_| {
                        runners::stop_prefix(&e2, &s, 4.0);
                        Ok(String::new())
                    }), e));
                }));
            return;
        }
        self.do_launch(&e);
    }

    /// what kept a game from starting was stopped: starts it, as it's set up now
    fn poll_stopping(&mut self) {
        let Some((job, e)) = &mut self.stopping else { return };
        if job.poll().is_none() {
            return;
        }
        let e = e.clone();
        self.stopping = None;
        match store::read_library() {
            Ok(l) => match l.into_iter().find(|x| x.id == e.id) {
                Some(now) => self.do_launch(&now),
                None => self.say(format!("{} isn't in your library any more, so it wasn't started.", e.name), 12.0),
            },
            Err(ex) => self.cannot_start(&e, &format!("{}.", util::cap_first(&ex.to_string()))),
        }
    }

    /// in the tray: waits until the window is wanted again. (true: Vessel ends instead)
    pub fn wait_in_tray(&mut self) -> bool {
        self.lock_nsfw();
        // (what's started from in here has no window to wake)
        let ctx = egui::Context::default();
        loop {
            // (a game waits for what was in its way: it starts now, not whenever the window is opened again.
            // So does the rest of the work: the next archive is unpacked, an installer that ends is looked
            // at. What they have to ask waits for the window, #975)
            let busy = self.stopping.is_some() || self.working() || !self.installers.is_empty();
            let ev = if busy {
                self.poll_work(&ctx);
                // ("Quit when it's done", and it is)
                if self.done_to_quit() {
                    if !self.asks_to_quit() {
                        return true;
                    }
                    self.ask_quit = true;
                    return false;
                }
                match self.events.recv_timeout(std::time::Duration::from_millis(100)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    ev => ev.ok(),
                }
            } else {
                self.events.recv().ok()
            };
            match ev {
                Some(AppEvent::Show(p)) => self.pending_paths.extend(p),
                Some(AppEvent::Install(i)) => self.pending_installers.push(i),
                Some(AppEvent::TrayActivate | AppEvent::TrayOpen) => {}
                // with games running (or an installer, or something half copied), the window opens to ask
                Some(AppEvent::TrayQuit) => {
                    if !self.asks_to_quit() {
                        return true;
                    }
                    self.ask_quit = true;
                }
                None => return true,
            }
            return false;
        }
    }

    /// quitting now has something to ask about first: a game or an installer still runs, or something is
    /// being unpacked or copied (#973, #974)
    fn asks_to_quit(&self) -> bool {
        // (or time that was played isn't in the library yet: the window says so, #920)
        self.working() || !self.installers.is_empty() || !self.launcher.running_ids().is_empty() || !self.launcher.all_saved()
    }

    fn cannot_start(&mut self, e: &Entry, why: &str) {
        let title = format!("Can't start {}", runners::shown_name(e, &self.s));
        // (nobody sees the window's question while it's in the tray)
        if self.hidden {
            runners::notify(&title, why);
        }
        self.warn(format!("Can't start {}", e.name), why);
    }

    fn do_launch(&mut self, e: &Entry) {
        let started_wivrn = e.vr && self.s.start_wivrn && runners::start_wivrn();
        if let Err(ex) = self.launcher.launch(e) {
            self.cannot_start(e, &ex.0);
            return;
        }
        if started_wivrn {
            self.say(format!("Started the WiVRn server for {}: connect your headset.", e.name), 15.0);
            return;
        }
        let first = e.runner != "native" && !isdir(&join(&runners::wine_prefix(e, &self.s), "drive_c"));
        self.say(format!("Starting {}…{}", e.name, if first { " (the first start sets up its prefix, that takes a minute)" } else { "" }), 12.0);
    }

    fn on_finished(&mut self, eid: &str, code: i32, secs: f64) {
        let Some(e) = store::get_entry(eid) else { return };
        if ![0, -libc::SIGTERM, -libc::SIGKILL].contains(&code) && secs < 8.0 {
            self.say(format!("{} closed right away (exit code {code}). See ⋯ → Show the last log.", e.name), 15.0);
        } else {
            self.say(format!("{} closed after {}.", e.name, util::human_time(secs as i64)), 7.0);
        }
    }

    fn mark(&mut self, eid: &str, change: impl FnOnce(&mut Entry)) {
        if let Err(e) = store::update_entry(eid, change) {
            self.not_saved(&e);
        }
        self.reload();
    }

    fn remove(&mut self, eid: &str) {
        let Some(e) = self.entry(eid) else { return };
        let pfx = runners::prefix_of(&e, &self.s);
        let mut d = Dialog::new("Remove", format!("Remove {} from Vessel?", e.name))
            .buttons(&[("Cancel", Kind::Normal), ("Remove", Kind::Stop)], None);
        let inside = isdir(&pfx) && runners::lives_in_prefix(&e, &self.s);
        let mut info = if inside { "The game itself is in its prefix: it stays there, unless you delete that too." } else { "The program's own files stay where they are." }.to_string();
        if self.launcher.is_running(eid) {
            info = format!("It's running, and is closed first: save in the game before you go on. {info}");
        }
        if !crate::saves::backups(&e, &self.s).is_empty() {
            info += " So do the backups of its saves: add it again, and they're on its page.";
        }
        if e.runner != "native" && isdir(&pfx) {
            match runners::prefix_deletable(&e, &self.entries, &self.s) {
                Ok(()) => d = d.check(format!("Also delete its prefix{} (saves inside it are lost):\n{pfx}", if inside { ", with the game in it" } else { "" })),
                Err(why) => info += &format!(" Its prefix stays too: {why}."),
            }
        }
        d = d.info(info);
        self.dialogs.push(d.then(move |app: &mut VesselApp, ans| {
            if ans.button != Some(1) {
                return;
            }
            if ans.checked {
                app.remove_with_prefix(e);
            } else if app.forget(&e) {
                app.launcher.stop(&e.id);
            }
        }));
    }

    /// removes an entry and its prefix. Nothing goes while a game may still write its saves there: what this
    /// window started is stopped first, and something else in the prefix (a menu shortcut's) leaves it all
    fn remove_with_prefix(&mut self, e: Entry) {
        let Some(ctx) = self.wake.lock().unwrap().clone() else { return };
        let (l, s, e2) = (self.launcher.clone(), self.s.clone(), e.clone());
        let text = if l.is_running(&e.id) { format!("Stopping {} to remove it…", e.name) } else { format!("Removing {}…", e.name) };
        self.run_task(&ctx, text, move |_| {
            if let Some((run, rs)) = l.started(&e2.id) {
                l.stop(&e2.id);
                // (it may have been given another prefix since: it runs in the one it was started in, and what
                // runs in either of them may be somebody else's then. Only its own is ended, which stop did)
                if runners::same_prefix(&run, &rs, &e2, &s) {
                    runners::stop_prefix(&run, &rs, 6.0);
                }
                let t0 = std::time::Instant::now();
                while l.is_running(&e2.id) && t0.elapsed().as_secs() < 8 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            if l.is_running(&e2.id) || !runners::wait_free(&e2, &s, 2.0) {
                return Err(String::new());
            }
            Ok(String::new())
        }, move |app, r| {
            // (or it was started again meanwhile)
            if r.is_err() || app.launcher.is_running(&e.id) {
                app.warn(format!("{} wasn't removed", e.name), "Something still runs in its prefix, so nothing was deleted.");
                if let Some(d) = app.dialogs.last_mut() {
                    d.info = "Close the game (⋯ → Wine / Proton → Stop everything in this prefix ends what hangs), then remove it again.".into();
                }
            } else if app.forget(&e) {
                app.delete_prefix(e);
            }
        });
    }

    /// takes an entry out of the library, then its shortcuts and pictures; false when the library couldn't be
    /// saved: then all of it stays
    fn forget(&mut self, e: &Entry) -> bool {
        if let Err(ex) = store::remove_entry(&e.id) {
            self.warn(format!("{} wasn't removed", e.name), format!("{}.\n\nNothing was deleted.", util::cap_first(&ex)));
            self.reload();
            return false;
        }
        let mut files = vec![shortcuts::shortcut_path(e, false), shortcuts::shortcut_path(e, true)];
        for (folder, name) in [(store::covers_dir(), &e.cover), (store::icons_dir(), &e.icon)] {
            store::remove_file(&folder, name);
            if !name.is_empty() {
                files.push(join(&folder, name));
            }
        }
        // (what's still there after this is named below)
        let _ = shortcuts::remove_shortcut(e, false);
        let _ = shortcuts::remove_shortcut(e, true);
        store::remove_logs(&e.id);
        // (its pictures in memory go with it, #938)
        self.pics.forget(&e.id);
        self.reload();
        let left: Vec<String> = files.into_iter().filter(|f| util::lexists(f)).collect();
        if left.is_empty() {
            self.say(format!("Removed {}.", e.name), 7.0);
        } else {
            self.warn(format!("{} was removed, but not all of its files", e.name), format!("These couldn't be deleted:\n{}", left.join("\n")));
        }
        true
    }

    fn toggle_shortcut(&mut self, eid: &str, desktop: bool) {
        let Some(e) = self.entry(eid) else { return };
        let place = if desktop { "the desktop" } else { "the app menu" };
        if shortcuts::has_shortcut(&e, desktop) {
            match shortcuts::remove_shortcut(&e, desktop) {
                Ok(()) => self.say(format!("Removed {} from {place}.", e.name), 7.0),
                Err(ex) => self.warn(format!("{} is still {}", e.name, if desktop { "on the desktop" } else { "in the app menu" }), format!("The shortcut couldn't be deleted: {ex}.")),
            }
            return;
        }
        match shortcuts::make_shortcut(&e, desktop) {
            Err(ex) => self.say(format!("Couldn't make the shortcut: {ex}"), 7.0),
            Ok(()) => self.say(if desktop { format!("{} is on {place} now.", e.name) } else { format!("{} is in the app menu now.", e.name) }, 7.0),
        }
    }

    fn set_cover_file(&mut self, eid: &str, path: &str) {
        let name = match std::fs::read(path).map_err(|e| e.to_string()).and_then(|d| crate::imaging::save_cover(eid, &d)) {
            Ok(n) => n,
            Err(ex) => {
                self.say(format!("That image can't be used: {ex}"), 7.0);
                return;
            }
        };
        let mut old = None;
        match store::update_entry(eid, |x| {
            old = Some(x.clone());
            x.cover = name.clone();
        }) {
            Ok(new) => {
                let left = old.map(|old| shortcuts::pictures_changed(&old, &new)).unwrap_or_default();
                if !left.is_empty() {
                    self.warn(format!("{} is saved, but not all of it worked", new.name), left.join("\n"));
                }
                self.say(format!("{} is the new cover of {}.", basename(path), new.name), 7.0);
            }
            Err(ex) => {
                store::remove_file(&store::covers_dir(), &name);
                self.not_saved(&ex);
            }
        }
        self.pics.forget(eid);
        self.reload();
    }

    fn run_tool(&mut self, e: &Entry, target: &str) {
        match runners::start_process(e, &self.s, Some(target), Some(&[]), true, Some(&format!("{}-tool", e.id))) {
            Ok(child) => {
                runners::reap(child);
                self.say(format!("Starting {}…", basename(target)), 7.0);
            }
            Err(ex) => self.warn("Can't start it", ex.0),
        }
    }

    fn run_in_prefix(&mut self, ctx: &egui::Context, e: &Entry) {
        let start = if isfile(&e.exe) { dirname(&e.exe) } else { util::home() };
        let opts = PickOpts::file(&format!("Run in {}'s prefix", e.name), &start).filter("Windows programs", &["exe", "msi", "bat", "lnk", "EXE"]);
        let e = e.clone();
        self.pick = Some(Pick::start(opts, ctx, move |app: &mut VesselApp, p| app.run_tool(&e, &p)));
    }

    fn winetricks(&mut self, e: &Entry) {
        let Some(wt) = runners::which("winetricks") else { return };
        let (env, _) = runners::wine_tool_env(e, &self.s);
        if !isdir(&join(&env["WINEPREFIX"], "drive_c")) {
            self.warn("Prefix not set up yet", "Start the game once first (or open Wine settings), so its prefix exists.");
            return;
        }
        match runners::detach(&[wt, "--gui".into()], &env) {
            Ok(c) => {
                runners::reap(c);
                self.say("Starting winetricks…", 7.0);
            }
            Err(ex) => self.warn("Can't start winetricks", ex.to_string()),
        }
    }

    fn show_log(&mut self, e: &Entry) {
        self.open_log(&e.name, &e.id);
    }

    fn open_log(&mut self, name: &str, log: &str) {
        let path = join(&store::logs_dir(), &format!("{log}.log"));
        if !util::exists(&path) {
            self.say("No log yet: it's written when the game starts.", 7.0);
            return;
        }
        // (only its end is read, and not by the window itself: a log can be very long, #955)
        let from = path.clone();
        let read = move || store::read_log(&from, LOG_SHOWN).map_err(|e| e.to_string());
        let mut view = LogView { title: format!("Log: {name}"), path, text: "Reading the log…".into(), note: String::new(), job: None };
        match self.wake.lock().unwrap().clone() {
            Some(ctx) => view.job = Some(Job::start(&ctx, move |_| read())),
            None => view.set(read()),
        }
        self.log = Some(view);
    }

    // ---- closing, the tray -------------------------------------------------------------------------

    fn handle_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.quit {
            return;
        }
        if self.hide_now || store::settings().close_to_tray {
            if self.ensure_tray() {
                self.hide_now = false;
                self.hidden = true;
                *self.wake.lock().unwrap() = None;
                if !self.told_tray {
                    self.told_tray = true;
                    runners::notify("Vessel is still running",
                                    "It's in the tray: click the icon to open it again, or right-click → Quit Vessel. (Settings can turn this off.)");
                }
                return;
            }
        }
        self.hide_now = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.quit_vessel(ctx);
    }

    fn ensure_tray(&mut self) -> bool {
        if self.tray.is_none() {
            self.tray = crate::tray::spawn();
        }
        self.tray.is_some()
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.hide_now = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// quits, asking first when games or installers are still running, and not in the middle of unpacking
    /// or copying
    pub fn quit_vessel(&mut self, ctx: &egui::Context) {
        if self.working() {
            self.ask_quit_working();
            return;
        }
        let running = self.launcher.running_ids();
        if running.is_empty() && self.installers.is_empty() {
            if self.playtime_saved() {
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.dialogs.iter().any(|d| d.title == "Still running") {
            return;
        }
        let mut text = String::new();
        if !running.is_empty() {
            let names: Vec<String> = running.iter().filter_map(|i| store::get_entry(i).map(|e| e.name)).collect();
            let verb = if running.len() == 1 { "is" } else { "are" };
            text = format!("{} {verb} still running. Close Vessel anyway? They keep running; playtime is counted up to now.", names.join(", "));
        }
        // (an installer was never asked about: Vessel quit, and what it installed was never added, #974)
        if !self.installers.is_empty() {
            let names: Vec<String> = self.installers.iter().map(|i| i.e.name.clone()).collect();
            let (of, verb) = if names.len() == 1 { ("The installer of", "is") } else { ("The installers of", "are") };
            let ask = if text.is_empty() { " Close Vessel anyway?" } else { "" };
            let more = format!("{of} {} {verb} still running.{ask} Installing goes on, and Vessel asks what to add when it's opened again.", names.join(", "));
            text = if text.is_empty() { more } else { format!("{text}\n\n{more}") };
        }
        self.dialogs.push(Dialog::new("Still running", text)
            .yes_no().then(|app: &mut VesselApp, ans| {
                if ans.button == Some(1) && app.playtime_saved() {
                    app.close_now();
                }
            }));
    }

    fn close_now(&mut self) {
        self.quit = true;
        if let Some(c) = self.wake.lock().unwrap().clone() {
            c.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// before Vessel closes: what was played goes into the library (waiting for a write that's under way,
    /// #921). When that can't be written it says so and asks; false: not closing for now (#920)
    fn playtime_saved(&mut self) -> bool {
        const TITLE: &str = "Playtime isn't saved";
        let Err(why) = self.launcher.save_running() else { return true };
        if !self.dialogs.iter().any(|d| d.title == TITLE) {
            self.dialogs.push(Dialog::new(TITLE, format!("The time you played can't be written into your library: {}.", why.trim_end_matches('.')))
                .info("Stay, and Vessel tries again every few seconds while it's open. Close it now, and that time isn't counted.")
                .buttons(&[("Close anyway", Kind::Normal), ("Stay", Kind::Primary)], Some(1))
                .then(|app: &mut VesselApp, ans| {
                    if ans.button == Some(0) {
                        app.close_now();
                    }
                }));
        }
        false
    }

    /// Quit in the middle of unpacking, copying, moving or deleting: Vessel stays until that's done, and can
    /// quit by itself then. (It quit at once, and half a game was left under the game's name, #973)
    fn ask_quit_working(&mut self) {
        const TITLE: &str = "Still working";
        if self.dialogs.iter().any(|d| d.title == TITLE) {
            return;
        }
        let mut doing: Vec<String> = self.tasks.iter().map(|t| t.text.clone()).collect();
        doing.extend(self.launcher.copying().iter().map(|n| format!("Backing up the saves of {n}…")));
        match self.archive_queue.len() {
            0 => {}
            1 => doing.push("1 more archive waits to be unpacked.".into()),
            n => doing.push(format!("{n} more archives wait to be unpacked.")),
        }
        self.dialogs.push(Dialog::new(TITLE, doing.join("\n"))
            .info("Quitting now would leave it half done, so Vessel stays open until it's finished. It can quit by itself then.")
            .buttons(&[("Keep it open", Kind::Normal), ("Quit when it's done", Kind::Primary)], Some(1))
            .then(|app: &mut VesselApp, ans| app.quit_when_done = ans.button == Some(1)));
    }

    /// starts a fresh Vessel (the updated AppImage) and quits this one
    fn restart_vessel(&mut self, ctx: &egui::Context) {
        // (not in the middle of unpacking or copying, #973)
        if self.working() {
            self.warn("Not restarted yet", "Vessel is still unpacking, copying or backing up saves. Quit it when that's done and start it again to use the new version.");
            return;
        }
        self.restart_as(ctx, &shortcuts::self_command());
    }

    fn restart_as(&mut self, ctx: &egui::Context, cmd: &[String]) {
        // (the new one would find this one else, and hand over to it)
        let place = crate::instance::step_aside();
        let env: runners::Env = util::env_vars().collect();
        let failed = match runners::detach(cmd, &env) {
            Ok(child) => crate::instance::wait_for_next(child),
            Err(e) => Some(e.to_string()),
        };
        let Some(why) = failed else {
            place.leave();
            // (the new one is up already: this one can't stay to try again, so it's said at least, #920)
            if let Err(e) = self.launcher.save_running() {
                eprintln!("vessel: playtime wasn't saved before restarting: {e}");
                runners::notify("Playtime isn't saved", &format!("The time played up to Vessel's restart couldn't be written into your library: {e}."));
            }
            self.quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        place.back();
        self.dialogs.push(Dialog::new("Vessel couldn't restart", format!("The new one didn't start: {}.", why.trim_end_matches('.')))
            .info("This one goes on as it was, with everything in it. Quit it and start Vessel yourself to use the new one."));
    }
}

/// what went wrong with an installer that ended, in words (None: nothing did)
fn installer_failed(ended: &std::io::Result<Option<std::process::ExitStatus>>) -> Option<String> {
    use std::os::unix::process::ExitStatusExt;
    match ended {
        Ok(Some(st)) if st.success() => None,
        Ok(Some(st)) => Some(match st.code() {
            Some(c) => format!("ended with an error (exit code {c})"),
            None => format!("was stopped (signal {})", st.signal().unwrap_or(0)),
        }),
        Ok(None) => None,
        Err(e) => Some(format!("can't be followed any more ({e})")),
    }
}

/// a moved folder left files where they were (files::move_folder)
fn stayed_behind(from: &str, to: &str, left: &[String]) -> Dialog<VesselApp> {
    let more = left.len().saturating_sub(8);
    let names: Vec<&str> = left.iter().take(8).map(|p| p.strip_prefix(&format!("{from}/")).unwrap_or(p)).collect();
    let list = names.join("\n") + &if more > 0 { format!("\nand {more} more") } else { String::new() };
    Dialog::new("Some files stayed where they were", format!("{} was copied to {to}, but these are still in {from}:\n\n{list}", basename(from)))
        .info("They kept changing while they were being moved, or couldn't be deleted. Where one changed, the one that stayed is the newer: close what writes there, then copy it over if you need it.")
}

/// the entries' names, to pick one of. Two with the same name have what runs them too, and the part of their
/// program's path (or their prefix's) that isn't the same
fn tell_apart(entries: &[Entry]) -> Vec<String> {
    let fold = |e: &Entry| util::fold(e.name.trim());
    let mut seen = std::collections::HashMap::new();
    for e in entries {
        *seen.entry(fold(e)).or_insert(0) += 1;
    }
    let mut out: Vec<String> = entries.iter().map(|e| {
        if seen[&fold(e)] < 2 {
            return e.name.clone();
        }
        let twins: Vec<&Entry> = entries.iter().filter(|x| fold(x) == fold(e)).collect();
        let part = |of: &dyn Fn(&Entry) -> String| {
            let all: Vec<String> = twins.iter().map(|x| of(x)).collect();
            own_part(&of(e), &all)
        };
        let exe = part(&|x| x.exe.clone());
        // (the same program twice: the prefix is what's different)
        let own = if exe.is_empty() { part(&|x| x.prefix.clone()) } else { exe };
        let kind = runners::runner_name(&e.runner);
        if own.is_empty() { format!("{} · {kind}", e.name) } else { format!("{} · {kind} · {}", e.name, short(&own, 48)) }
    }).collect();
    // (the part that differs was in the middle, left out for its length: from there on instead, #1230)
    let alike = |out: &[String], i: usize| (0..out.len()).filter(|k| out[*k] == out[i]).collect::<Vec<_>>();
    for i in 0..out.len() {
        let same = alike(&out, i);
        if same.len() < 2 {
            continue;
        }
        let path = |k: &usize| if same.iter().all(|x| entries[*x].exe == entries[same[0]].exe) { entries[*k].prefix.clone() } else { entries[*k].exe.clone() };
        let all: Vec<Vec<char>> = same.iter().map(|k| path(k).chars().collect()).collect();
        let from = (0..).take_while(|n| all[0].get(*n).is_some() && all.iter().all(|p| p.get(*n) == all[0].get(*n))).count();
        if all.iter().all(|p| p.len() == from) {
            continue;
        }
        for (k, p) in same.iter().zip(&all) {
            let end: String = p[from.saturating_sub(6)..].iter().collect();
            out[*k] = format!("{} · {} · …{}", entries[*k].name, runners::runner_name(&entries[*k].runner), short(&end, 47));
        }
    }
    // (nothing to tell them by: numbered, in the order they're shown, each a number of its own)
    for i in 1..out.len() {
        if out[..i].contains(&out[i]) {
            let n = (2..).find(|n| !out.contains(&format!("{} ({n})", out[i]))).unwrap_or(2);
            out[i] = format!("{} ({n})", out[i]);
        }
    }
    out
}

/// a path without the folders all of these begin with ("" when they're all the same)
fn own_part(path: &str, all: &[String]) -> String {
    if all.iter().all(|p| p == path) {
        return String::new();
    }
    let mut from = 0;
    for (i, _) in path.match_indices('/') {
        if all.iter().any(|p| !p.starts_with(&path[..=i])) {
            break;
        }
        from = i + 1;
    }
    path[from..].to_string()
}

/// a text with its middle left out when it's longer than `n`
fn short(text: &str, n: usize) -> String {
    let c: Vec<char> = text.chars().collect();
    if c.len() <= n {
        return text.to_string();
    }
    let head = n / 2;
    let tail = n - head - 1;
    c[..head].iter().chain(['…'].iter()).chain(&c[c.len() - tail..]).collect()
}

/// the settings the look is made from
fn look_key(s: &Settings) -> (String, String, String, bool, f32) {
    (s.look.clone(), s.theme.clone(), s.accent.clone(), s.round_follow, s.roundness)
}

fn view_names() -> Vec<(&'static str, String)> {
    vec![("list", "☰  List".to_string()), ("grid", "▦  Grid".to_string())]
}

fn segments_width(ui: &egui::Ui, opts: &[(&str, String)]) -> f32 {
    let mut w = 6.0 + 2.0 * (opts.len().saturating_sub(1)) as f32;
    for (_, text) in opts {
        w += ui.painter().layout_no_wrap(text.clone(), body(13.5), Color32::WHITE).size().x + 28.0;
    }
    w + 2.0
}

pub struct Wrapper(pub std::rc::Rc<std::cell::RefCell<VesselApp>>);

impl eframe::App for Wrapper {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.borrow_mut().frame(ui);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        super::wheel_at_once(ctx, raw);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // (panels see-through in the shell (Panel opacity, Liquid glass): the window too)
        let a = self.0.borrow();
        if a.clear && a.sees_through() {
            return [0.0; 4];
        }
        a.t.bg.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn a_path_in_a_folder_that_was_moved() {
        assert_eq!(in_moved("/a/Game/bin/x.exe", "/a/Game").as_deref(), Some("/bin/x.exe"));
        assert_eq!(in_moved("/a/Game", "/a/Game/").as_deref(), Some(""));
        assert_eq!(in_moved("/a/Game 2/x.exe", "/a/Game"), None);
        assert_eq!(in_moved("steam", "/a/Game"), None);
        assert_eq!(in_moved("", "/a/Game"), None);
    }

    #[test]
    fn new_protons_are_named() {
        let l = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(installed_text(&l(&["GE-Proton11-9", "GE-Proton11-10"]), ""), "GE-Proton11-9, GE-Proton11-10 are installed; GE-Proton11-10 is now the default.");
        assert_eq!(installed_text(&l(&["GE-Proton11-10", "dwproton-11.0-20"]), ""), "GE-Proton11-10 is installed and is now the default. dwproton-11.0-20 is installed.");
        assert_eq!(installed_text(&l(&["dwproton-11.0-20"]), runners::NEWEST_DW), "dwproton-11.0-20 is installed and is now the default.");
    }

    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    fn app() -> (VesselApp, egui::Context) {
        let (_tx, rx) = std::sync::mpsc::channel();
        let (launcher, lrx) = Launcher::new();
        let mut a = VesselApp::new(launcher, lrx, rx, Default::default());
        let ctx = egui::Context::default();
        *a.wake.lock().unwrap() = Some(ctx.clone());
        a.checked_update = true;
        (a, ctx)
    }

    fn answer(a: &mut VesselApp, button: usize, checked: bool, choice: usize) {
        a.dialogs.pop().expect("a question").answer(a, button, checked, choice);
    }

    /// the window's background work, until it's done
    fn settle(a: &mut VesselApp, ctx: &egui::Context) {
        scratch::wait("the work ends", || {
            a.poll(ctx);
            a.tasks.is_empty() && a.archive_queue.is_empty()
        });
    }

    /// a frame in which files are let go and the pointer moves
    fn let_go(a: &mut VesselApp, ctx: &egui::Context, time: f64, files: &[&str], at: Option<egui::Pos2>) {
        let mut raw = egui::RawInput { time: Some(time), ..Default::default() };
        raw.dropped_files = files.iter().map(|f| Arc::new(Dropped(f.into())) as _).collect();
        raw.events.extend(at.map(egui::Event::PointerMoved));
        // (no painter takes the frame's textures here: let go of, or a debug build stops at them)
        ctx.run_ui(raw, |_| a.poll_drop(ctx)).textures_delta.clear();
    }

    fn picture(path: &str) -> String {
        std::fs::create_dir_all(dirname(path)).unwrap();
        image::RgbaImage::new(4, 6).save(path).unwrap();
        path.to_string()
    }

    fn game(id: &str, name: &str) -> Entry {
        let e = Entry { id: id.into(), name: name.into(), exe: "sh".into(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        e
    }

    #[test]
    fn a_dropped_picture_asks_unless_it_is_sure() {
        let h = scratch::home();
        let pic = picture(&join(&h.dir, "new.png"));
        game("a", "A");
        game("b", "B");
        let (mut a, ctx) = app();
        a.hit = vec![("a".into(), Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0))), ("b".into(), Rect::from_min_size(pos2(100.0, 0.0), vec2(100.0, 100.0)))];
        let cover = |id: &str| store::get_entry(id).unwrap().cover;
        // the pointer is only seen afterwards, over B: nothing changes before it's asked
        let_go(&mut a, &ctx, 1.0, &[&pic], None);
        assert!(a.dialogs.is_empty());
        let_go(&mut a, &ctx, 1.1, &[], Some(pos2(150.0, 50.0)));
        assert_eq!((cover("a"), cover("b")), (String::new(), String::new()));
        let (items, picked) = a.dialogs[0].choice.clone().unwrap();
        assert_eq!(items[picked], "B");
        // it was A's
        answer(&mut a, 1, false, items.iter().position(|i| i == "A").unwrap());
        assert!(!cover("a").is_empty() && cover("b").is_empty());
        // never seen again: asked too, with none picked
        let_go(&mut a, &ctx, 2.0, &[&pic], None);
        let_go(&mut a, &ctx, 2.5, &[], None);
        assert_eq!(a.dialogs[0].choice.as_ref().unwrap().1, 0);
        answer(&mut a, 1, false, 0);
        assert!(cover("b").is_empty());
        // let go where it's seen: as it always was
        let_go(&mut a, &ctx, 3.0, &[&pic], Some(pos2(150.0, 50.0)));
        assert!(a.dialogs.is_empty() && !cover("b").is_empty());
    }

    #[test]
    fn a_new_cover_reaches_the_shortcuts() {
        let h = scratch::home();
        let e = game("a", "A");
        let (mut a, _ctx) = app();
        a.set_cover_file("a", &picture(&join(&h.dir, "one.png")));
        let old = store::get_entry("a").unwrap();
        shortcuts::make_shortcut(&old, false).unwrap();
        shortcuts::make_shortcut(&old, true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.set_cover_file("a", &picture(&join(&h.dir, "two.png")));
        let new = store::get_entry("a").unwrap().cover;
        assert!(new != old.cover && util::listdir(&store::covers_dir()) == [new.clone()]);
        for desktop in [false, true] {
            let text = std::fs::read_to_string(shortcuts::shortcut_path(&e, desktop)).unwrap();
            assert!(text.contains(&format!("Icon={}\n", join(&store::covers_dir(), &new))), "{text}");
        }
    }

    #[test]
    fn everything_dropped_is_taken_in_or_named() {
        let h = scratch::home();
        let f = |n: &str| scratch::put(&join(&h.dir, n), "x");
        let pic = picture(&join(&h.dir, "cover.png"));
        // the picture first: the program still comes in, with it as its cover
        let (mut a, ctx) = app();
        a.import_paths(&ctx, vec![pic.clone(), f("one.exe")]);
        assert!(a.dialogs.is_empty());
        assert_eq!(a.add_queue, [(join(&h.dir, "one.exe"), Some(pic.clone()))]);
        a.next_edit();
        assert_eq!(a.edit.take().unwrap().0.e.exe, join(&h.dir, "one.exe"));
        // six of each, and what can't be used is named
        let programs: Vec<String> = (0..6).map(|i| f(&format!("p{i}.exe"))).collect();
        let folders: Vec<String> = (0..6).map(|i| dirname(&f(&format!("d{i}/x")))).collect();
        let tar = join(&h.dir, "a0.tar.gz");
        assert!(std::process::Command::new("tar").args(["-czf", &tar, "-C", &h.dir, "d0"]).status().unwrap().success());
        let archives: Vec<String> = (0..6).map(|i| {
            let to = join(&h.dir, &format!("a{i}.tar.gz"));
            if to != tar {
                std::fs::copy(&tar, &to).unwrap();
            }
            to
        }).collect();
        let all: Vec<String> = [&[pic.clone(), f("readme.txt")][..], &programs, &folders, &archives].concat();
        a.import_paths(&ctx, all);
        assert_eq!(a.add_queue.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), programs);
        assert_eq!(a.dialogs.iter().filter(|d| d.title == "Add a folder").count(), 6);
        assert_eq!(a.dialogs[0].text, "cover.png\nreadme.txt");
        assert!(a.tasks.len() <= UNPACK_AT_ONCE && a.archive_queue.len() == 6 - a.tasks.len());
        settle(&mut a, &ctx);
        assert_eq!(util::listdir(&a.s.games_root).len(), 6);
        assert_eq!(a.edit_queue.len() + a.edit.iter().count(), 6);
    }

    #[test]
    fn the_games_folder_is_not_put_into_itself() {
        let h = scratch::home();
        let (mut a, _ctx) = app();
        let games = a.s.games_root.clone();
        scratch::put(&join(&games, "One/one.exe"), "MZ");
        for f in [games.clone(), h.dir.clone()] {
            a.import_folder(&f);
            let d = a.dialogs.pop().unwrap();
            assert_eq!(d.buttons.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["Cancel", "Use where it is"]);
        }
        // a folder from elsewhere is still copied
        let other = dirname(&scratch::put(&join(&h.dir, "Two/two.exe"), "MZ"));
        let ctx = a.wake.lock().unwrap().clone().unwrap();
        a.import_folder(&other);
        answer(&mut a, 1, false, 0);
        settle(&mut a, &ctx);
        assert!(isfile(&join(&games, "Two/two.exe")) && isfile(&join(&other, "two.exe")));
        a.import_folder(&dirname(&scratch::put(&join(&h.dir, "Three/three.exe"), "MZ")));
        answer(&mut a, 2, false, 0);
        settle(&mut a, &ctx);
        assert!(isfile(&join(&games, "Three/three.exe")) && !util::lexists(&join(&h.dir, "Three")));
    }

    #[test]
    fn a_removal_that_cannot_be_saved_deletes_nothing() {
        let h = scratch::home();
        game("a", "A");
        let (mut a, ctx) = app();
        a.set_cover_file("a", &picture(&join(&h.dir, "one.png")));
        let pfx = join(&h.dir, "pfx-a");
        store::update_entry("a", |e| {
            e.runner = "proton".into();
            e.prefix = pfx.clone();
        }).unwrap();
        scratch::put(&join(&pfx, "pfx/save"), "progress");
        a.reload();
        let e = store::get_entry("a").unwrap();
        shortcuts::make_shortcut(&e, false).unwrap();
        // (the folder can't be written in)
        use std::os::unix::fs::PermissionsExt;
        let mode = |m| std::fs::set_permissions(store::conf_dir(), std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o500);
        a.remove("a");
        answer(&mut a, 1, true, 0);
        settle(&mut a, &ctx);
        mode(0o700);
        assert!(a.dialogs.pop().unwrap().title.contains("wasn't removed"));
        assert!(store::get_entry("a").is_some() && shortcuts::has_shortcut(&e, false) && isfile(&join(&store::covers_dir(), &e.cover)) && isfile(&join(&pfx, "pfx/save")));
        // and with a folder that can: all of it goes
        a.remove("a");
        answer(&mut a, 1, true, 0);
        settle(&mut a, &ctx);
        settle(&mut a, &ctx);
        assert!(a.dialogs.is_empty(), "{:?}", a.dialogs.last().map(|d| &d.text));
        assert!(store::get_entry("a").is_none() && !shortcuts::has_shortcut(&e, false) && !util::lexists(&pfx) && util::listdir(&store::covers_dir()).is_empty());
    }

    #[test]
    fn a_prefix_in_use_is_not_deleted() {
        let h = scratch::home();
        let pfx = join(&h.dir, "pfx-a");
        let save = scratch::put(&join(&pfx, "pfx/save"), "progress");
        let exe = scratch::put(&join(&h.dir, "g/g.exe"), "MZ");
        scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        store::put_entry(&Entry { id: "a".into(), name: "A".into(), runner: "proton".into(), exe, prefix: pfx.clone(), ..Entry::new() }).unwrap();
        let (mut a, ctx) = app();
        // a menu shortcut runs it: this window knows nothing of that
        let mut run = std::process::Command::new("sleep").arg("60").env("WINEPREFIX", join(&pfx, "pfx")).spawn().unwrap();
        a.remove("a");
        answer(&mut a, 1, true, 0);
        settle(&mut a, &ctx);
        assert!(a.dialogs.pop().unwrap().title.contains("wasn't removed"));
        assert!(isfile(&save) && store::get_entry("a").is_some());
        run.kill().unwrap();
        run.wait().unwrap();
        // this window runs it: it's stopped, and only then deleted
        a.play(&ctx, "a");
        assert!(a.launcher.is_running("a"));
        a.remove("a");
        answer(&mut a, 1, true, 0);
        assert!(isfile(&save));
        settle(&mut a, &ctx);
        settle(&mut a, &ctx);
        assert!(!a.launcher.is_running("a") && !util::lexists(&pfx) && store::get_entry("a").is_none());
    }

    #[test]
    fn a_game_moved_to_another_prefix_is_removed_without_harm() {
        let h = scratch::home();
        let (was, now) = (join(&h.dir, "pfx-a"), join(&h.dir, "pfx-b"));
        for p in [&was, &now] {
            scratch::put(&join(p, "pfx/save"), "progress");
        }
        let exe = scratch::put(&join(&h.dir, "g/g.exe"), "MZ");
        let proton = scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        let start = |a: &mut VesselApp, ctx: &egui::Context| {
            store::put_entry(&Entry { id: "a".into(), name: "A".into(), runner: "proton".into(), exe: exe.clone(), prefix: was.clone(), ..Entry::new() }).unwrap();
            a.reload();
            a.play(ctx, "a");
            // set to the other prefix while it runs
            store::update_entry("a", |e| e.prefix = now.clone()).unwrap();
            a.reload();
        };
        let (mut a, ctx) = app();
        start(&mut a, &ctx);
        // programs somebody started on their own, one in each prefix
        let alone = |p: &str| std::process::Command::new("sleep").arg("60").env("WINEPREFIX", join(p, "pfx")).spawn().unwrap();
        let (mut in_was, mut in_now) = (alone(&was), alone(&now));
        let asked = || std::fs::read_to_string(join(&proton, "asked")).unwrap_or_default();
        a.remove("a");
        answer(&mut a, 1, true, 0);
        settle(&mut a, &ctx);
        // the game is stopped where it was started; the other prefix is in use, so nothing of it is touched
        assert!(a.dialogs.pop().unwrap().title.contains("wasn't removed") && !a.launcher.is_running("a"));
        assert!(matches!(in_was.try_wait(), Ok(None)) && matches!(in_now.try_wait(), Ok(None)));
        assert!(isfile(&join(&now, "pfx/save")) && store::get_entry("a").is_some());
        scratch::wait("its wineserver is asked", || !asked().is_empty());
        assert!(!asked().contains("pfx-b"), "{}", asked());
        // with that one free it goes, with the prefix it has now: the one before stays
        in_now.kill().unwrap();
        in_now.wait().unwrap();
        a.remove("a");
        answer(&mut a, 1, true, 0);
        settle(&mut a, &ctx);
        settle(&mut a, &ctx);
        assert!(store::get_entry("a").is_none() && !util::lexists(&now) && isfile(&join(&was, "pfx/save")));
        assert!(matches!(in_was.try_wait(), Ok(None)) && !asked().contains("pfx-b"));
        in_was.kill().unwrap();
        in_was.wait().unwrap();
    }

    /// the window with the other end of its events, hidden in the tray
    fn in_tray() -> (VesselApp, egui::Context, std::sync::mpsc::Sender<AppEvent>) {
        let (mut a, ctx) = app();
        let (tx, rx) = std::sync::mpsc::channel();
        a.events = rx;
        a.hidden = true;
        *a.wake.lock().unwrap() = None;
        (a, ctx, tx)
    }

    #[test]
    fn quit_in_the_tray_asks_once() {
        let h = scratch::home();
        let exe = scratch::script(&join(&h.dir, "g.sh"), "exec sleep 60");
        store::put_entry(&Entry { id: "a".into(), name: "A".into(), exe, ..Entry::new() }).unwrap();
        let (mut a, ctx, tx) = in_tray();
        a.do_launch(&store::get_entry("a").unwrap());
        tx.send(AppEvent::TrayQuit).unwrap();
        assert!(!a.wait_in_tray(), "the window opens to ask");
        for _ in 0..3 {
            a.poll(&ctx);
        }
        assert_eq!(a.dialogs.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), ["Still running"]);
        // No: it isn't asked again
        answer(&mut a, 0, false, 0);
        a.poll(&ctx);
        assert!(a.dialogs.is_empty() && !a.quit);
        // the game ended before the window was up: nothing to ask, it quits
        tx.send(AppEvent::TrayQuit).unwrap();
        assert!(!a.wait_in_tray());
        a.launcher.stop("a");
        scratch::wait("it ends", || !a.launcher.is_running("a"));
        a.poll(&ctx);
        assert!(a.quit && a.dialogs.is_empty());
        // and with nothing running it never opens
        tx.send(AppEvent::TrayQuit).unwrap();
        assert!(a.wait_in_tray());
    }

    #[test]
    fn a_game_that_waits_starts_in_the_tray_too() {
        let h = scratch::home();
        let exe = scratch::script(&join(&h.dir, "g.sh"), "exec sleep 60");
        for id in ["a", "b"] {
            store::put_entry(&Entry { id: id.into(), name: id.to_uppercase(), exe: exe.clone(), ..Entry::new() }).unwrap();
        }
        let (mut a, ctx, tx) = in_tray();
        let waits = |a: &mut VesselApp, ctx: &egui::Context, id: &str| {
            a.stopping = Some((Job::start(ctx, |_| {
                std::thread::sleep(std::time::Duration::from_millis(150));
                Ok(String::new())
            }), store::get_entry(id).unwrap()));
        };
        waits(&mut a, &ctx, "a");
        // (the window is opened again much later than the game could start)
        let later = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(900));
            tx.send(AppEvent::TrayOpen).unwrap();
            tx
        });
        assert!(!a.wait_in_tray());
        assert!(a.launcher.is_running("a") && a.stopping.is_none(), "it was started meanwhile");
        let tx = later.join().unwrap();
        a.launcher.stop("a");
        // one that was removed meanwhile isn't started
        waits(&mut a, &ctx, "b");
        store::remove_entry("b").unwrap();
        tx.send(AppEvent::TrayOpen).unwrap();
        assert!(!a.wait_in_tray());
        scratch::wait("the work ends", || {
            a.poll(&ctx);
            a.stopping.is_none()
        });
        assert!(!a.launcher.is_running("b") && a.status.contains("isn't in your library"));
        scratch::wait("A ends", || !a.launcher.is_running("a"));
    }

    #[test]
    fn a_restart_that_fails_goes_on_as_before() {
        use crate::instance::{self, Start};
        let h = scratch::home();
        let Start::First(Some(l)) = instance::start(&[], None) else { panic!("it's the first") };
        let (mut a, ctx, tx) = in_tray();
        instance::listen(l, tx, Default::default());
        let gone = join(&h.dir, "no such Vessel");
        let ends = scratch::script(&join(&h.dir, "broken"), "exit 3");
        for cmd in [gone, ends] {
            a.restart_as(&ctx, &[cmd]);
            assert!(!a.quit && a.dialogs.pop().unwrap().title == "Vessel couldn't restart");
            // another start, and Open with, still find this one
            let file = scratch::put(&join(&h.dir, "x.exe"), "MZ");
            for paths in [vec![], vec![file]] {
                assert!(matches!(instance::start(&paths, None), Start::HandedOver));
                assert!(matches!(a.events.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), AppEvent::Show(p) if p == paths));
            }
        }
        // one that works: this one quits, and leaves the new one's place alone
        let new = scratch::script(&join(&h.dir, "new"), &format!("echo > '{}'; exec sleep 1", instance::socket_path()));
        a.restart_as(&ctx, &[new]);
        instance::close();
        assert!(a.quit && a.dialogs.is_empty() && util::lexists(&instance::socket_path()));
        assert!(!util::listdir(&util::dirname(&instance::socket_path())).iter().any(|f| f.starts_with("vessel.sock.") && !f.ends_with(".lock")));
    }

    #[test]
    fn a_folder_that_is_there_already_can_still_be_copied() {
        let _h = scratch::home();
        let (mut a, ctx) = app();
        let games = a.s.games_root.clone();
        let one = dirname(&scratch::put(&join(&games, "One/one.exe"), "MZ"));
        a.import_folder(&one);
        let d = a.dialogs.last().unwrap();
        assert_eq!(d.buttons.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["Cancel", "Copy", "Use where it is"]);
        assert!(d.info.contains(&join(&games, "One (2)")), "{}", d.info);
        answer(&mut a, 1, false, 0);
        settle(&mut a, &ctx);
        let e = a.edit.take().or_else(|| a.edit_queue.pop()).unwrap().0.e;
        assert_eq!(e.exe, join(&games, "One (2)/one.exe"));
        // a copy of its own: the first one isn't changed with it
        std::fs::write(&e.exe, "changed").unwrap();
        assert_eq!(std::fs::read_to_string(join(&one, "one.exe")).unwrap(), "MZ");
        // deeper in there it can be moved up too, and where to is said
        let deep = dirname(&scratch::put(&join(&games, "More/Two/two.exe"), "MZ"));
        a.import_folder(&deep);
        let d = a.dialogs.last().unwrap();
        assert!(d.buttons.len() == 4 && d.info.contains(&join(&games, "Two")), "{}", d.info);
        answer(&mut a, 2, false, 0);
        settle(&mut a, &ctx);
        assert!(isfile(&join(&games, "Two/two.exe")) && !util::lexists(&deep));
        a.edit = None;
        a.edit_queue.clear();
        a.import_folder(&one);
        answer(&mut a, 2, false, 0);
        assert_eq!(a.edit.take().unwrap().0.e.exe, join(&one, "one.exe"));
    }

    #[test]
    fn two_of_the_same_name_can_be_told_apart() {
        let e = |name: &str, runner: &str, exe: &str, prefix: &str| Entry { name: name.into(), runner: runner.into(), exe: exe.into(), prefix: prefix.into(), ..Entry::new() };
        let names = tell_apart(&[e("Quest", "proton", "/g/Quest GOG/bin/q.exe", ""), e("Other", "native", "/g/o", ""), e("quest ", "wine", "/g/Quest Demo/bin/q.exe", "")]);
        assert_eq!(names, ["Quest · Proton · Quest GOG/bin/q.exe", "Other", "quest  · Wine · Quest Demo/bin/q.exe"]);
        // the same program in two prefixes, and nothing at all that's different
        let twins = [e("Q", "proton", "/g/q.exe", "/p/one"), e("Q", "proton", "/g/q.exe", "/p/two"), e("Q", "proton", "/g/q.exe", "/p/two")];
        assert_eq!(tell_apart(&twins), ["Q · Proton · one", "Q · Proton · two", "Q · Proton · two (2)"]);
        assert_eq!(tell_apart(&twins[1..]), ["Q · Proton", "Q · Proton (2)"]);
        assert_eq!(short("0123456789", 5), "01…89");
        // (long names that differ only in the middle: each says where it differs (#1230))
        let long = |n: &str| Entry { exe: format!("/g/{}{n}{}.exe", "a".repeat(40), "z".repeat(40)), ..twins[0].clone() };
        let three: Vec<Entry> = ["one", "two", "six"].iter().map(|n| long(n)).collect();
        let names = tell_apart(&three);
        for (n, w) in names.iter().zip(["one", "two", "six"]) {
            assert!(n.contains(w) && !n.contains('('), "{n}");
        }
        // (nothing differs at all: a number each)
        let same = vec![long("one"); 3];
        assert_eq!(tell_apart(&same), ["Q · Proton", "Q · Proton (2)", "Q · Proton (3)"]);
    }

    #[test]
    fn the_search_finds_greek_titles() {
        let _h = scratch::home();
        game("a", "ΑΡΧΑΙΟΣ ΔΡΟΜΟΣ");
        game("b", "Hades");
        let (mut a, _ctx) = app();
        a.s.tab = "library".into();
        for (typed, n) in [("δρομοσ", 1), ("αρχαιοσ", 1), ("ΔΡΌ", 0), ("HADES", 1), ("", 2)] {
            a.search = typed.into();
            assert_eq!(a.visible_entries().len(), n, "{typed}");
        }
    }

    #[test]
    fn a_shortcut_that_cannot_go_is_said() {
        let _h = scratch::home();
        let e = game("a", "A");
        let (mut a, _ctx) = app();
        shortcuts::make_shortcut(&e, true).unwrap();
        use std::os::unix::fs::PermissionsExt;
        let mode = |m| std::fs::set_permissions(shortcuts::desktop_dir(), std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o500);
        a.toggle_shortcut("a", true);
        mode(0o700);
        let d = a.dialogs.pop().unwrap();
        assert!(d.title == "A is still on the desktop" && d.text.contains("A.desktop") && shortcuts::has_shortcut(&e, true));
        a.toggle_shortcut("a", true);
        assert!(a.dialogs.is_empty() && a.status.starts_with("Removed A") && !shortcuts::has_shortcut(&e, true));
    }

    #[test]
    fn a_shared_prefix_names_the_game_that_runs() {
        let h = scratch::home();
        let exe = scratch::put(&join(&h.dir, "g/g.exe"), "MZ");
        scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        for id in ["a", "b"] {
            store::put_entry(&Entry { id: id.into(), name: format!("Game {}", id.to_uppercase()), runner: "proton".into(), exe: exe.clone(), prefix: join(&h.dir, "pfx"), ..Entry::new() }).unwrap();
        }
        let (mut a, ctx) = app();
        a.play(&ctx, "a");
        scratch::wait("A runs", || runners::prefix_use(&store::get_entry("b").unwrap(), &a.s).is_some_and(|u| !u.others.is_empty()));
        a.play(&ctx, "b");
        let d = a.dialogs.pop().unwrap();
        assert!(d.text.starts_with("Game A is still running") && d.default == Some(0) && d.buttons[0].0 == "Cancel", "{}", d.text);
        // Enter: nothing happens to A
        d.answer(&mut a, 0, false, 0);
        assert!(a.launcher.is_running("a") && !a.launcher.is_running("b"));
        a.launcher.stop("a");
        scratch::wait("A ends", || !a.launcher.is_running("a"));
    }

    #[test]
    fn an_installer_that_fails_is_not_taken_for_a_game() {
        let h = scratch::home();
        let exe = scratch::put(&join(&h.dir, "g/setup.exe"), "MZ");
        let proton = join(&runners::proton_install_dir(), "GE-Proton11-9");
        let (mut a, ctx) = app();
        for (code, says) in [(3, true), (0, false)] {
            scratch::proton(&proton);
            // (it leaves a program behind either way)
            scratch::script(&join(&proton, "proton"), &format!("d=\"$STEAM_COMPAT_DATA_PATH/pfx/drive_c/Game\"; /bin/mkdir -p \"$d\"; echo > \"$d/game.exe\"; exit {code}"));
            a.run_installer(&Install::new(&exe, "Thing", &a.s));
            scratch::wait("the installer ends", || {
                a.poll_installers();
                a.installers.is_empty()
            });
            assert_eq!((a.dialogs.len() == 1, a.edit.is_none()), (says, says), "exit code {code}");
            if says {
                assert!(a.dialogs[0].text.contains("exit code 3") && a.dialogs[0].title == "Thing wasn't installed");
                // its log, with the question still there after it
                answer(&mut a, 1, false, 0);
                assert!(a.log.take().is_some() && a.dialogs.len() == 1);
                // asked to look all the same
                answer(&mut a, 2, false, 0);
            }
            let e = a.edit.take().unwrap().0.e;
            assert!(e.exe.ends_with("Game/game.exe"), "{e:?}");
        }
        let _ = ctx;
    }

    #[test]
    fn a_damaged_library_says_so_and_comes_back() {
        let _h = scratch::home();
        game("a", "A");
        std::fs::write(store::library_file(), "[{\"id\"").unwrap();
        let (mut a, _ctx) = app();
        assert!(a.entries.is_empty() && a.dialogs.len() == 1 && a.dialogs[0].buttons[2].0 == "Use the copy");
        a.reload();
        assert_eq!(a.dialogs.len(), 1);
        answer(&mut a, 2, false, 0);
        assert!(a.library_error.is_none() && a.entries.len() == 1);
    }

    /// something being copied, until it's told to end
    fn copying(a: &mut VesselApp, ctx: &egui::Context) -> std::sync::mpsc::Sender<()> {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        a.run_task(ctx, "Copying One to its place…".into(), move |_| {
            let _ = wait.recv();
            Ok(String::new())
        }, |_, _| {});
        done
    }

    #[test]
    fn quitting_waits_for_what_is_being_copied() {
        let h = scratch::home();
        let (mut a, ctx) = app();
        let done = copying(&mut a, &ctx);
        a.quit_vessel(&ctx);
        a.quit_vessel(&ctx);
        assert!(!a.quit && a.dialogs.len() == 1 && a.dialogs[0].title == "Still working" && a.dialogs[0].text.contains("Copying One"));
        // "Keep it open": it stays
        answer(&mut a, 0, false, 0);
        a.poll(&ctx);
        assert!(!a.quit && !a.quit_when_done);
        // "Quit when it's done": not before that, and then by itself
        a.quit_vessel(&ctx);
        answer(&mut a, 1, false, 0);
        a.poll(&ctx);
        assert!(!a.quit && a.quit_when_done && a.tasks.len() == 1);
        done.send(()).unwrap();
        settle(&mut a, &ctx);
        assert!(a.quit);
        // a copy that ends with something to ask (the game, to be added): Vessel stays for that
        a.quit = false;
        let two = dirname(&scratch::put(&join(&h.dir, "Two/two.exe"), "MZ"));
        a.import_folder(&two);
        answer(&mut a, 1, false, 0);
        a.quit_vessel(&ctx);
        answer(&mut a, 1, false, 0);
        settle(&mut a, &ctx);
        a.poll(&ctx);
        assert!(!a.quit && !a.quit_when_done && a.edit.is_some() && isfile(&join(&a.s.games_root, "Two/two.exe")));
        // Quit in the tray in the middle of it: the window opens to ask
        let (mut a, ctx, tx) = in_tray();
        let done = copying(&mut a, &ctx);
        tx.send(AppEvent::TrayQuit).unwrap();
        assert!(!a.wait_in_tray());
        a.poll(&ctx);
        assert_eq!(a.dialogs.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), ["Still working"]);
        // "Quit when it's done", and hidden again: it ends there once the copy is over
        answer(&mut a, 1, false, 0);
        done.send(()).unwrap();
        assert!(a.wait_in_tray());
    }

    #[test]
    fn an_installer_is_asked_about_and_found_again() {
        let h = scratch::home();
        let exe = scratch::put(&join(&h.dir, "g/setup.exe"), "MZ");
        let proton = scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        // (it installs a game, and goes on until it's told to end, or half a minute at most)
        let end = join(&h.dir, "end");
        scratch::script(&join(&proton, "proton"), &format!(
            "d=\"$STEAM_COMPAT_DATA_PATH/pfx/drive_c/Game\"; /bin/mkdir -p \"$d\"; echo > \"$d/game.exe\"; i=0; while [ ! -e '{end}' ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done"));
        let (mut a, ctx) = app();
        a.run_installer(&Install::new(&exe, "Thing", &a.s));
        assert_eq!(a.installers.len(), 1);
        // quitting asks about it
        a.quit_vessel(&ctx);
        assert!(!a.quit && a.dialogs.len() == 1 && a.dialogs[0].title == "Still running" && a.dialogs[0].text.starts_with("The installer of Thing is still running"), "{}", a.dialogs[0].text);
        answer(&mut a, 1, false, 0);
        assert!(a.quit);
        // Vessel is opened again while it still installs: it's followed again
        let (mut b, _ctx) = app();
        assert!(b.installers.len() == 1 && b.installers[0].child.is_none());
        scratch::wait("it runs", || !runners::prefix_procs(&b.installers[0].e, &b.s).is_empty());
        b.poll_installers();
        assert!(b.installers.len() == 1 && b.edit.is_none(), "it still runs");
        // and once it's over, what it installed is there to be added
        std::fs::write(&end, "").unwrap();
        scratch::wait("the installer ends", || {
            b.installers.iter_mut().for_each(|i| i.checked = 0.0);
            b.poll_installers();
            b.installers.is_empty()
        });
        let e = b.edit.take().unwrap().0.e;
        assert!(e.name == "Thing" && e.exe.ends_with("Game/game.exe"), "{e:?}");
        // closed before it was answered: the next Vessel asks again
        let (mut c, _ctx) = app();
        assert!(c.installers.len() == 1 && util::exists(&installing_file()));
        c.poll_installers();
        assert!(c.installers.is_empty());
        let (d, purpose) = c.edit.take().unwrap();
        assert!(d.e.exe.ends_with("Game/game.exe"), "{:?}", d.e);
        // answered: the one after knows of none
        c.edit_closed(d, purpose, false);
        let (d, _ctx) = app();
        assert!(d.installers.is_empty() && !util::exists(&installing_file()));
        drop(a);
    }

    #[test]
    fn archives_go_on_unpacking_in_the_tray() {
        let h = scratch::home();
        scratch::put(&join(&h.dir, "d0/game.exe"), "MZ");
        let tar = join(&h.dir, "a0.tar.gz");
        assert!(std::process::Command::new("tar").args(["-czf", &tar, "-C", &h.dir, "d0"]).status().unwrap().success());
        let archives: Vec<String> = (0..4).map(|i| {
            let to = join(&h.dir, &format!("a{i}.tar.gz"));
            if to != tar {
                std::fs::copy(&tar, &to).unwrap();
            }
            to
        }).collect();
        let (mut a, ctx, tx) = in_tray();
        a.import_paths(&ctx, archives);
        assert!(a.tasks.len() == UNPACK_AT_ONCE && a.archive_queue.len() == 2);
        // nobody opens the window until all four are unpacked (or, as it was, never: then after a while)
        let games = a.s.games_root.clone();
        let unpacked = move || util::listdir(&games).iter().filter(|d| isfile(&join(&join(&games, d), "game.exe"))).count();
        let seen = unpacked.clone();
        let opener = std::thread::spawn(move || {
            for _ in 0..500 {
                if seen() == 4 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            tx.send(AppEvent::TrayOpen).unwrap();
            tx
        });
        assert!(!a.wait_in_tray());
        let _tx = opener.join().unwrap();
        assert!(a.archive_queue.is_empty() && unpacked() == 4, "the ones that waited were unpacked in the tray");
        // what they have to ask waited for the window
        settle(&mut a, &ctx);
        assert_eq!(a.edit_queue.len() + a.edit.iter().count(), 4);
    }

    #[test]
    fn a_removed_game_takes_its_pictures_along() {
        let _h = scratch::home();
        let (e, f) = (game("a", "A"), game("b", "B"));
        let (mut a, ctx) = app();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 60.0));
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for e in [&e, &f] {
                a.pics.paint(ui, e, rect, Shape::Cover, false, 4.0, Color32::BLACK);
            }
        });
        // (nothing draws here: the textures made are let go of, as a painter would take them)
        out.textures_delta.clear();
        assert_eq!((a.pics.held("a"), a.pics.held("b")), (1, 1));
        a.remove("a");
        answer(&mut a, 1, false, 0);
        assert_eq!((a.pics.held("a"), a.pics.held("b")), (0, 1));
        // one that went without this window (another Vessel took it out): gone with the next look at the list
        store::remove_entry("b").unwrap();
        a.reload();
        assert_eq!(a.pics.held("b"), 0);
    }

    #[test]
    fn a_long_log_says_what_is_left_out() {
        let h = scratch::home();
        let (mut a, _ctx) = app();
        let path = join(&store::logs_dir(), "g.log");
        let lines: String = (0..50_000).map(|i| format!("line {i:05}\n")).collect();
        scratch::put(&path, &format!("# when\n# what\n# in where\n\n{lines}"));
        // (read on a thread of its own, not by the window)
        let read = |a: &mut VesselApp| {
            a.open_log("Game", "g");
            assert!(a.log.as_ref().unwrap().job.is_some());
            scratch::wait("it's read", || {
                let v = a.log.as_mut().unwrap();
                if let Some(r) = v.job.as_mut().and_then(|j| j.poll()) {
                    v.set(r);
                }
                v.job.is_none()
            });
        };
        read(&mut a);
        let v = a.log.as_ref().unwrap();
        // its start (what was run, and where) and its end, with what's between them named
        assert!(v.note.starts_with("Only the end of this long log is shown") && v.note.contains("Open file has all of it"), "{}", v.note);
        assert!(v.text.starts_with("# when\n# what\n# in where\n\n[… ") && v.text.ends_with("line 49999\n"));
        assert!(v.text.len() < LOG_SHOWN as usize + 200);
        // a short one is all there, with nothing said about it
        scratch::put(&path, "# when\n\nshort\n");
        read(&mut a);
        let v = a.log.as_ref().unwrap();
        assert!(v.note.is_empty() && v.text == "# when\n\nshort\n");
        drop(h);
    }
}

#[cfg(test)]
mod screens {
    //! renders the window offscreen into PNGs: VESSEL_SCREENS=<folder> cargo test screens (with XDG_* set to a copy)
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn shot(h: &mut egui_kittest::Harness, dir: &str, name: &str) {
        for _ in 0..6 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        let img = h.render().expect("render");
        img.save(format!("{dir}/{name}.png")).unwrap();
    }

    #[test]
    fn screens() {
        let Ok(dir) = std::env::var("VESSEL_SCREENS") else { return };
        let (_tx, rx) = std::sync::mpsc::channel();
        let (launcher, lrx) = Launcher::new();
        let app = Rc::new(RefCell::new(VesselApp::new(launcher, lrx, rx, Default::default())));
        app.borrow_mut().checked_update = true;
        let a = app.clone();
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(vec2(1100.0, 720.0)).build_ui(move |ui| a.borrow_mut().frame(ui));
        shot(&mut h, &dir, "1-grid");
        // pointed at: the second cover lifts, its play button shows
        h.hover_at(egui::pos2(300.0, 260.0));
        shot(&mut h, &dir, "1b-grid-hover");
        h.hover_at(egui::pos2(1090.0, 710.0));
        app.borrow_mut().set("tab", "vr");
        shot(&mut h, &dir, "1c-empty-tab");
        app.borrow_mut().set("tab", "library");
        app.borrow_mut().set("view", "list");
        shot(&mut h, &dir, "2-list");
        app.borrow_mut().set("view", "grid");
        app.borrow_mut().set("size", "small");
        shot(&mut h, &dir, "3-grid-small");
        app.borrow_mut().set("size", "medium");
        let first = app.borrow().entries.first().map(|e| e.id.clone()).unwrap();
        app.borrow_mut().edit(&first);
        shot(&mut h, &dir, "4-edit");
        app.borrow_mut().edit = None;
        let ctx = h.ctx.clone();
        app.borrow_mut().open_settings(&ctx, false);
        shot(&mut h, &dir, "5-settings");
        app.borrow_mut().settings = None;
        app.borrow_mut().nsfw_shown = true;
        app.borrow_mut().set("tab", "nsfw");
        shot(&mut h, &dir, "6-nsfw");
        app.borrow_mut().set("tab", "library");
        app.borrow_mut().nsfw_shown = false;
        app.borrow_mut().remove(&first);
        shot(&mut h, &dir, "7-dialog");
        app.borrow_mut().dialogs.clear();
        app.borrow_mut().set("theme", "Light");
        shot(&mut h, &dir, "8-light");
        app.borrow_mut().set("theme", "Midnight");
        app.borrow_mut().set("kind", "app");
        shot(&mut h, &dir, "9-empty");
        app.borrow_mut().set("kind", "game");
        // the questions: whose cover, a prefix in use, a failed installer, several programs in a row, a damaged library
        let dialog = |h: &mut egui_kittest::Harness, name: &str| {
            shot(h, &dir, name);
            app.borrow_mut().dialogs.clear();
        };
        app.borrow_mut().ask_cover("/x/picture.png", Some(&first));
        dialog(&mut h, "10-cover");
        let e = store::get_entry(&first).unwrap();
        let u = runners::PrefixUse { others: vec![Entry { name: "Tidewater".into(), ..Entry::new() }], maybe: vec![] };
        let d = super::super::dialogs::in_use(&e, &u, &app.borrow().s);
        app.borrow_mut().dialogs.push(d);
        dialog(&mut h, "11-prefix");
        app.borrow_mut().ask_installer_failed(e, 0.0, "ended with an error (exit code 3)".into());
        dialog(&mut h, "12-installer");
        app.borrow_mut().add_queue.extend((0..6).map(|i| (format!("/x/program {i}.exe"), None)));
        shot(&mut h, &dir, "13-queue");
        app.borrow_mut().add_queue.clear();
        app.borrow_mut().edit = None;
        let good = std::fs::read(store::library_file()).unwrap();
        std::fs::write(store::library_file(), "[{").unwrap();
        app.borrow_mut().entries.clear();
        app.borrow_mut().reload();
        dialog(&mut h, "14-library");
        shot(&mut h, &dir, "15-library-closed");
        std::fs::write(store::library_file(), good).unwrap();
    }
}

#[cfg(test)]
#[path = "shots.rs"]
mod shots;
