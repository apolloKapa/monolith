//! Opening a program with Vessel (from the file manager, or `vessel FILE.exe`): its icon and name, what runs it,
//! and Run. It can go into the library too; a program already there runs as set up. Run turns the window into
//! a loading screen until the program's window shows.

use super::dialogs::{Dialog, show_stack};
use super::pics::Still;
use super::{Btn, Theme, check, muted_wrap};
use crate::files;
use crate::imaging::{self, Overlay};
use crate::runners::{self, is_windows};
use crate::shortcuts;
use crate::store::{self, Entry, Settings};
use crate::task::Job;
use crate::util::{self, dirname, join};
use egui::{Align, Key, Layout, vec2};
use std::process::Child;
use std::sync::mpsc::{Receiver, channel};

struct Loading {
    e: Entry,
    first: bool,
    t0: f64,
    proc: Child,
    log_name: String,
    ready_at: f64,
    checked: f64,
    check: Option<Receiver<Option<bool>>>,
    title: String,
    text: String,
    failed: bool,
}

pub struct QuickRun {
    path: String,
    s: Settings,
    e: Entry,
    known: bool,
    name: String,
    /// what an entry of the library runs with, and what's off about it
    runs_with: (String, String),
    runners: Vec<(String, String, String)>,
    choice: usize,
    /// what `choice` was when it opened: the default runner
    default_choice: usize,
    mangohud: bool,
    gamemode: bool,
    keep: bool,
    installer: bool,
    icon_img: image::RgbaImage,
    icon: Option<Still>,
    loading: Option<Loading>,
    dialogs: Vec<Dialog<QuickRun>>,
    /// what was in the way is being stopped, and what starts once it is: as it was set up when that was
    /// confirmed (#940)
    stopping: Option<(Job<String>, Entry)>,
    t: Theme,
    /// what the window is drawn with (Monolith's look where it is followed), its files looked at
    /// about once a second, its background in the shell's style
    look: super::shell::Look,
    watch: super::shell::Watch,
    skin: crate::skin::Skin,
    /// the window itself is see-through (made so when the shell's panels are: main.rs)
    pub clear: bool,
    started: bool,
    ctx: Option<egui::Context>,
    /// Install was clicked: the main window runs the installer, as it's set up here
    pub install: Option<crate::instance::Install>,
}

impl QuickRun {
    pub fn new(path: &str) -> Self {
        let s = store::settings();
        let (e, known) = shortcuts::quick_entry(path, &s);
        let icon_img = files::exe_icon(path).filter(|_| is_windows(path)).and_then(|d| imaging::decode(&d))
            .map(|img| imaging::fit(&img, 144, 144, true))
            .unwrap_or_else(|| imaging::placeholder(&e.name, 144, 144, None).0);
        let mut runners_list = Vec::new();
        if is_windows(path) {
            for v in runners::proton_versions() {
                runners_list.push((format!("Proton: {}", v.name), "proton".into(), v.path));
            }
            for v in runners::wine_versions() {
                runners_list.push((format!("Wine: {}", v.name), "wine".into(), v.path));
            }
        }
        runners_list.push(("Native (run it as a Linux program)".into(), "native".into(), String::new()));
        // what it's set to (its library entry), else the default Proton/Wine
        let want_v = if !e.version.is_empty() {
            // (its "newest": the one that is now)
            runners::newest_of(&e.version).map_or_else(|| e.version.clone(), |v| v.path)
        } else {
            match e.runner.as_str() {
                "proton" => runners::default_proton(&s),
                "wine" => runners::default_wine(&s),
                _ => String::new(),
            }
        };
        let choice = runners_list.iter().position(|(_, r, v)| *r == e.runner && (want_v.is_empty() || *v == want_v || r == "native"))
            .unwrap_or(0);
        let installer = is_windows(path) && files::is_installer(path) && !known;
        let look = super::current_look(&s);
        QuickRun {
            path: path.to_string(),
            name: e.name.clone(),
            runs_with: if known { runners::runs_with(&e, &s) } else { Default::default() },
            mangohud: e.mangohud,
            gamemode: e.gamemode,
            t: look.theme,
            look,
            watch: super::shell::Watch::new(),
            skin: Default::default(),
            clear: false,
            s,
            e,
            known,
            runners: runners_list,
            choice,
            default_choice: choice,
            keep: false,
            installer,
            icon_img,
            icon: None,
            loading: None,
            dialogs: vec![],
            stopping: None,
            started: false,
            ctx: None,
            install: None,
        }
    }

    /// the window's height for what it shows (fixed: tiling compositors float fixed-size windows)
    pub fn height(&self) -> f32 {
        let mut h = 22.0 + 76.0 + 14.0 + 3.0 * 32.0 + 14.0 + 34.0 + 22.0;
        if self.known {
            h += 4.0;
        }
        if self.installer {
            h += 46.0;
        }
        h
    }

    pub fn title(&self) -> String {
        format!("Run {}", util::basename(&self.path))
    }

    /// whether the shell's panels are see-through right now (the window is made see-through then)
    pub fn sees_through(&self) -> bool {
        self.look.skin.as_ref().is_some_and(|s| s.fill.a() < 255)
    }

    fn chosen(&self) -> Entry {
        let mut e = self.e.clone();
        if !self.known {
            let (_, r, v) = &self.runners[self.choice];
            e.name = if self.name.trim().is_empty() { self.e.name.clone() } else { self.name.trim().to_string() };
            e.runner = r.clone();
            e.version = v.clone();
            e.mangohud = self.mangohud;
            e.gamemode = self.gamemode;
            if e.runner != "native" {
                // written down, so it keeps its saves in the library when it's renamed there or the prefixes
                // folder changes. (It ran before under the name Vessel gave it: that prefix has its saves)
                let before = runners::prefix_of(&self.e, &self.s);
                e.prefix = if util::isdir(&before) { before } else { runners::prefix_of(&e, &self.s) };
            }
        }
        e
    }

    /// the installer as it's set up here. (The default runner stays the default: the game moves on with it)
    fn to_install(&self) -> crate::instance::Install {
        let e = self.chosen();
        crate::instance::Install {
            path: self.path.clone(),
            name: e.name,
            runner: e.runner,
            version: if self.choice == self.default_choice { String::new() } else { e.version },
            mangohud: e.mangohud,
            gamemode: e.gamemode,
        }
    }

    fn run(&mut self, ctx: &egui::Context) {
        // (one start at a time: Run pressed again while what was in the way is being stopped started it
        // twice, #940)
        if self.stopping.is_some() || self.loading.is_some() {
            return;
        }
        let e = self.chosen();
        if let Some(u) = runners::prefix_use(&e, &self.s) {
            self.dialogs.push(super::dialogs::in_use(&e, &u, &self.s)
                .then(move |q: &mut QuickRun, ans| {
                    if ans.button == Some(1) && q.stopping.is_none() {
                        let (e2, s) = (e.clone(), q.s.clone());
                        if let Some(ctx) = q.ctx.clone() {
                            q.stopping = Some((Job::start(&ctx, move |_| {
                                runners::stop_prefix(&e2, &s, 4.0);
                                Ok(String::new())
                            }), e));
                        }
                    }
                }));
            self.ctx = Some(ctx.clone());
            return;
        }
        self.start(e);
    }

    fn start(&mut self, mut e: Entry) {
        let first = e.runner != "native" && !util::isdir(&join(&runners::wine_prefix(&e, &self.s), "drive_c"));
        let started = if self.known || self.keep {
            if !self.known {
                e.id = util::new_id();
                e.icon = if is_windows(&self.path) { imaging::save_exe_icon(&e.id, &self.path).unwrap_or_default() } else { String::new() };
                if let Err(ex) = store::put_entry(&e) {
                    store::remove_file(&store::icons_dir(), &e.icon);
                    self.dialogs.push(Dialog::new("Can't add it to the library", format!("{}.", util::cap_first(&ex)))
                        .info("It wasn't started. Without “Add it to my library” it runs all the same."));
                    return;
                }
            }
            // through --launch: it keeps the playtime, like a menu shortcut
            let mut cmd = shortcuts::self_command();
            cmd.push("--launch".into());
            cmd.push(e.id.clone());
            let env: runners::Env = std::env::vars().collect();
            runners::detach(&cmd, &env).map(|c| (c, e.id.clone())).map_err(|x| x.to_string())
        } else {
            // (a log of this run's own: "Show log" once opened what another program said, #954)
            let log = runners::quick_log(&e);
            runners::start_process(&e, &self.s, None, None, false, Some(&log)).map(|c| (c, log)).map_err(|x| x.0)
        };
        match started {
            Err(ex) => self.dialogs.push(Dialog::new("Can't run it", ex)),
            Ok((proc, log_name)) => {
                let proton = e.runner == "proton";
                self.loading = Some(Loading {
                    title: format!("Starting {}", e.name),
                    text: if proton { "Starting Proton…".into() } else { "Starting…".into() },
                    e,
                    first,
                    t0: util::now(),
                    proc,
                    log_name,
                    ready_at: 0.0,
                    checked: 0.0,
                    check: None,
                    failed: false,
                });
            }
        }
    }

    /// what was in the way is stopped: starts what was confirmed then, unless something is starting
    /// already (#940)
    fn poll_stopping(&mut self) {
        let Some((job, _)) = &mut self.stopping else { return };
        if job.poll().is_none() {
            return;
        }
        let Some((_, e)) = self.stopping.take() else { return };
        if self.loading.is_none() {
            self.start(e);
        }
    }

    /// is its window there yet, did it end? (and what to say meanwhile); true: close the window
    fn tick(&mut self) -> bool {
        let s = self.s.clone();
        let Some(l) = &mut self.loading else { return false };
        if l.failed {
            return false;
        }
        let now = util::now();
        let el = (now - l.t0) as i64;
        if l.ready_at > 0.0 {
            // its window is up: "ready" for a moment, then gone
            return now - l.ready_at > 0.8;
        }
        if let Ok(Some(status)) = l.proc.try_wait() {
            use std::os::unix::process::ExitStatusExt;
            let code = status.code().unwrap_or_else(|| -status.signal().unwrap_or(0));
            if code != 0 && now - l.t0 < 60.0 {
                // it ended right away: say so, with its log
                l.failed = true;
                l.title = format!("{} closed right away", l.e.name);
                l.text = format!("Exit code {code}. Its log says what went wrong.");
                return false;
            }
            return true;
        }
        if let Some(rx) = &l.check {
            if let Ok(shown) = rx.try_recv() {
                l.check = None;
                // (its window is up; "ready" is only said of one that was seen)
                if shown == Some(true) && now - l.t0 > 1.2 {
                    l.ready_at = now;
                    l.title = format!("{} is ready", l.e.name);
                    l.text = format!("Started in {} s", el.max(1));
                    return false;
                }
                // (a desktop that can't say which windows are up: after some seconds it's known to be started
                // and no more, so that is what's said, with no time, and a little longer to read it, #939)
                if shown.is_none() && now - l.t0 > 8.0 {
                    l.ready_at = now + 2.2;
                    l.title = format!("{} was started", l.e.name);
                    l.text = "Vessel can't see windows on this desktop, so it may still be loading.".into();
                    return false;
                }
            }
        }
        if now - l.t0 > 180.0 {
            return true;
        }
        if l.check.is_none() && now - l.checked >= 0.7 {
            l.checked = now;
            let (tx, rx) = channel();
            let (e, pid) = (l.e.clone(), l.proc.id());
            std::thread::spawn(move || {
                let _ = tx.send(runners::has_window(&e, Some(pid), &s));
            });
            l.check = Some(rx);
        }
        let what = if l.e.runner != "native" {
            if el < 3 { "Starting Proton…" } else if l.first { "Setting up its prefix (the first start takes about a minute)…" } else { "Waiting for its window…" }
        } else {
            "Waiting for its window…"
        };
        l.text = format!("{what}  {el} s");
        false
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.started = true;
            super::install_fonts(&ctx, &self.look.font);
            super::apply_theme(&ctx, &self.t);
            self.icon = Some(Still::new(&ctx, "quick-icon", &self.icon_img, Overlay::None));
        }
        // (Monolith's look changed while this is open: taken up, as the main window does)
        if self.watch.changed() {
            let look = super::current_look(&self.s);
            if look != self.look {
                if look.font != self.look.font {
                    super::install_fonts(&ctx, &look.font);
                }
                super::apply_theme(&ctx, &look.theme);
                self.t = look.theme;
                self.look = look;
            }
        }
        if self.look.monolith {
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
        let t = self.t;
        self.ctx = Some(ctx.clone());
        self.poll_stopping();
        if self.loading.is_some() {
            if self.tick() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // (No animations: the ring stands still, only looked whether it's up)
            if super::still() { ctx.request_repaint_after(std::time::Duration::from_millis(200)); } else { ctx.request_repaint(); }
        }
        super::paint_background(ui, &t, self.look.skin.as_ref(), &mut self.skin, ctx.content_rect(), self.clear);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 22, bottom: 18 }))
            .show(ui, |ui| {
                if self.loading.is_some() {
                    self.loading_page(ui);
                } else {
                    self.form(ui);
                }
            });
        show_stack(self, |q| &mut q.dialogs, &ctx, &t);
    }

    /// a frame of it, and its loading page with nothing really started (for the offscreen pictures)
    #[cfg(test)]
    pub fn show_frame(&mut self, ui: &mut egui::Ui) {
        self.frame(ui);
    }

    #[cfg(test)]
    pub fn fake_loading(&mut self) {
        let e = self.chosen();
        self.loading = Some(Loading {
            title: format!("Starting {}", e.name), text: "Setting up its prefix (the first start takes about a minute)…  7 s".into(),
            first: true, t0: util::now() - 7.0, proc: std::process::Command::new("sleep").arg("30").spawn().unwrap(),
            log_name: "quick".into(), ready_at: 0.0, checked: util::now() + 1e6, check: None, failed: false, e,
        });
    }

    #[cfg(test)]
    pub fn end_fake_loading(&mut self) {
        if let Some(mut l) = self.loading.take() {
            let _ = l.proc.kill();
            let _ = l.proc.wait();
        }
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        // (what was in the way is being stopped, and what was confirmed starts after it: nothing here can be
        // changed or run meanwhile; Cancel still closes, #940)
        let free = self.stopping.is_none();
        ui.spacing_mut().item_spacing.y = 14.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let (rect, _) = ui.allocate_exact_size(vec2(72.0, 72.0), egui::Sense::hover());
            if let Some(i) = &self.icon {
                i.paint(ui, rect, t.corner(14.0, 72.0), "");
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(egui::TextEdit::singleline(&mut self.name).font(super::bold(18.0)).frame(egui::Frame::NONE)
                    .interactive(!self.known && free).desired_width(f32::INFINITY));
                muted_wrap(ui, &t, &shortcuts::display_path(&self.path));
                if self.known {
                    let note = if self.runs_with.1.is_empty() { "In your library: runs with its own settings" } else { self.runs_with.1.as_str() };
                    let w = ui.available_width();
                    super::elided_label(ui, note, super::body(13.0), t.muted, w).on_hover_text(note);
                }
            });
        });
        super::form_row(ui, &t, 70.0, "Run with", |ui| {
            ui.add_enabled_ui(!self.known && free, |ui| {
                // (one in the library: what launching it picks, which isn't in the list when its version is gone)
                let current = if self.known { &self.runs_with.0 } else { &self.runners[self.choice].0 };
                egui::ComboBox::from_id_salt("quick-runner").selected_text(current)
                    .width(ui.available_width() - 4.0).show_ui(ui, |ui| {
                        for (i, (label, _, _)) in self.runners.iter().enumerate() {
                            ui.selectable_value(&mut self.choice, i, label);
                        }
                    });
            });
        });
        super::form_row(ui, &t, 70.0, "", |ui| {
            ui.horizontal(|ui| {
                check(ui, &t, &mut self.mangohud, "MangoHud", !self.known && free);
                check(ui, &t, &mut self.gamemode, "GameMode", !self.known && free);
            });
            if !self.known {
                // (Install always adds what it installed, so this is about the file itself)
                check(ui, &t, &mut self.keep, if self.installer { "Run adds this file to my library" } else { "Add it to my library" }, free);
            }
        });
        if self.installer {
            muted_wrap(ui, &t, "This looks like an installer: Install runs it in a new prefix with what's picked here, then adds the game.");
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                if Btn::new("Open folder").show(ui, &t).clicked() {
                    runners::open_path(&dirname(&self.path));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enter = self.dialogs.is_empty() && ui.input(|i| i.key_pressed(Key::Enter));
                    if Btn::new(if free { "Run" } else { "Stopping…" }).primary().min_width(80.0).enabled(free).show(ui, &t).clicked() || enter {
                        self.run(&ctx);
                    }
                    let native = self.runners[self.choice].1 == "native";
                    let mut install = Btn::new("Install").enabled(!native && free);
                    if native {
                        install = install.tip("Installing needs a Proton or Wine: pick one above (Vessel's settings can get one)");
                    }
                    if self.installer && install.show(ui, &t).clicked() && !native {
                        self.install = Some(self.to_install());
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if Btn::new("Cancel").show(ui, &t).clicked() || (self.dialogs.is_empty() && ui.input(|i| i.key_pressed(Key::Escape))) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
    }

    fn loading_page(&mut self, ui: &mut egui::Ui) {
        let t = self.t;
        let ctx = ui.ctx().clone();
        let l = self.loading.as_ref().unwrap();
        let time = if super::still() { 0.0 } else { ui.input(|i| i.time) as f32 };
        let avail = ui.available_size();
        ui.vertical_centered(|ui| {
            ui.add_space(((avail.y - 96.0 - 90.0) / 2.0).max(0.0));
            let (rect, _) = ui.allocate_exact_size(vec2(96.0, 96.0), egui::Sense::hover());
            // the program's icon with a ring turning round it; an arc that grows and shrinks as it turns
            let w = (96.0f32 / 26.0).max(3.0);
            let r = (96.0 - w) / 2.0 - 1.0;
            let done = l.ready_at > 0.0 || l.failed;
            ui.painter().circle_stroke(rect.center(), r, egui::Stroke::new(w, super::alpha(t.accent, 0.16)));
            if done {
                ui.painter().circle_stroke(rect.center(), r, egui::Stroke::new(w, t.accent));
            } else {
                let angle = (time * 300.0) % 360.0;
                let span = 70.0 + 60.0 * (1.0 + (angle * 2.0).to_radians().sin()) / 2.0;
                super::arc(ui.painter(), rect.center(), r, angle * 2.0, span, egui::Stroke::new(w, t.accent));
            }
            if let Some(i) = &self.icon {
                let inner = egui::Rect::from_center_size(rect.center(), vec2(54.0, 54.0));
                i.paint(ui, inner, t.corner(10.0, 54.0), "");
            }
            ui.add_space(6.0);
            super::label(ui, &l.title, super::bold(20.0), t.text);
            muted_wrap(ui, &t, &l.text);
        });
        let log = join(&store::logs_dir(), &format!("{}.log", l.log_name));
        let failed = l.failed;
        ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if failed {
                        if Btn::new("Close").show(ui, &t).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if Btn::new("Show log").show(ui, &t).clicked() {
                            runners::open_path(&log);
                        }
                    } else if Btn::new("Hide").tip("Close this window; the program keeps starting").show(ui, &t).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
    }
}

pub struct Wrapper(pub std::rc::Rc<std::cell::RefCell<QuickRun>>);

impl eframe::App for Wrapper {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.borrow_mut().frame(ui);
    }
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let q = self.0.borrow();
        if q.clear && q.sees_through() {
            return [0.0; 4];
        }
        q.t.bg.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn what_is_picked_is_what_is_used() {
        let h = scratch::home();
        let nine = scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-10"));
        let exe = scratch::put(&join(&h.dir, "Cool/setup.exe"), "MZ");
        let mut q = QuickRun::new(&exe);
        assert!(q.installer);
        // Install as it is: the default runner stays the default
        let i = q.to_install();
        assert_eq!((i.name.as_str(), i.runner.as_str(), i.version.as_str()), ("Cool", "proton", ""));
        // another name and another version go along
        q.name = " Cooler ".into();
        q.choice = q.runners.iter().position(|r| r.2 == nine).unwrap();
        q.mangohud = true;
        let i = q.to_install();
        assert_eq!((i.name.as_str(), i.version.as_str(), i.mangohud), ("Cooler", nine.as_str(), true));
    }

    #[test]
    fn a_kept_game_keeps_its_prefix() {
        let h = scratch::home();
        scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        let exe = scratch::put(&join(&h.dir, "Cool/cool.exe"), "MZ");
        let mut q = QuickRun::new(&exe);
        let root = store::settings().prefix_root;
        assert_eq!(q.chosen().prefix, join(&root, "cool"));
        q.name = "Cooler".into();
        assert_eq!(q.chosen().prefix, join(&root, "cooler"));
        // it ran once under the name Vessel gave it: its saves are there
        std::fs::create_dir_all(join(&root, "cool")).unwrap();
        assert_eq!(q.chosen().prefix, join(&root, "cool"));
        q.choice = q.runners.iter().position(|r| r.1 == "native").unwrap();
        assert_eq!(q.chosen().prefix, "");
    }

    #[test]
    fn a_game_from_the_library_shows_what_runs_it() {
        let h = scratch::home();
        scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        scratch::script(&join(&store::runners_dir(), "wine/wine-9/bin/wine"), "exit 0");
        let exe = scratch::put(&join(&h.dir, "Cool/cool.exe"), "MZ");
        store::put_entry(&Entry { id: "a".into(), name: "Cool".into(), exe: exe.clone(), runner: "wine".into(), version: "/gone/wine-ge-8/bin/wine".into(), ..Entry::new() }).unwrap();
        let q = QuickRun::new(&exe);
        assert!(q.known);
        assert_eq!(q.runs_with.0, "Wine: wine-9");
        assert!(q.runs_with.1.contains("wine-ge-8"));
    }

    #[test]
    fn a_start_nobody_saw_is_not_called_ready() {
        let h = scratch::home();
        let exe = scratch::script(&join(&h.dir, "g.sh"), "exec sleep 30");
        let mut q = QuickRun::new(&exe);
        let name = q.chosen().name;
        // nine seconds in, and what the desktop says about its window: (closes now, title, text, done)
        let mut after = |shown: Option<bool>| {
            q.fake_loading();
            let l = q.loading.as_mut().unwrap();
            l.t0 = util::now() - 9.0;
            let (tx, rx) = channel();
            tx.send(shown).unwrap();
            l.check = Some(rx);
            let close = q.tick();
            let l = q.loading.as_ref().unwrap();
            let out = (close, l.title.clone(), l.text.clone(), l.ready_at > 0.0);
            q.end_fake_loading();
            out
        };
        // it can't say: started, and no more than that
        let (close, title, text, done) = after(None);
        assert!(!close && done && title == format!("{name} was started") && !text.contains("Started in") && !text.contains("ready"), "{title}: {text}");
        // seen: ready, with the time it took
        let (_, title, text, done) = after(Some(true));
        assert!(done && title == format!("{name} is ready") && text == "Started in 9 s", "{title}: {text}");
        // not there yet: it goes on waiting
        let (close, title, _, done) = after(Some(false));
        assert!(!close && !done && title.starts_with("Starting"), "{title}");
    }

    #[test]
    fn run_pressed_again_while_it_stops_starts_it_once() {
        let h = scratch::home();
        let exe = scratch::script(&join(&h.dir, "g.sh"), "exec sleep 30");
        let mut q = QuickRun::new(&exe);
        let ctx = egui::Context::default();
        // what was in the way is being stopped, for what was confirmed
        let confirmed = q.chosen();
        let (done, wait) = channel::<()>();
        q.stopping = Some((Job::start(&ctx, move |_| {
            let _ = wait.recv();
            Ok(String::new())
        }), confirmed.clone()));
        // Run again meanwhile, and another name typed: nothing starts, nothing is asked
        q.run(&ctx);
        q.name = "Another".into();
        q.poll_stopping();
        assert!(q.loading.is_none() && q.dialogs.is_empty() && q.stopping.is_some());
        done.send(()).unwrap();
        scratch::wait("it's stopped", || {
            q.poll_stopping();
            q.stopping.is_none()
        });
        // it starts once, as it was confirmed
        let (name, pid) = q.loading.as_ref().map(|l| (l.e.name.clone(), l.proc.id())).expect("it starts");
        assert_eq!(name, confirmed.name);
        // Run while it starts, and a stop that ends only now: still that one
        q.run(&ctx);
        q.stopping = Some((Job::start(&ctx, |_| Ok(String::new())), confirmed));
        scratch::wait("it's stopped", || {
            q.poll_stopping();
            q.stopping.is_none()
        });
        assert_eq!(q.loading.as_ref().map(|l| l.proc.id()), Some(pid));
        q.end_fake_loading();
    }
}

#[cfg(test)]
mod screens {
    use super::*;

    #[test]
    fn quickrun_screens() {
        let (Ok(dir), Ok(exe)) = (std::env::var("VESSEL_SCREENS"), std::env::var("VESSEL_QUICK_EXE")) else { return };
        let q = std::rc::Rc::new(std::cell::RefCell::new(QuickRun::new(&exe)));
        let h = q.borrow().height();
        let q2 = q.clone();
        let mut harness = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(vec2(500.0, h)).build_ui(move |ui| q2.borrow_mut().frame(ui));
        harness.run_steps(4);
        harness.render().unwrap().save(format!("{dir}/q1-form.png")).unwrap();
        let e = q.borrow().chosen();
        q.borrow_mut().loading = Some(Loading {
            title: format!("Starting {}", e.name), text: "Setting up its prefix (the first start takes about a minute)…  7 s".into(),
            first: true, t0: util::now() - 7.0, proc: std::process::Command::new("sleep").arg("5").spawn().unwrap(),
            log_name: "quick".into(), ready_at: 0.0, checked: util::now() + 1e6, check: None, failed: false, e,
        });
        harness.run_steps(3);
        harness.render().unwrap().save(format!("{dir}/q2-loading.png")).unwrap();
    }

    #[test]
    fn cover_search_online() {
        if std::env::var("VESSEL_NET").is_err() {
            return;
        }
        let c = crate::net::cover_candidates("Hades", "").unwrap().0;
        assert!(!c.is_empty());
        let data = crate::net::http_get(&c[0].thumb, &[], 15).unwrap();
        assert!(imaging::decode(&data).is_some());
        println!("{} covers, first {} ({} bytes)", c.len(), c[0].label, data.len());
    }
}
