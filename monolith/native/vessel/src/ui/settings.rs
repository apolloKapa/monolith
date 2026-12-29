//! Vessel's settings.

use super::dialogs::{Dialog, Pick, PickOpts, poll_pick, show_stack};
use super::{Btn, Kind, THEMES, Theme, check, field, form_row, h2, muted, muted_wrap, panel_frame, progress};
use crate::files::Progress;
use crate::net::{self, PROTON_SOURCES, UpdateInfo};
use crate::runners;
use crate::shortcuts;
use crate::store::{self, Settings, VERSION};
use crate::task::Job;
use crate::util;
use egui::{Color32, Id, Key, Modifiers, vec2};
use serde_json::Value;

pub const SIZES: &[(&str, f32)] = &[("small", 140.0), ("medium", 172.0), ("large", 214.0)];

pub fn tray_available() -> bool {
    (|| -> zbus::Result<bool> {
        let c = zbus::blocking::Connection::session()?;
        let reply = c.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"),
                                  "NameHasOwner", &("org.kde.StatusNotifierWatcher",))?;
        reply.body().deserialize::<bool>()
    })()
    .unwrap_or(false)
}

// ---- the NSFW tab's key combination, written the way Qt wrote it ("Ctrl+Shift+N") ----------------

pub fn parse_shortcut(s: &str) -> Option<egui::KeyboardShortcut> {
    let parts: Vec<&str> = s.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    let (last, mods) = parts.split_last()?;
    let mut m = Modifiers::NONE;
    for p in mods {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" => m.ctrl = true,
            "alt" => m.alt = true,
            "shift" => m.shift = true,
            "meta" | "super" | "win" => m.mac_cmd = true,
            _ => return None,
        }
    }
    let key = Key::from_name(last).or_else(|| Key::from_name(&last.to_uppercase()))?;
    Some(egui::KeyboardShortcut::new(m, key))
}

pub fn shortcut_text(m: Modifiers, key: Key) -> String {
    let mut out = String::new();
    if m.ctrl || m.command && !m.mac_cmd {
        out.push_str("Ctrl+");
    }
    if m.alt {
        out.push_str("Alt+");
    }
    if m.shift {
        out.push_str("Shift+");
    }
    if m.mac_cmd {
        out.push_str("Meta+");
    }
    out.push_str(key.name());
    out
}

pub struct SettingsDialog {
    s: Settings,
    /// the look: "auto" (Monolith's where it is) or "own"; the corners the same way
    look: String,
    round_follow: bool,
    roundness: f32,
    /// Monolith's look was found here, and its Roundness (the window tells, each frame)
    pub monolith: bool,
    pub shell_round: Option<super::shell::ShellRound>,
    theme: String,
    accent: String,
    size: String,
    close_to_tray: bool,
    tray_ok: bool,
    win_runner: String,
    proton: String,
    /// the default Proton as it was when the dialog opened: saved only if changed here (the automatic
    /// GE-Proton check may have moved it meanwhile)
    proton_open: String,
    wine_open: String,
    protons: Vec<(String, String)>,
    auto_ge: bool,
    auto_dw: bool,
    wine: String,
    wines: Vec<(String, String)>,
    prefix_root: String,
    wayland: String,
    exe_opener: bool,
    use_umu: bool,
    has_umu: bool,
    winetricks: Option<String>,
    wt_note: String,
    wt_job: Option<Job<String>>,
    show_nsfw: bool,
    blur_nsfw: bool,
    hide_nsfw: bool,
    nsfw_key: String,
    capturing: bool,
    games_root: String,
    look_up: bool,
    save_backups: bool,
    saves_dir: String,
    vr_options: String,
    start_wivrn: bool,
    has_wivrn: bool,
    vr_note: String,
    sgdb: String,
    proton_note: String,
    /// which Proton is downloading, and the default Proton picked when it was started
    proton_job: Option<(String, String, Job<String>)>,
    update_note: String,
    update_info: Option<UpdateInfo>,
    update_ready: bool,
    check_job: Option<Job<UpdateInfo>>,
    update_job: Option<Job<String>>,
    pub scroll_to_bottom: bool,
    /// where the page is scrolled to next (for the offscreen pictures)
    #[cfg(test)]
    pub scroll_at: Option<f32>,
    /// Restart Vessel was clicked
    pub restart: bool,
    /// it's saved (from a question's button): the window can close
    saved: bool,
    /// why .exe files don't open with Vessel although that's on ("" when they do, or it's off)
    opener_note: String,
    /// turned off, and still there
    opener_stays: bool,
    pick: Option<Pick<SettingsDialog>>,
    dialogs: Vec<Dialog<SettingsDialog>>,
    accent_color: Color32,
}

impl SettingsDialog {
    pub fn new() -> Self {
        let s = store::settings();
        let xr = runners::xrizer_dir();
        let wj = runners::wivrn_json().into_iter().any(|j| util::isfile(&j));
        let has_wivrn = runners::which("wivrn-server").is_some();
        let vr_note = format!("WiVRn: {}{} · OpenXR runtime: {} · OpenVR games: {}",
            if has_wivrn { "installed" } else { "not installed" },
            if runners::wivrn_running() { ", running" } else { "" },
            if wj { "WiVRn" } else { "not found" },
            if xr.is_empty() { "no xrizer/OpenComposite found".into() } else { format!("xrizer ({xr})") });
        let winetricks = runners::which("winetricks");
        let mut d = SettingsDialog {
            look: s.look.clone(),
            round_follow: s.round_follow,
            roundness: s.roundness,
            monolith: false,
            shell_round: None,
            theme: if THEMES.iter().any(|(n, _)| *n == s.theme) { s.theme.clone() } else { "Midnight".into() },
            accent: s.accent.clone(),
            size: s.size.clone(),
            close_to_tray: s.close_to_tray,
            tray_ok: tray_available(),
            win_runner: s.windows_runner.clone(),
            proton: String::new(),
            proton_open: String::new(),
            wine_open: String::new(),
            protons: vec![],
            auto_ge: s.auto_ge,
            auto_dw: s.auto_dw,
            wine: String::new(),
            wines: vec![],
            prefix_root: s.prefix_root.clone(),
            wayland: s.wayland.clone(),
            exe_opener: s.exe_opener,
            use_umu: s.use_umu,
            has_umu: runners::which("umu-run").is_some(),
            wt_note: format!("Winetricks: {}", winetricks.clone().unwrap_or_else(|| "not installed".into())),
            winetricks,
            wt_job: None,
            show_nsfw: s.show_nsfw,
            blur_nsfw: s.blur_nsfw,
            hide_nsfw: s.nsfw_hidden,
            nsfw_key: if s.nsfw_key.is_empty() { "Ctrl+Shift+N".into() } else { s.nsfw_key.clone() },
            capturing: false,
            games_root: s.games_root.clone(),
            look_up: s.look_up,
            save_backups: s.save_backups,
            saves_dir: crate::saves::root(&s),
            vr_options: s.vr_options.clone(),
            start_wivrn: s.start_wivrn,
            has_wivrn,
            vr_note,
            sgdb: s.sgdb_key.clone(),
            proton_note: format!("Goes into {}", runners::proton_install_dir()),
            proton_job: None,
            update_note: String::new(),
            update_info: None,
            update_ready: false,
            check_job: None,
            update_job: None,
            scroll_to_bottom: false,
            #[cfg(test)]
            scroll_at: None,
            restart: false,
            saved: false,
            opener_stays: !s.exe_opener && shortcuts::opener_left(),
            opener_note: if s.exe_opener { shortcuts::opener_works().err().unwrap_or_default() } else { String::new() },
            pick: None,
            dialogs: vec![],
            accent_color: Color32::WHITE,
            s,
        };
        let (proton, wine) = (d.s.proton.clone(), runners::default_wine(&d.s));
        d.fill_runners(proton, wine);
        d.proton_open = d.proton.clone();
        d.wine_open = d.wine.clone();
        d
    }

    /// reads which Protons and Wines there are, with these two picked (if they're there)
    fn fill_runners(&mut self, proton: String, wine: String) {
        self.protons = runners::proton_versions().into_iter().map(|v| (v.name, v.path)).collect();
        // "" in settings.json: whichever GE-Proton is newest, so new releases take over by themselves
        let ge = net::newest_ge();
        if !ge.is_empty() {
            self.protons.insert(0, (format!("Newest GE-Proton (now {ge})"), String::new()));
        }
        if self.protons.is_empty() {
            self.protons.push(("None installed".into(), String::new()));
        }
        // (the one that's used with nothing picked: the newest DWProton is only for who picks it)
        let first = self.protons[0].1.clone();
        if let Some(dw) = runners::newest_choices().into_iter().find(|(_, v)| v == runners::NEWEST_DW) {
            self.protons.insert(usize::from(!ge.is_empty()), dw);
        }
        self.proton = if !proton.is_empty() && self.protons.iter().any(|(_, p)| *p == proton) { proton } else { first };
        self.wines = runners::wine_versions().into_iter().map(|v| (v.name, v.path)).collect();
        if self.wines.is_empty() {
            self.wines.push(("None installed".into(), String::new()));
        }
        self.wine = if self.wines.iter().any(|(_, p)| *p == wine) { wine } else { self.wines[0].1.clone() };
    }

    /// a Proton was downloaded: it's in the list now, and what's picked here but not saved yet stays picked.
    /// Only a GE-Proton becomes the default, and only if nothing else was picked while it downloaded (`before`)
    fn got_proton(&mut self, source: &str, before: &str, tag: &str) {
        // (with "Newest DWProton" picked a DWProton is the default by itself)
        let moves_on = source == "dw" && self.proton == runners::NEWEST_DW;
        let takes_over = source == "ge" && self.proton == before;
        let proton = if takes_over { String::new() } else { self.proton.clone() };
        self.fill_runners(proton, self.wine.clone());
        self.proton_note = if takes_over || moves_on {
            format!("{tag} is installed and is now the default.")
        } else {
            format!("{tag} is installed: pick it for a game in its Proton version list, or as the default above.")
        };
    }

    /// the theme as it's set up here
    fn preview_theme(&self) -> Theme {
        super::theme_named(&self.theme, &self.accent)
    }

    /// the look as it's set up here (shown at once, kept with Save): whose colours, the theme, the
    /// accent, whose corners, Vessel's own Roundness
    pub fn preview_look(&self) -> (String, String, String, bool, f32) {
        (self.look.clone(), self.theme.clone(), self.accent.clone(), self.round_follow, self.roundness)
    }

    pub fn check_updates(&mut self, ctx: &egui::Context) {
        if self.update_ready {
            self.restart = true;
            return;
        }
        if let Some(info) = self.update_info.clone().filter(|i| i.newer && !i.url.is_empty() && crate::appimage().is_some()) {
            self.update_job = Some(Job::start(ctx, move |report| net::install_update(&info, report)));
            return;
        }
        self.update_note = "Checking GitHub…".into();
        self.check_job = Some(Job::start(ctx, |_| net::check_update()));
    }

    fn poll_jobs(&mut self) {
        if let Some((source, before, job)) = &mut self.proton_job {
            let label = PROTON_SOURCES.iter().find(|p| p.key == source).map(|p| p.label).unwrap_or("Proton");
            match &job.last {
                Some(Progress::Download(done, total, tag)) if *total > 0 => {
                    self.proton_note = format!("Downloading {tag}: {} / {} MB", done >> 20, total >> 20)
                }
                Some(Progress::Unpack(tag)) => self.proton_note = format!("Unpacking {tag}…"),
                _ => {}
            }
            if let Some(r) = job.poll() {
                let (source, before) = (source.clone(), before.clone());
                self.proton_job = None;
                match r {
                    Err(e) => self.proton_note = format!("Couldn't get {label}: {e}"),
                    Ok(tag) => self.got_proton(&source, &before, &tag),
                }
            }
        }
        if let Some(job) = &mut self.wt_job {
            if let Some(r) = job.poll() {
                self.wt_job = None;
                match r {
                    Ok(path) => {
                        self.wt_note = format!("Winetricks: {path}");
                        self.winetricks = Some(path);
                    }
                    Err(e) => self.wt_note = format!("Download failed: {e}"),
                }
            }
        }
        if let Some(job) = &mut self.check_job {
            if let Some(r) = job.poll() {
                self.check_job = None;
                match r {
                    Err(e) => self.update_note = format!("Couldn't check for updates: {e}"),
                    Ok(info) => {
                        self.update_note = if !info.newer {
                            format!("Vessel {VERSION} is the newest version.")
                        } else if !info.url.is_empty() && crate::appimage().is_some() {
                            format!("Vessel {} is out.", info.version)
                        } else if info.other_cpu {
                            format!("Vessel {} is out, but not as an AppImage for this PC ({}): see the release page.", info.version, runners::machine())
                        } else {
                            format!("Vessel {} is out: get it from the release page.", info.version)
                        };
                        self.update_info = Some(info);
                    }
                }
            }
        }
        if let Some(job) = &mut self.update_job {
            if let Some(Progress::Download(done, total, ver)) = &job.last {
                self.update_note = format!("Downloading Vessel {ver}: {} / {} MB", done >> 20, total >> 20);
            }
            if let Some(r) = job.poll() {
                self.update_job = None;
                match r {
                    Err(e) => self.update_note = format!("Couldn't update: {e}"),
                    Ok(v) => {
                        self.update_ready = true;
                        self.update_note = format!("Vessel {v} is installed. Restart Vessel to use it (unsaved settings here are lost).");
                    }
                }
            }
        }
    }

    // NSFW password: changed at once (the old one is asked first), not with Save
    fn ask_old_password(&mut self, then: impl FnOnce(&mut SettingsDialog) + 'static) {
        let rec = store::settings().nsfw_pass;
        if !store::settings().has_password() {
            then(self);
            return;
        }
        self.dialogs.push(Dialog::new("NSFW password", "Current password:").input("Password", true).then(move |d: &mut SettingsDialog, a| {
            if a.button != Some(1) {
                return;
            }
            if store::password_ok(&a.text, &rec) {
                then(d);
            } else {
                d.dialogs.push(Dialog::new("NSFW password", "That's not the password."));
            }
        }));
    }

    fn save_password(&mut self, record: Value) {
        if let Err(e) = store::save_settings(&[("nsfw_pass", record)]) {
            self.dialogs.push(Dialog::new("NSFW password", format!("It couldn't be saved, so it's still as it was: {e}.")));
        }
    }

    fn set_password(&mut self) {
        self.ask_old_password(|d| {
            d.dialogs.push(Dialog::new("NSFW password", "New password:").input("Password", true).then(|d: &mut SettingsDialog, a| {
                if a.button != Some(1) || a.text.is_empty() {
                    return;
                }
                let pw = a.text;
                d.dialogs.push(Dialog::new("NSFW password", "The same password again:").input("Password", true).then(
                    move |d: &mut SettingsDialog, a| {
                        if a.button != Some(1) {
                            return;
                        }
                        if a.text != pw {
                            d.dialogs.push(Dialog::new("NSFW password", "The two didn't match, so the password wasn't changed."));
                            return;
                        }
                        d.save_password(store::hash_password(&pw));
                    }));
            }));
        });
    }

    /// saves it all; false when it can't (a message says why)
    fn save(&mut self) -> bool {
        // (quotes that don't match were saved, and no VR game started any more, #996)
        if let Err(e) = runners::parse_vr_options(&self.vr_options) {
            self.dialogs.push(Dialog::new("VR launch options", format!("{}.", e.0.replace(" in Settings", "")))
                .info("Nothing was saved yet. Put the missing quote right under VR (WiVRn), then save again."));
            return false;
        }
        let root = if self.prefix_root.trim().is_empty() { store::default_prefix_root() } else { self.prefix_root.trim().to_string() };
        let now = store::settings();
        if root != now.prefix_root {
            // (only new prefixes go there: the games that have one in the old folder keep it)
            if let Err(e) = runners::keep_prefixes(&now) {
                self.dialogs.push(Dialog::new("Nothing was saved", format!("The folder for new prefixes can't be changed right now: {e}."))
                    .info("Games without a prefix set in their settings would lose track of theirs, and of the saves in it."));
                return false;
            }
        }
        // (its own folder isn't written down: it's wherever Vessel's is)
        let saves_dir = Some(self.saves_dir.trim()).filter(|d| util::expanduser(d) != crate::saves::default_root()).unwrap_or("").to_string();
        let mut changes: Vec<(&str, Value)> = vec![];
        if self.proton != self.proton_open {
            changes.push(("proton", self.proton.clone().into()));
        }
        // (as Proton: only when it was picked here. The one chosen, on a drive that is away just now,
        // was replaced by the first one found with any other change)
        if self.wine != self.wine_open {
            changes.push(("wine", self.wine.clone().into()));
        }
        changes.extend([
            ("nsfw_hidden", self.hide_nsfw.into()),
            ("nsfw_key", Value::String(if self.nsfw_key.is_empty() { "Ctrl+Shift+N".into() } else { self.nsfw_key.clone() })),
            ("look", self.look.clone().into()),
            ("round_follow", self.round_follow.into()),
            ("roundness", Value::from(self.roundness.round() as i64)),
            ("theme", self.theme.clone().into()),
            ("accent", self.accent.clone().into()),
            ("size", self.size.clone().into()),
            ("windows_runner", self.win_runner.clone().into()),
            ("auto_ge", self.auto_ge.into()),
            ("auto_dw", self.auto_dw.into()),
            ("prefix_root", Value::String(root)),
            ("use_umu", self.use_umu.into()),
            ("show_nsfw", self.show_nsfw.into()),
            ("vr_options", self.vr_options.trim().to_string().into()),
            ("start_wivrn", self.start_wivrn.into()),
            ("wayland", self.wayland.clone().into()),
            ("exe_opener", self.exe_opener.into()),
            ("close_to_tray", self.close_to_tray.into()),
            ("blur_nsfw", self.blur_nsfw.into()),
            ("look_up", self.look_up.into()),
            ("save_backups", self.save_backups.into()),
            ("saves_dir", Value::String(saves_dir)),
            ("sgdb_key", self.sgdb.trim().to_string().into()),
            ("games_root", Value::String(if self.games_root.trim().is_empty() { store::default_games_root() } else { self.games_root.trim().into() })),
        ]);
        if let Err(e) = store::save_settings(&changes) {
            self.dialogs.push(Dialog::new("Your settings weren't saved", format!("{}.", util::cap_first(&e)))
                .info("What you changed is still here.")
                .buttons(&[("Close", Kind::Normal), ("Try again", Kind::Primary)], Some(1))
                .then(|d: &mut SettingsDialog, a| {
                    if a.button == Some(1) && d.save() {
                        d.saved = true;
                    }
                }));
            return false;
        }
        // (turned on: it's looked for now, not in six hours)
        if self.auto_dw && !now.auto_dw {
            net::look_now();
        }
        // (on already but another app opens them: asked for again by saving it. Off already but still there:
        // turning it off didn't work the last time, and Try again passed it over (#1277))
        let was_on = self.s.exe_opener;
        self.s = store::settings();
        self.proton_open = self.proton.clone();
        self.wine_open = self.wine.clone();
        if self.exe_opener != was_on || (if self.exe_opener { shortcuts::opener_works().is_err() } else { shortcuts::opener_left() }) {
            let done = shortcuts::register_opener(self.exe_opener);
            self.opener_note = done.clone().err().unwrap_or_default();
            self.opener_stays = !self.exe_opener && done.is_err();
            if let Err(e) = done {
                let what = if self.exe_opener { "but .exe files don't open with Vessel" } else { "but Vessel may still open .exe files" };
                self.dialogs.push(Dialog::new("Not all of it worked", format!("Your settings are saved, {what}: {e}."))
                    .buttons(&[("Leave it", Kind::Normal), ("Try again", Kind::Primary)], Some(1))
                    .then(|d: &mut SettingsDialog, a| {
                        if a.button == Some(0) || (a.button == Some(1) && d.save()) {
                            d.saved = true;
                        }
                    }));
                return false;
            }
        }
        true
    }

    /// which Proton a game without a version of its own starts with next, where it is from, and the one before it
    /// (to go back to when a new one breaks a game)
    fn next_proton(&self) -> String {
        let list: Vec<&(String, String)> = self.protons.iter().filter(|(_, p)| !p.is_empty() && runners::newest_name(p).is_none()).collect();
        let dw = self.proton == runners::NEWEST_DW;
        let kind = if dw { "dwproton" } else { "ge-proton" };
        let of_kind = |n: &str| n.to_lowercase().starts_with(kind);
        let Some(at) = (if dw { list.iter().position(|(n, _)| of_kind(n)) } else if self.proton.is_empty() { (!list.is_empty()).then_some(0) }
                        else { list.iter().position(|(_, p)| *p == self.proton) }) else {
            return String::new();
        };
        let (name, path) = list[at];
        let from = shortcuts::display_path(&util::dirname(path));
        let mut said = format!("The next start uses {name}, from {from}.");
        // (only the newest moves on by itself)
        if dw || self.proton.is_empty() {
            if let Some((before, _)) = list.get(at + 1).filter(|(n, _)| of_kind(n)) {
                said += &format!(" The one before it, {before}, is still here: pick it to go back. Games with a version of their own keep theirs.");
            }
        } else {
            said += " It stays this one when newer ones are installed.";
        }
        said
    }

    /// draws it: Some(true) once saved, Some(false) when cancelled
    pub fn show(&mut self, ctx: &egui::Context, t: &Theme) -> Option<bool> {
        self.poll_jobs();
        poll_pick(self, |d| &mut d.pick);
        if self.capturing {
            let got = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = got {
                if key != Key::Escape {
                    self.nsfw_key = shortcut_text(m, key);
                }
                self.capturing = false;
            }
        }
        let mut out = None;
        // (a list open here: Escape is its own, the window stays)
        let listed = egui::Popup::is_any_open(ctx);
        let size = ctx.content_rect().size();
        // (Monolith's look: as wide as its font needs for the longest line here, so the panels stay
        // one width)
        let w = if t.shell {
            let line = ctx.fonts_mut(|f| f.layout_no_wrap("Start the WiVRn server before a VR game if it isn't running".into(), super::body(13.5), t.text)).size().x;
            (line + 346.0).clamp(720.0, 900.0)
        } else {
            680.0
        };
        let w = w.min(size.x - 30.0);
        let h = 680f32.min(size.y - 30.0);
        let busy = !self.dialogs.is_empty() || self.pick.is_some() || self.capturing;
        egui::Modal::new(Id::unique("settings-dialog"))
            .frame(super::float_frame(t, ctx, panel_frame(t).fill(t.bg).inner_margin(egui::Margin { left: 18, right: 18, top: 16, bottom: 14 })))
            .show(ctx, |ui| {
                ui.set_width(w - 36.0);
                ui.set_height(h - 30.0);
                super::label(ui, "Vessel settings", super::bold(18.0), t.text);
                let body_h = ui.available_height() - 44.0;
                let mut sa = egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, false]);
                if self.scroll_to_bottom {
                    sa = sa.vertical_scroll_offset(1e6);
                    self.scroll_to_bottom = false;
                }
                #[cfg(test)]
                if let Some(y) = self.scroll_at.take() {
                    sa = sa.vertical_scroll_offset(y);
                }
                sa.show(ui, |ui| {
                    ui.set_width(ui.available_width() - 10.0);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    self.panels(ui, t);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
                    if Btn::new("Save").primary().min_width(80.0).show(ui, t).clicked() && self.save() {
                        out = Some(true);
                    }
                    if Btn::new("Cancel").min_width(80.0).show(ui, t).clicked() {
                        out = Some(false);
                    }
                });
            });
        show_stack(self, |d| &mut d.dialogs, ctx, t);
        if out.is_none() && !busy && !listed && ctx.input(|i| i.key_pressed(Key::Escape)) {
            out = Some(false);
        }
        if self.restart {
            out = Some(false);
        }
        if std::mem::take(&mut self.saved) {
            out = Some(true);
        }
        out
    }

    fn panels(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ctx = ui.ctx().clone();
        let lw = if ui.available_width() < 470.0 { 0.0 } else { 200.0 };
        let fullw = f32::INFINITY;
        let combo_w = |ui: &egui::Ui| ui.available_width() - 4.0;

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "Appearance");
            // (Monolith is here: its look is followed, or Vessel keeps its own)
            let following = self.monolith && self.look != "own";
            if self.monolith {
                form_row(ui, t, lw, "Look", |ui| {
                    let opts = [("auto", "Follow Monolith".to_string()), ("own", "Vessel's own".to_string())];
                    if let Some(k) = super::segments(ui, t, &opts, if following { "auto" } else { "own" }) {
                        self.look = k;
                    }
                    if following {
                        muted_wrap(ui, t, "The colours, the style and the font are Monolith's, and change when it does.");
                    }
                });
            }
            if !following {
            form_row(ui, t, lw, "Theme", |ui| {
                egui::ComboBox::from_id_salt("theme").selected_text(&self.theme).width(combo_w(ui)).show_ui(ui, |ui| {
                    for (name, cols) in THEMES {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 16.0), egui::Sense::hover());
                            let bg = super::parse_color(cols[0]).unwrap();
                            let border = super::parse_color(cols[3]).unwrap();
                            let acc = super::parse_color(cols[6]).unwrap();
                            ui.painter().rect(rect, t.small(4.0), bg, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
                            ui.painter().circle_filled(egui::pos2(rect.min.x + 19.0, rect.center().y), 4.0, acc);
                            ui.selectable_value(&mut self.theme, name.to_string(), *name);
                        });
                    }
                });
            });
            form_row(ui, t, lw, "Accent", |ui| {
                ui.horizontal(|ui| {
                    let theme = self.preview_theme();
                    let mut c = theme.accent;
                    let text = if self.accent.is_empty() { "Pick…".to_string() } else { format!("Pick…  {}", super::hex(c)) };
                    let r = Btn::new(text).kind(Kind::Primary).min_width(120.0).show(ui, t);
                    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                            self.accent = super::hex(c);
                        }
                    });
                    self.accent_color = c;
                    if Btn::new("Theme's own").show(ui, t).clicked() {
                        self.accent = String::new();
                    }
                });
            });
            }
            form_row(ui, t, lw, "Roundness", |ui| {
                let follows = self.shell_round.is_some() && self.round_follow;
                if let Some(shell) = &self.shell_round {
                    let opts = [("follow", "Follow Monolith".to_string()), ("own", "Vessel's own".to_string())];
                    if let Some(k) = super::segments(ui, t, &opts, if follows { "follow" } else { "own" }) {
                        self.round_follow = k == "follow";
                    }
                    if follows {
                        let now = if shell.radius < 0.5 { format!("Now: square, as Monolith's {} style", shell.style) }
                                  else { format!("Now: Monolith's Roundness {} in its {} style", shell.setting, shell.style) };
                        muted_wrap(ui, t, &now);
                    }
                }
                if !follows {
                    let max = super::shell::ROUND_MAX;
                    let v = self.roundness;
                    let said = if v < 0.5 { "Square".to_string() } else if v > max - 0.5 { "Fully round".to_string() }
                               else if (v - super::shell::ROUND_OWN).abs() < 0.5 { "Vessel's usual".to_string() } else { format!("{v:.0}") };
                    super::slide(ui, t, Id::unique("vessel-roundness"), "Roundness", &mut self.roundness, max, &said);
                }
            });
            form_row(ui, t, lw, "Grid covers", |ui| {
                let label = |k: &str| { let mut c = k.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
                egui::ComboBox::from_id_salt("size").selected_text(label(&self.size)).width(combo_w(ui)).show_ui(ui, |ui| {
                    for (k, _) in SIZES {
                        ui.selectable_value(&mut self.size, k.to_string(), label(k));
                    }
                });
            });
            form_row(ui, t, lw, "", |ui| {
                let tip = format!("The X hides Vessel to the system tray (click its icon there to open it again, or right-click → Quit). {}",
                                  if self.tray_ok { "" } else { "No system tray was found, so the X quits for now." });
                check(ui, t, &mut self.close_to_tray, "Closing the window keeps Vessel running in the tray", true).on_hover_text(tip);
            });
        });

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "Running Windows programs");
            form_row(ui, t, lw, "New .exe files use", |ui| {
                egui::ComboBox::from_id_salt("winrunner").selected_text(runners::runner_name(&self.win_runner)).width(combo_w(ui))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.win_runner, "proton".into(), "Proton");
                        ui.selectable_value(&mut self.win_runner, "wine".into(), "Wine");
                    });
            });
            form_row(ui, t, lw, "Default Proton", |ui| {
                let cur = self.protons.iter().find(|(_, p)| *p == self.proton).map(|(n, _)| n.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("proton").selected_text(cur).width(combo_w(ui)).show_ui(ui, |ui| {
                    for (n, p) in &self.protons {
                        ui.selectable_value(&mut self.proton, p.clone(), n);
                    }
                });
                let next = self.next_proton();
                if !next.is_empty() {
                    muted_wrap(ui, t, &next);
                }
            });
            form_row(ui, t, lw, "", |ui| {
                super::flow(ui, t, |ui| {
                    let idle = self.proton_job.is_none();
                    for src in PROTON_SOURCES {
                        let mut b = Btn::new(format!("Get the newest {}", src.label)).enabled(idle);
                        if src.key == "dw" {
                            b = b.tip("DWProton (An Anime Team, built on Proton-CachyOS): fixes for anime games");
                        }
                        if b.show(ui, t).clicked() {
                            self.proton_note = "Looking for the newest release…".into();
                            let key = src.key.to_string();
                            let k2 = key.clone();
                            self.proton_job = Some((key, self.proton.clone(), Job::start(&ctx, move |report| net::install_proton(&k2, report))));
                        }
                    }
                    if let Some((_, _, job)) = &self.proton_job {
                        let frac = match &job.last {
                            Some(Progress::Unpack(_)) => None,
                            _ => job.fraction(),
                        };
                        progress(ui, t, frac, ui.available_width().max(40.0));
                    }
                });
                muted_wrap(ui, t, &self.proton_note);
            });
            form_row(ui, t, lw, "", |ui| {
                check(ui, t, &mut self.auto_ge, "Get new GE-Proton releases by themselves", true).on_hover_text(
                    "Vessel looks a little after it starts and every 6 hours while it runs (in the tray too), and installs \
                     each GE-Proton newer than yours, the oldest first (up to 5 at a time, the rest at the next look). Games set to \"Newest GE-Proton\" use it right away. \
                     Only once a GE-Proton is installed.");
            });
            form_row(ui, t, lw, "", |ui| {
                check(ui, t, &mut self.auto_dw, "Get new DWProton releases by themselves", true).on_hover_text(
                    "Vessel looks when you save this, a little after it starts and every 6 hours while it runs (in the tray too), and installs \
                     the newest DWProton when you don't have it (about 340 MB to download, 1.4 GB on the disk). Older ones stay until you delete them. \
                     Pick \"Newest DWProton\" as the default above, or as a game's version, to always use the newest one.");
            });
            form_row(ui, t, lw, "Default Wine", |ui| {
                let cur = self.wines.iter().find(|(_, p)| *p == self.wine).map(|(n, _)| n.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("wine").selected_text(cur).width(combo_w(ui)).show_ui(ui, |ui| {
                    for (n, p) in &self.wines {
                        ui.selectable_value(&mut self.wine, p.clone(), n);
                    }
                });
            });
            let mut browse = false;
            form_row(ui, t, lw, "New prefixes go in", |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    browse = Btn::new("Browse…").show(ui, t).clicked();
                    ui.add(field(&mut self.prefix_root, "").desired_width(ui.available_width()));
                });
            });
            if browse {
                let start = util::expanduser(&self.prefix_root);
                self.pick = Some(Pick::start(PickOpts::folder("New prefixes go in", &start), &ctx, |d: &mut SettingsDialog, p| d.prefix_root = p));
            }
            form_row(ui, t, lw, "Proton games as Wayland windows", |ui| {
                let opts = [("auto", "Automatic (on niri only)"), ("on", "Always"), ("off", "Never")];
                let cur = opts.iter().find(|(k, _)| *k == self.wayland).map(|(_, v)| *v).unwrap_or(opts[0].1);
                egui::ComboBox::from_id_salt("wayland").selected_text(cur).width(combo_w(ui)).show_ui(ui, |ui| {
                    for (k, v) in opts {
                        ui.selectable_value(&mut self.wayland, k.to_string(), v);
                    }
                }).response.on_hover_text(
                    "GE-Proton's Wayland mode (PROTON_ENABLE_WAYLAND=1), not for VR games. On niri X11 windows can vanish \
                     on a monitor above or left of the main one, so Automatic uses it there. Elsewhere X11 is better: a \
                     Wayland window can only be resized when the program allows it. For one game, put \
                     PROTON_ENABLE_WAYLAND=0 or 1 in its Environment.");
            });
            form_row(ui, t, lw, "", |ui| {
                check(ui, t, &mut self.exe_opener, "Open .exe files with Vessel (double-click one to run it)", true).on_hover_text(
                    "Vessel becomes the app for Windows programs: opening one from your file manager shows a small window \
                     to run it with Proton or Wine, and add it to the library if you like.");
                if !self.exe_opener && !self.s.exe_opener && self.opener_stays {
                    muted_wrap(ui, t, "It's off, but Vessel is still set to open them. Save to try again.");
                }
                if self.exe_opener && !self.opener_note.is_empty() {
                    muted_wrap(ui, t, &format!("Not working right now: {}. Save to set it up again.", self.opener_note));
                }
                let umu = format!("Use umu-launcher for Proton{}", if self.has_umu { "" } else { " (not installed)" });
                check(ui, t, &mut self.use_umu, &umu, true).on_hover_text(
                    "umu runs Proton inside Steam's runtime, like Steam does. Without it, Proton runs directly, which works \
                     for most games. Games that ship Steam's DLL (steam_api.dll) always run directly, so they can reach the \
                     Steam client.");
                super::flow(ui, t, |ui| {
                    muted(ui, t, &self.wt_note);
                    if self.winetricks.is_none() && Btn::new("Download winetricks").enabled(self.wt_job.is_none()).show(ui, t).clicked() {
                        self.wt_note = "Downloading winetricks…".into();
                        self.wt_job = Some(Job::start(&ctx, |_| net::install_winetricks()));
                    }
                });
            });
        });

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "Game pages and saves");
            form_row(ui, t, lw, "", |ui| {
                check(ui, t, &mut self.look_up, "Look a game up on Steam when you open its page", true).on_hover_text(
                    "For its description, screenshots and playing time. That sends the game's name to Steam's shop. NSFW entries \
                     and apps are never looked up unless you click for it.");
                check(ui, t, &mut self.save_backups, "Back up a game's saves each time you've played it", true).on_hover_text(
                    format!("Copies of the last {} times are kept, and every one you make yourself. They're on the game's page, where \
                     one can be put back. Turn it off for one game there.", crate::saves::KEEP));
            });
            let mut browse = false;
            form_row(ui, t, lw, "Backups go in", |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    browse = Btn::new("Browse…").show(ui, t).clicked();
                    ui.add(field(&mut self.saves_dir, "").desired_width(ui.available_width()));
                });
            });
            form_row(ui, t, lw, "", |ui| {
                muted_wrap(ui, t, "A folder that's synced to another PC has your saves there too.");
            });
            if browse {
                let start = util::expanduser(&self.saves_dir);
                self.pick = Some(Pick::start(PickOpts::folder("Backups go in", &start), &ctx, |d: &mut SettingsDialog, p| d.saves_dir = p));
            }
        });

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "Content");
            form_row(ui, t, lw, "", |ui| {
                check(ui, t, &mut self.show_nsfw, "Show NSFW entries in Library and Favourites too", true);
                check(ui, t, &mut self.blur_nsfw, "Blur NSFW covers (point at one to see it)", true);
                check(ui, t, &mut self.hide_nsfw, "Hide the NSFW tab: only a key combination shows it", true);
            });
            form_row(ui, t, lw, "NSFW tab key", |ui| {
                super::flow(ui, t, |ui| {
                    let text = if self.capturing { "Press the keys…".to_string() } else { self.nsfw_key.clone() };
                    if Btn::new(text).min_width(160.0).tip("Shows (or hides again) the NSFW tab. Without “Hide the NSFW tab”, it jumps to it")
                        .show(ui, t).clicked() {
                        self.capturing = true;
                    }
                    if Btn::new("Reset").show(ui, t).clicked() {
                        self.nsfw_key = "Ctrl+Shift+N".into();
                        self.capturing = false;
                    }
                });
            });
            form_row(ui, t, lw, "NSFW password", |ui| {
                super::flow(ui, t, |ui| {
                    let on = store::settings().has_password();
                    muted(ui, t, if on { "On: the NSFW tab asks for it" } else { "Off" });
                    if Btn::new(if on { "Change…" } else { "Set a password…" }).show(ui, t).clicked() {
                        self.set_password();
                    }
                    if on && Btn::new("Remove").show(ui, t).clicked() {
                        self.ask_old_password(|d| d.save_password(Value::Object(Default::default())));
                    }
                });
            });
            let mut browse = false;
            form_row(ui, t, lw, "Dropped games go in", |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    browse = Btn::new("Browse…").show(ui, t).clicked();
                    ui.add(field(&mut self.games_root, "").desired_width(ui.available_width()));
                });
            });
            if browse {
                let start = util::expanduser(&self.games_root);
                self.pick = Some(Pick::start(PickOpts::folder("Dropped games go in", &start), &ctx, |d: &mut SettingsDialog, p| d.games_root = p));
            }
        });

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "VR (WiVRn)");
            form_row(ui, t, lw, "VR launch options", |ui| {
                ui.add(field(&mut self.vr_options, "Optional, e.g. PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=1 %command%").desired_width(fullw))
                    .on_hover_text("Added to the launch options of every game marked VR (Steam syntax)");
            });
            form_row(ui, t, lw, "", |ui| {
                let ok = self.has_wivrn || self.s.start_wivrn;
                check(ui, t, &mut self.start_wivrn, "Start the WiVRn server before a VR game if it isn't running", ok);
                muted_wrap(ui, t, &self.vr_note);
            });
        });

        panel_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            h2(ui, t, "Covers");
            form_row(ui, t, lw, "SteamGridDB key", |ui| {
                ui.add(field(&mut self.sgdb, "Optional").password(true).desired_width(fullw));
            });
            form_row(ui, t, lw, "", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    muted(ui, t, "For covers of games that aren't on Steam. Get a free key at ");
                    if ui.link("steamgriddb.com").clicked() {
                        runners::open_path("https://www.steamgriddb.com/profile/preferences/api");
                    }
                    muted(ui, t, " (Preferences → API).");
                });
            });
        });

        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = if self.update_ready {
                    "Restart Vessel".to_string()
                } else if let Some(i) = self.update_info.as_ref().filter(|i| i.newer && !i.url.is_empty() && crate::appimage().is_some()) {
                    format!("Update to {}", i.version)
                } else {
                    "Check for updates".to_string()
                };
                let idle = self.check_job.is_none() && self.update_job.is_none();
                if Btn::new(text).enabled(idle).show(ui, t).clicked() {
                    self.check_updates(&ctx);
                }
                muted_wrap(ui, t, &format!("Vessel {VERSION} · library in {}", store::conf_dir()));
            });
        });
        if let Some(job) = &self.update_job {
            progress(ui, t, job.fraction(), ui.available_width());
        }
        if !self.update_note.is_empty() {
            ui.horizontal_wrapped(|ui| {
                muted(ui, t, &self.update_note);
                if let Some(i) = &self.update_info {
                    if i.newer && ui.link("release page").clicked() {
                        runners::open_path(&i.page);
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{join, scratch};

    #[test]
    fn vr_options_with_a_quote_left_open_are_not_saved() {
        let _h = scratch::home();
        let mut d = SettingsDialog::new();
        d.vr_options = "A='1 %command%".into();
        assert!(!d.save() && d.dialogs.len() == 1 && d.dialogs[0].text.starts_with("The VR launch options don't parse"));
        assert_eq!(store::settings().vr_options, "");
        d.dialogs.clear();
        d.vr_options = "A='1 2' %command%".into();
        assert!(d.save());
        assert_eq!(store::settings().vr_options, "A='1 2' %command%");
    }

    #[test]
    fn a_download_leaves_the_other_choices() {
        let _h = scratch::home();
        let dir = runners::proton_install_dir();
        let nine = scratch::proton(&join(&dir, "GE-Proton11-9"));
        let wine = |n: &str| scratch::script(&util::joins(&[&store::runners_dir(), "wine", n, "bin", "wine"]), "exit 0");
        let (_w9, w8) = (wine("wine-9"), wine("wine-8"));
        let mut d = SettingsDialog::new();
        assert_eq!(d.proton, "");
        // picked, not saved yet; a DWProton arrives
        d.wine = w8.clone();
        d.proton = nine.clone();
        let dw = scratch::proton(&join(&dir, "dwproton-11.0-1"));
        d.got_proton("dw", &nine, "dwproton-11.0-1");
        assert_eq!((&d.wine, &d.proton), (&w8, &nine));
        assert!(d.protons.iter().any(|(_, p)| *p == dw));
        // a GE-Proton, with another one picked while it downloaded: that stays too
        d.got_proton("ge", "", "GE-Proton11-10");
        assert_eq!((&d.wine, &d.proton), (&w8, &nine));
        assert!(!d.proton_note.contains("now the default"));
        // asked for with this one picked: the new one is the default
        d.got_proton("ge", &nine, "GE-Proton11-10");
        assert_eq!((d.wine.as_str(), d.proton.as_str()), (w8.as_str(), ""));
        assert!(d.save());
        assert_eq!(store::settings().wine, w8);
    }

    #[test]
    fn settings_that_cannot_be_saved_stay_in_the_window() {
        use std::os::unix::fs::PermissionsExt;
        let h = scratch::home();
        let games = join(&h.dir, "Elsewhere");
        store::save_settings(&[("view", "list".into())]).unwrap();
        let mut d = SettingsDialog::new();
        d.games_root = games.clone();
        d.exe_opener = true;
        let mode = |m| std::fs::set_permissions(store::conf_dir(), std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o500);
        assert!(!d.save());
        mode(0o700);
        // nothing was done, and what was typed is still there
        assert!(!util::lexists(&shortcuts::opener()) && store::settings().games_root != games);
        assert_eq!((d.games_root.as_str(), d.dialogs.len(), d.saved), (games.as_str(), 1, false));
        // Try again
        let q = d.dialogs.pop().unwrap();
        q.answer(&mut d, 1, false, 0);
        assert!(d.saved && d.dialogs.is_empty() && store::settings().games_root == games && shortcuts::opener_works().is_ok());
        // a password that wasn't saved is said
        mode(0o500);
        d.save_password(store::hash_password("x"));
        mode(0o700);
        assert!(d.dialogs.pop().unwrap().text.contains("still as it was") && !store::settings().has_password());
    }

    #[test]
    fn an_opener_that_fails_can_be_tried_again() {
        let _h = scratch::home();
        // (something in the way of the list of what opens what)
        let list = join(&util::config_home(), "mimeapps.list");
        std::fs::create_dir(&list).unwrap();
        let mut d = SettingsDialog::new();
        d.exe_opener = true;
        assert!(!d.save() && store::settings().exe_opener);
        assert!(d.dialogs[0].text.contains("don't open with Vessel") && !d.opener_note.is_empty());
        let q = d.dialogs.pop().unwrap();
        q.answer(&mut d, 1, false, 0);
        assert!(!d.saved && d.dialogs.len() == 1, "still in the way");
        // opened again later: it says so, and saving with it on as before sets it up
        let mut d = SettingsDialog::new();
        assert!(d.exe_opener && !d.opener_note.is_empty());
        std::fs::remove_dir(&list).unwrap();
        assert!(d.save() && d.opener_note.is_empty() && shortcuts::opener_works().is_ok());
    }

    /// turned off with something in the way, and Try again once it's gone (#1277)
    #[test]
    fn an_opener_that_stays_can_be_turned_off_again() {
        let _h = scratch::home();
        shortcuts::register_opener(true).unwrap();
        store::save_settings(&[("exe_opener", true.into())]).unwrap();
        let list = join(&util::config_home(), "mimeapps.list");
        let was = std::fs::read(&list).unwrap();
        std::fs::remove_file(&list).unwrap();
        std::fs::create_dir(&list).unwrap();
        let mut d = SettingsDialog::new();
        d.exe_opener = false;
        assert!(!d.save() && !store::settings().exe_opener && d.dialogs[0].text.contains("may still open"));
        std::fs::remove_dir(&list).unwrap();
        std::fs::write(&list, was).unwrap();
        assert!(SettingsDialog::new().opener_stays && shortcuts::opener_works().is_ok());
        let q = d.dialogs.pop().unwrap();
        q.answer(&mut d, 1, false, 0);
        assert!(d.saved && d.dialogs.is_empty() && !d.opener_stays && !shortcuts::opener_left() && shortcuts::opener_works().is_err());
        assert!(!SettingsDialog::new().opener_stays && d.save());
    }

    #[test]
    fn the_newest_dwproton_as_the_default() {
        let _h = scratch::home();
        let dir = runners::proton_install_dir();
        scratch::proton(&join(&dir, "dwproton-11.0-9"));
        // (without a GE-Proton: it's offered, not picked by itself)
        assert!(SettingsDialog::new().proton.ends_with("dwproton-11.0-9"));
        scratch::proton(&join(&dir, "GE-Proton11-9"));
        let mut d = SettingsDialog::new();
        assert_eq!((d.proton.as_str(), d.protons[1].0.as_str()), ("", "Newest DWProton (now dwproton-11.0-9)"));
        d.proton = runners::NEWEST_DW.into();
        scratch::proton(&join(&dir, "dwproton-11.0-10"));
        d.got_proton("dw", runners::NEWEST_DW, "dwproton-11.0-10");
        assert!(d.proton == runners::NEWEST_DW && d.proton_note.contains("now the default"));
        let said = d.next_proton();
        assert!(said.starts_with("The next start uses dwproton-11.0-10,") && said.contains("before it, dwproton-11.0-9,"), "{said}");
        assert!(!d.auto_dw);
        d.auto_dw = true;
        assert!(d.save());
        let s = store::settings();
        assert!(s.auto_dw && s.proton == runners::NEWEST_DW && SettingsDialog::new().proton == runners::NEWEST_DW);
    }

    #[test]
    fn the_next_proton_is_named() {
        let _h = scratch::home();
        let dir = runners::proton_install_dir();
        assert_eq!(SettingsDialog::new().next_proton(), "");
        let nine = scratch::proton(&join(&dir, "GE-Proton11-9"));
        assert!(!SettingsDialog::new().next_proton().contains("before it"));
        // a game that has its own, and a new release that installs itself
        let e = store::Entry { id: "a".into(), runner: "proton".into(), version: nine.clone(), ..store::Entry::new() };
        scratch::proton(&join(&dir, "GE-Proton11-10"));
        let mut d = SettingsDialog::new();
        let said = d.next_proton();
        assert!(said.starts_with("The next start uses GE-Proton11-10, from ~/.local/share/vessel/runners/proton.") && said.contains("before it, GE-Proton11-9,"), "{said}");
        assert_eq!(runners::runner_path(&e, &store::settings()), nine);
        d.proton = nine;
        assert!(d.next_proton().starts_with("The next start uses GE-Proton11-9,") && d.next_proton().contains("stays this one"));
    }
}
