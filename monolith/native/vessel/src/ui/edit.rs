//! Adding or editing a game or app.

use super::covers::CoverSearch;
use super::dialogs::{Dialog, Pick, PickOpts, IMAGE_EXTS, poll_pick, show_stack};
use super::pics::Still;
use super::{Btn, Theme, check, field, form_row, segments};
use crate::files;
use crate::imaging::{self, Overlay};
use crate::runners::{self, ANTICHEATS, is_windows};
use crate::shortcuts;
use crate::store::{self, Entry, Settings};
use crate::util::{self, dirname, isfile, join};
use egui::{Id, Key, Rect, vec2};
use image::RgbaImage;
use std::collections::HashMap;

pub const KINDS: &[(&str, &str)] = &[("game", "Games"), ("app", "Apps")];
const RUNNERS: &[(&str, &str)] = &[("native", "Native"), ("proton", "Proton"), ("wine", "Wine")];

/// where the icon shown (`icon_img`) was taken from. (Only what it is: the picture is kept, and saved as
/// it was read then, #936)
#[derive(Debug, PartialEq)]
enum IconSrc {
    Exe,
    File,
}

pub struct EditDialog {
    s: Settings,
    pub new: bool,
    start_dir: String,
    pub e: Entry,
    name: String,
    exe: String,
    args: String,
    prefix: String,
    cwd: String,
    wrapper: String,
    env: String,
    kind: String,
    runner: String,
    version: String,
    versions: Vec<(String, String)>,
    /// the version picked here for each runner, kept while another one is looked at
    picks: HashMap<String, String>,
    /// the program what follows was found out for (its path written out)
    found_for: String,
    /// the name Vessel gave it, while that's still its name
    own_name: Option<String>,
    /// Proton, Wine or Native was clicked (or is how the entry is set up): that stays with another program
    own_runner: Option<String>,
    /// the icon came with the program, so it changes with it
    auto_icon: bool,
    /// VR game, EasyAntiCheat, BattlEye: set by hand, so not looked up again for another program
    by_hand: [bool; 3],
    mangohud: bool,
    gamemode: bool,
    favorite: bool,
    nsfw: bool,
    vr: bool,
    hidden: bool,
    eac: bool,
    battleye: bool,
    desktop: bool,
    has_gamemode: bool,
    has_mangohud: bool,
    anticheat_tips: Vec<String>,
    cover_data: Option<Vec<u8>>,
    cover_cleared: bool,
    icon_src: Option<IconSrc>,
    icon_cleared: bool,
    cover_img: Option<RgbaImage>,
    icon_img: Option<RgbaImage>,
    cover_still: Option<Still>,
    icon_still: Option<Still>,
    preview_for: String,
    dirty: bool,
    exe_had_focus: bool,
    pick: Option<Pick<EditDialog>>,
    dialogs: Vec<Dialog<EditDialog>>,
    covers: Option<CoverSearch>,
    focus_name: bool,
    /// how many more are waiting to be added after this one
    pub waiting: usize,
    /// "Skip the others" was clicked
    pub skip_rest: bool,
    /// it was saved, but this didn't work
    pub trouble: Vec<String>,
}

impl EditDialog {
    /// `entry`: the one to edit; else a new one of `kind`, for `exe`, with `preset` changes
    pub fn new(entry: Option<Entry>, kind: &str, exe: &str, preset: Option<&dyn Fn(&mut Entry)>, start_dir: &str) -> Self {
        let s = store::settings();
        let new = entry.is_none();
        let mut e = entry.unwrap_or_else(Entry::new);
        let mut preset_vr = false;
        let mut preset_ac = false;
        let mut own_name = None;
        if new {
            e.id = util::new_id();
            e.kind = kind.to_string();
            e.added = util::now_secs();
            if !exe.is_empty() {
                e.exe = exe.to_string();
                e.name = util::guess_name(exe);
                own_name = Some(e.name.clone());
                e.runner = if is_windows(exe) { s.windows_runner.clone() } else { "native".into() };
            }
            if let Some(p) = preset {
                let before = (e.vr, e.eac, e.battleye);
                p(&mut e);
                preset_vr = e.vr != before.0;
                preset_ac = (e.eac, e.battleye) != (before.1, before.2);
                own_name = own_name.filter(|n| *n == e.name);
            }
            if isfile(&e.exe) && !preset_vr {
                e.vr = runners::looks_vr(&e.exe);
            }
            if isfile(&e.exe) && is_windows(&e.exe) && !preset_ac {
                let (eac, be) = runners::looks_anticheat(&e.exe);
                e.eac = eac;
                e.battleye = be;
            }
        }
        let anticheat_tips = ANTICHEATS.iter().map(|ac| {
            let have = runners::anticheat_runtime(ac);
            format!("Loads Steam's Proton {} Runtime, for games whose {} supports Linux (Proton/Wine only). {}", ac.label,
                    ac.label, if have.is_empty() {
                        format!("Not installed yet: get it free from Steam (steam://install/{})", ac.appid)
                    } else {
                        format!("Found: {have}")
                    })
        }).collect();
        let mut d = EditDialog {
            new,
            start_dir: start_dir.to_string(),
            name: e.name.clone(),
            exe: e.exe.clone(),
            args: e.args.clone(),
            prefix: e.prefix.clone(),
            cwd: e.cwd.clone(),
            wrapper: e.wrapper.clone(),
            env: e.env.clone(),
            kind: e.kind.clone(),
            runner: String::new(),
            version: String::new(),
            versions: vec![],
            picks: HashMap::from([(e.runner.clone(), e.version.clone())]),
            found_for: runners::program_path(&e.exe),
            own_name,
            own_runner: (!new && is_windows(&e.exe)).then(|| e.runner.clone()),
            auto_icon: e.icon.is_empty(),
            by_hand: [preset_vr, preset_ac, preset_ac],
            mangohud: e.mangohud,
            gamemode: e.gamemode,
            favorite: e.favorite,
            nsfw: e.nsfw,
            vr: e.vr,
            hidden: e.hidden,
            eac: e.eac,
            battleye: e.battleye,
            desktop: !new && shortcuts::has_shortcut(&e, true),
            has_gamemode: runners::which("gamemoderun").is_some(),
            has_mangohud: runners::which("mangohud").is_some(),
            anticheat_tips,
            cover_data: None,
            cover_cleared: false,
            icon_src: None,
            icon_cleared: false,
            cover_img: None,
            icon_img: None,
            cover_still: None,
            icon_still: None,
            preview_for: String::new(),
            dirty: true,
            exe_had_focus: false,
            pick: None,
            dialogs: vec![],
            covers: None,
            focus_name: new,
            waiting: 0,
            skip_rest: false,
            trouble: vec![],
            s,
            e,
        };
        d.cover_img = if d.e.cover.is_empty() { None } else { imaging::load(&join(&store::covers_dir(), &d.e.cover)) };
        d.icon_img = if d.e.icon.is_empty() { None } else { imaging::load(&join(&store::icons_dir(), &d.e.icon)) };
        let runner = d.e.runner.clone();
        d.set_runner(&runner);
        d
    }

    /// the covers picker opened without searching (for the offscreen pictures)
    #[cfg(test)]
    pub fn open_covers(&mut self, ctx: &egui::Context) {
        self.covers = Some(CoverSearch::new(ctx, ""));
    }

    pub fn title(&self) -> String {
        if self.new {
            if self.e.kind == "game" { "Add a game".into() } else { "Add an app".into() }
        } else {
            format!("Edit {}", self.e.name)
        }
    }

    fn set_runner(&mut self, runner: &str) {
        // (what's picked for the one it leaves is there again when it comes back)
        if !self.runner.is_empty() {
            self.picks.insert(self.runner.clone(), self.version.clone());
        }
        self.runner = runner.to_string();
        self.versions.clear();
        let vs = match runner {
            "proton" => {
                let d = runners::default_proton(&self.s);
                let dname = if d.is_empty() { "none installed".into() } else { runners::proton_label(&util::basename(&d)) };
                self.versions.push((format!("Default ({dname})"), String::new()));
                self.versions.extend(runners::newest_choices());
                runners::proton_versions()
            }
            "wine" => {
                let vs = runners::wine_versions();
                let d = runners::default_wine(&self.s);
                let dname = vs.iter().find(|v| v.path == d).map(|v| v.name.clone()).unwrap_or_else(|| "none installed".into());
                self.versions.push((format!("Default ({dname})"), String::new()));
                vs
            }
            _ => vec![],
        };
        for v in vs {
            self.versions.push((v.name, v.path));
        }
        let cur = self.picks.get(runner).cloned().unwrap_or_default();
        self.version = String::new();
        if !cur.is_empty() && runner != "native" {
            if !self.versions.iter().any(|(_, p)| *p == cur) {
                let name = runners::newest_name(&cur).map_or_else(|| util::basename(&cur), String::from);
                self.versions.push((format!("{name} (missing)"), cur.clone()));
            }
            self.version = cur;
        }
    }

    /// the prefix with nothing in the field: the one it runs in so far if that's there (renaming it must not
    /// take its saves away), else the one its name gets
    fn default_prefix(&self) -> String {
        if !self.new && self.e.prefix.is_empty() && self.e.runner != "native" {
            let so_far = runners::prefix_of(&self.e, &self.s);
            if util::isdir(&so_far) {
                return so_far;
            }
        }
        let mut tmp = self.e.clone();
        tmp.name = if self.name.trim().is_empty() { "game".into() } else { self.name.trim().to_string() };
        tmp.prefix = String::new();
        if self.new {
            tmp.id = String::new();
        }
        runners::prefix_of(&tmp, &self.s)
    }

    /// the program as it's saved: ~ written out, and a file named from the folder Vessel was started in by
    /// its whole path (#994)
    fn program(&self) -> String {
        runners::program_path(&self.exe)
    }

    /// another program was picked or typed: what Vessel found out by itself (its name, what runs it, its icon,
    /// VR, anti-cheat) is looked up again, what was set by hand stays
    fn exe_changed(&mut self) {
        let exe = self.program();
        if exe.is_empty() || exe == self.found_for {
            return;
        }
        self.found_for = exe.clone();
        let file = isfile(&exe);
        let windows = file && is_windows(&exe);
        let name = self.name.trim();
        if file && (name.is_empty() || (self.new && self.own_name.as_deref() == Some(name))) {
            self.name = util::guess_name(&exe);
            self.own_name = Some(self.name.clone());
            self.dirty = true;
        }
        if file {
            // (a Linux program never runs with Proton or Wine, whatever was clicked for a Windows one)
            let want = if windows { self.own_runner.clone().unwrap_or_else(|| self.s.windows_runner.clone()) } else { "native".into() };
            if (want == "native") != (self.runner == "native") {
                self.set_runner(&want);
            }
        }
        if self.auto_icon {
            self.icon_img = if windows { files::exe_icon(&exe).and_then(|d| imaging::decode(&d)) } else { None };
            self.icon_src = self.icon_img.is_some().then_some(IconSrc::Exe);
            self.dirty = true;
        }
        if self.new {
            if !self.by_hand[0] {
                self.vr = file && runners::looks_vr(&exe);
            }
            let (eac, be) = if windows { runners::looks_anticheat(&exe) } else { (false, false) };
            if !self.by_hand[1] {
                self.eac = eac;
            }
            if !self.by_hand[2] {
                self.battleye = be;
            }
        }
    }

    fn update_previews(&mut self, ctx: &egui::Context) {
        let name = if self.name.trim().is_empty() { "?".to_string() } else { self.name.trim().to_string() };
        if !self.dirty && self.preview_for == name {
            return;
        }
        self.dirty = false;
        self.preview_for = name.clone();
        let ppp = ctx.pixels_per_point();
        let (cw, ch) = ((180.0 * ppp) as u32, (270.0 * ppp) as u32);
        let icon = if self.icon_cleared { None } else { self.icon_img.as_ref() };
        let cover = if self.cover_cleared && self.cover_data.is_none() { None } else { self.cover_img.as_ref() };
        let (img, ov) = match cover {
            Some(c) => (imaging::cover(c, cw, ch), Overlay::None),
            None => imaging::placeholder(&name, cw, ch, icon),
        };
        self.cover_still = Some(Still::new(ctx, "edit-cover", &img, ov));
        let s = (40.0 * ppp) as u32;
        let (img, ov) = match icon {
            Some(i) => (imaging::fit(i, s, s, true), Overlay::None),
            None => imaging::placeholder(&name, s, s, None),
        };
        self.icon_still = Some(Still::new(ctx, "edit-icon", &img, ov));
    }

    fn warn(&mut self, title: &str, text: &str) {
        self.dialogs.push(Dialog::new(title, text));
    }

    fn browse_exe(&mut self, ctx: &egui::Context) {
        let start = if isfile(&self.program()) { dirname(&self.program()) } else if !self.start_dir.is_empty() { self.start_dir.clone() } else { util::home() };
        let opts = PickOpts::file("Choose the program", &start)
            .filter("Programs", &["exe", "msi", "bat", "lnk", "AppImage", "appimage", "sh", "x86_64", "x86", "bin", "EXE"]);
        self.pick = Some(Pick::start(opts, ctx, |d: &mut EditDialog, path| {
            d.exe = path;
            d.exe_changed();
        }));
    }

    fn choose_cover(&mut self, ctx: &egui::Context) {
        let opts = PickOpts::file("Choose a cover (portrait works best)", &util::home()).filter("Images", IMAGE_EXTS);
        self.pick = Some(Pick::start(opts, ctx, |d: &mut EditDialog, path| {
            if let Ok(data) = std::fs::read(&path) {
                d.set_cover(data);
            }
        }));
    }

    pub fn set_cover(&mut self, data: Vec<u8>) {
        if let Some(img) = imaging::decode(&data) {
            self.cover_img = Some(img);
            self.cover_data = Some(data);
            self.cover_cleared = false;
            self.dirty = true;
        } else {
            self.warn("Cover", "That file isn't a picture Vessel can read.");
        }
    }

    fn icon_from_exe(&mut self) {
        let exe = self.program();
        match files::exe_icon(&exe).filter(|_| isfile(&exe)).and_then(|d| imaging::decode(&d)) {
            Some(img) => {
                self.icon_img = Some(img);
                self.icon_src = Some(IconSrc::Exe);
                self.icon_cleared = false;
                self.auto_icon = false;
                self.dirty = true;
            }
            None => self.warn("No icon", "This program has no icon to take (only Windows .exe files do)."),
        }
    }

    fn choose_icon(&mut self, ctx: &egui::Context) {
        let opts = PickOpts::file("Choose an icon", &util::home()).filter("Images", IMAGE_EXTS);
        self.pick = Some(Pick::start(opts, ctx, |d: &mut EditDialog, path| d.set_icon_file(&path)));
    }

    /// a picture picked as the icon: read here, once. What's shown is what Save keeps (#936)
    fn set_icon_file(&mut self, path: &str) {
        if let Some(img) = imaging::load(path) {
            self.icon_img = Some(img);
            self.icon_src = Some(IconSrc::File);
            self.icon_cleared = false;
            self.auto_icon = false;
            self.dirty = true;
        }
    }

    /// checks what's typed and saves it; true when saved
    fn save(&mut self) -> bool {
        // (typed, and Save clicked right after: what it is hasn't been looked at yet)
        self.exe_changed();
        let name = self.name.trim().to_string();
        let exe = self.program();
        if name.is_empty() {
            self.warn("Name missing", "Give it a name.");
            return false;
        }
        if exe.is_empty() {
            self.warn("Program missing", "Pick the program to run.");
            return false;
        }
        // (one that was there before may be on a drive that's away: the rest can be changed all the same)
        if self.runner != "native" && !isfile(&exe) && !(exe == util::expanduser(&self.e.exe) && self.runner == self.e.runner) {
            self.warn("Program not found", &format!("{exe} doesn't exist."));
            return false;
        }
        if let Err(ex) = runners::parse_launch_options(&self.args) {
            self.warn("Launch options", &ex.0);
            return false;
        }
        // (quotes that don't match were saved, and the game didn't start, #996)
        if let Err(ex) = runners::parse_wrapper(&self.wrapper) {
            self.warn("Command prefix", &ex.0);
            return false;
        }
        // "Start in": in full like the program, when it's named from the folder Vessel was started in (#994).
        // One typed just now has to be there; one set before may be on a drive that's away (#995)
        let typed = self.cwd.trim();
        let cwd = if typed.is_empty() || typed.starts_with('/') || typed.starts_with('~') { typed.to_string() } else { util::abspath(typed) };
        if !cwd.is_empty() && cwd != self.e.cwd && !util::isdir(&util::expanduser(&cwd)) {
            self.warn("Folder not found", &format!("{cwd} isn't a folder. Pick the folder it starts in, or leave “Start in” empty for the program's own."));
            return false;
        }
        // (on a copy: nothing of it counts until it's in the library)
        let mut e = self.e.clone();
        e.name = name;
        e.exe = exe.clone();
        e.args = self.args.trim().to_string();
        e.runner = self.runner.clone();
        e.vr = self.vr;
        e.kind = self.kind.clone();
        e.version = if self.runner != "native" { self.version.clone() } else { String::new() };
        e.prefix = self.prefix.trim().to_string();
        e.cwd = cwd;
        e.wrapper = self.wrapper.trim().to_string();
        e.env = self.env.trim().to_string();
        e.mangohud = self.mangohud;
        e.gamemode = self.gamemode;
        e.eac = self.eac;
        e.battleye = self.battleye;
        e.favorite = self.favorite;
        e.nsfw = self.nsfw;
        e.hidden = self.hidden;
        // (a command is looked for as starting it does: in the folder it starts in, on the PATH it gets
        // from Environment or the launch options, #997)
        if self.runner == "native" {
            let said = match runners::check_native(&e, &self.s) {
                Ok(()) => None,
                Err(runners::NoCommand::Parse(why)) => Some(("Program", format!("The command doesn't parse: {why}"))),
                Err(runners::NoCommand::Missing(f)) => Some(("Program not found", format!("{exe} isn't a file, and there's no command called {f}."))),
            };
            if let Some((title, text)) = said {
                self.warn(title, &text);
                return false;
            }
        }
        if self.runner != "native" && e.prefix.is_empty() {
            // fixed at creation, so renaming it or changing the prefixes folder later keeps its saves
            e.prefix = self.default_prefix();
        }
        let mut cover_err = None;
        if let Some(data) = &self.cover_data {
            match imaging::save_cover(&e.id, data) {
                Ok(n) => e.cover = n,
                Err(x) => cover_err = Some(x),
            }
        } else if self.cover_cleared {
            e.cover = String::new();
        }
        // (an icon that can't be written: the one it had stays, and it's said once the rest is saved, #937)
        let mut icon_err = None;
        if self.icon_cleared {
            e.icon = String::new();
        } else if let (Some(src), Some(img)) = (&self.icon_src, &self.icon_img) {
            // (the picture that's shown: its file may hold another one by now, #936)
            let made = match src {
                IconSrc::Exe => imaging::save_icon(&e.id, img),
                IconSrc::File => imaging::save_icon(&e.id, &imaging::icon_sized(img)),
            };
            match made {
                Ok(n) => e.icon = n,
                Err(x) => icon_err = Some(x),
            }
        } else if self.new && is_windows(&exe) {
            match imaging::save_exe_icon(&e.id, &exe) {
                Ok(n) => e.icon = n,
                Err(x) => icon_err = Some(x),
            }
        }
        let (old, e) = match store::save_edit(&self.e, &e) {
            Ok(x) => x,
            Err(ex) => {
                // the pictures it has stay, the ones just made for it go
                for (folder, new, old) in [(store::covers_dir(), &e.cover, &self.e.cover), (store::icons_dir(), &e.icon, &self.e.icon)] {
                    if new != old {
                        store::remove_file(&folder, new);
                    }
                }
                self.warn("Couldn't save it", &format!("{}.\n\nNothing was changed.", util::cap_first(&ex)));
                return false;
            }
        };
        self.trouble.extend(shortcuts::pictures_changed(&old, &e));
        if self.desktop != shortcuts::has_shortcut(&e, true) {
            if self.desktop {
                if let Err(x) = shortcuts::make_shortcut(&e, true) {
                    self.trouble.push(format!("Its desktop shortcut couldn't be made: {x}."));
                }
            } else if let Err(x) = shortcuts::remove_shortcut(&e, true) {
                self.trouble.push(format!("Its desktop shortcut is still there: {x}."));
            }
        }
        self.e = e;
        if let Some(x) = cover_err {
            self.trouble.push(format!("Its cover couldn't be saved: {x}."));
        }
        if let Some(x) = icon_err {
            self.trouble.push(format!("Its icon couldn't be saved: {x}."));
        }
        true
    }

    /// draws it: Some(true) once saved, Some(false) when cancelled
    pub fn show(&mut self, ctx: &egui::Context, t: &Theme) -> Option<bool> {
        poll_pick(self, |d| &mut d.pick);
        self.update_previews(ctx);
        let mut out = None;
        // (a list open here: Escape is its own. It closed the window as Cancel too, and what was typed was lost)
        let listed = egui::Popup::is_any_open(ctx);
        let busy = !self.dialogs.is_empty() || self.covers.is_some() || self.pick.is_some();
        let size = ctx.content_rect().size();
        let w = 760f32.min(size.x - 30.0);
        let h = 660f32.min(size.y - 30.0);
        let title = self.title();
        egui::Modal::new(Id::unique("edit-dialog"))
            .frame(super::float_frame(t, ctx, super::panel_frame(t).fill(t.bg).inner_margin(egui::Margin { left: 18, right: 18, top: 16, bottom: 14 })))
            .show(ctx, |ui| {
                ui.set_width(w - 36.0);
                ui.set_height(h - 30.0);
                super::label(ui, &title, super::bold(18.0), t.text);
                ui.add_space(4.0);
                let body_h = ui.available_height() - 44.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    ui.vertical(|ui| {
                        ui.set_width(180.0);
                        self.left_column(ui, t);
                    });
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_width(ui.available_width() - 10.0);
                            self.form(ui, t);
                        });
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
                    if Btn::new(if self.new { "Add" } else { "Save" }).primary().min_width(80.0).show(ui, t).clicked() && self.save() {
                        out = Some(true);
                    }
                    if Btn::new("Cancel").min_width(80.0).show(ui, t).clicked() {
                        out = Some(false);
                    }
                    if self.waiting > 0 {
                        let text = if self.waiting == 1 { "Skip the other one".to_string() } else { format!("Skip the other {}", self.waiting) };
                        if Btn::new(text).tip("They come after this one; this leaves them out").show(ui, t).clicked() {
                            self.skip_rest = true;
                            self.waiting = 0;
                        }
                    }
                });
            });
        if let Some(c) = &mut self.covers {
            match c.show(ctx, t) {
                Some(true) => {
                    let data = c.picked.take();
                    self.covers = None;
                    if let Some(d) = data {
                        self.set_cover(d);
                    }
                }
                Some(false) => self.covers = None,
                None => {}
            }
        }
        show_stack(self, |d| &mut d.dialogs, ctx, t);
        if out.is_none() && !busy && !listed && ctx.input(|i| i.key_pressed(Key::Escape)) {
            out = Some(false);
        }
        out
    }

    fn left_column(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ctx = ui.ctx().clone();
        let (rect, _) = ui.allocate_exact_size(vec2(180.0, 270.0), egui::Sense::hover());
        if let Some(s) = &self.cover_still {
            // (resting on the dialog as the library's covers do on the window)
            t.lift_shadow(ui.painter(), rect, t.corner(12.0, 270.0), 0.25);
            s.paint(ui, rect, t.corner(12.0, 270.0), &self.preview_for);
        }
        let full = |b: Btn| b.min_width(180.0);
        if full(Btn::new("Find online…")).tip("Search the Steam store / SteamGridDB").show(ui, t).clicked() {
            self.covers = Some(CoverSearch::new(&ctx, self.name.trim()));
        }
        if full(Btn::new("Choose image…")).show(ui, t).clicked() {
            self.choose_cover(&ctx);
        }
        if full(Btn::new("No cover")).show(ui, t).clicked() {
            self.cover_data = None;
            self.cover_img = None;
            self.cover_cleared = true;
            self.dirty = true;
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
            if let Some(s) = &self.icon_still {
                s.paint(ui, Rect::from_min_size(rect.min, rect.size()), t.corner(8.0, 40.0), &self.preview_for);
            }
            let r = Btn::new("Icon ▾").kind(super::Kind::Tool).size(13.0).show(ui, t);
            super::menu::under(&r, t, |ui| {
                if super::menu::item(ui, t, "Take it from the .exe").clicked() {
                    self.icon_from_exe();
                }
                if super::menu::item(ui, t, "Choose image…").clicked() {
                    self.choose_icon(&ctx);
                }
                if super::menu::item(ui, t, "No icon").clicked() {
                    self.icon_src = None;
                    self.icon_img = None;
                    self.icon_cleared = true;
                    self.auto_icon = false;
                    self.dirty = true;
                }
            });
        });
        ui.add_space(10.0);
        super::muted(ui, t, "Make shortcut");
        let text = if self.desktop { "On the desktop ✓" } else { "Add to desktop" };
        if full(Btn::new(text)).tip("A launcher for this on your desktop; it's made or removed when you save").show(ui, t).clicked() {
            self.desktop = !self.desktop;
        }
    }

    fn form(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ctx = ui.ctx().clone();
        let lw = if ui.available_width() < 420.0 { 0.0 } else { 118.0 };
        let full = f32::INFINITY;
        form_row(ui, t, lw, "Name", |ui| {
            let r = ui.add(field(&mut self.name, "Name").desired_width(full));
            if self.focus_name {
                r.request_focus();
                self.focus_name = false;
            }
            if r.changed() {
                self.dirty = true;
            }
        });
        form_row(ui, t, lw, "Shows in", |ui| {
            let opts: Vec<(&str, String)> = KINDS.iter().map(|(k, v)| (*k, v.to_string())).collect();
            if let Some(k) = segments(ui, t, &opts, &self.kind) {
                self.kind = k;
            }
        });
        let mut browse = false;
        form_row(ui, t, lw, "Runs", |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    browse = Btn::new("Browse…").show(ui, t).clicked();
                    let r = ui.add(field(&mut self.exe, "Program file, or a command (flatpak run …)").desired_width(ui.available_width()));
                    if r.has_focus() {
                        self.exe_had_focus = true;
                    } else if self.exe_had_focus {
                        self.exe_had_focus = false;
                        self.exe_changed();
                    }
                });
            });
        });
        if browse {
            self.browse_exe(&ctx);
        }
        form_row(ui, t, lw, "Launch options", |ui| {
            ui.add(field(&mut self.args, "Optional, like Steam: -windowed, or VAR=1 %command% -vr").desired_width(full))
                .on_hover_text("Works like Steam's launch options. Words after the game are arguments. With %command%, \
                                VAR=value words before it go into the environment and any other words run in front of \
                                the game (e.g. gamescope -f --).");
        });
        form_row(ui, t, lw, "Run with", |ui| {
            let opts: Vec<(&str, String)> = RUNNERS.iter().map(|(k, v)| (*k, v.to_string())).collect();
            if let Some(r) = segments(ui, t, &opts, &self.runner) {
                if r != self.runner {
                    self.set_runner(&r);
                }
                self.own_runner = Some(r);
            }
        });
        let windows = self.runner != "native";
        if windows {
            form_row(ui, t, lw, "Version", |ui| {
                let current = self.versions.iter().find(|(_, p)| *p == self.version).map(|(n, _)| n.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("edit-version").selected_text(current).width(ui.available_width() - 4.0)
                    .show_ui(ui, |ui| {
                        for (name, path) in &self.versions {
                            ui.selectable_value(&mut self.version, path.clone(), name);
                        }
                    });
            });
            let hint = format!("{}  (default)", self.default_prefix());
            let mut browse = false;
            form_row(ui, t, lw, "Prefix", |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        browse = Btn::new("Browse…").show(ui, t).clicked();
                        ui.add(field(&mut self.prefix, &hint).desired_width(ui.available_width()));
                    });
                });
            });
            if browse {
                let start = if self.prefix.is_empty() { util::expanduser(&self.s.prefix_root) } else { self.prefix.clone() };
                self.pick = Some(Pick::start(PickOpts::folder("Choose the prefix folder", &start), &ctx,
                                             |d: &mut EditDialog, p| d.prefix = p));
            }
        }
        let mut browse = false;
        form_row(ui, t, lw, "Start in", |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    browse = Btn::new("Browse…").show(ui, t).clicked();
                    ui.add(field(&mut self.cwd, "Optional; the program's own folder by default").desired_width(ui.available_width()));
                });
            });
        });
        if browse {
            let start = if self.cwd.is_empty() { util::home() } else { self.cwd.clone() };
            self.pick = Some(Pick::start(PickOpts::folder("Start in", &start), &ctx, |d: &mut EditDialog, p| d.cwd = p));
        }
        form_row(ui, t, lw, "Command prefix", |ui| {
            ui.add(field(&mut self.wrapper, "Optional, e.g. gamescope -f -W 2560 -H 1440 --").desired_width(full));
        });
        form_row(ui, t, lw, "Environment", |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.env)
                .hint_text("Optional, one per line, e.g.\nDXVK_HUD=fps\nPROTON_ENABLE_WAYLAND=1")
                .margin(egui::Margin::symmetric(10, 6))
                .desired_rows(4)
                .desired_width(full));
        });
        form_row(ui, t, lw, "Options", |ui| {
            egui::Grid::new("edit-options").num_columns(3).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                let r = check(ui, t, &mut self.vr, "VR game", true).on_hover_text(
                    "Sets up WiVRn (OpenXR) and xrizer (OpenVR) for it, starts the WiVRn server if it isn't running, and \
                     adds the VR launch options from Settings");
                self.by_hand[0] |= r.changed();
                let r = check(ui, t, &mut self.mangohud, "MangoHud", true);
                if !self.has_mangohud {
                    r.on_hover_text("mangohud isn't installed");
                }
                let gm_ok = self.has_gamemode || self.gamemode;
                let r = check(ui, t, &mut self.gamemode, "GameMode", gm_ok);
                if !self.has_gamemode {
                    r.on_hover_text("gamemoderun isn't installed");
                }
                ui.end_row();
                check(ui, t, &mut self.favorite, "Favourite", true);
                check(ui, t, &mut self.nsfw, "NSFW", true);
                check(ui, t, &mut self.hidden, "Hidden", true);
                ui.end_row();
                let r = check(ui, t, &mut self.eac, "EasyAntiCheat", windows).on_hover_text(&self.anticheat_tips[0]);
                self.by_hand[1] |= r.changed();
                let r = check(ui, t, &mut self.battleye, "BattlEye", windows).on_hover_text(&self.anticheat_tips[1]);
                self.by_hand[2] |= r.changed();
                ui.end_row();
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn renaming_keeps_the_saves() {
        let h = scratch::home();
        let exe = scratch::put(&join(&h.dir, "g/g.exe"), "MZ");
        let root = store::settings().prefix_root;
        // a game from an older Run window: no prefix written down, its saves under its old name
        let e = Entry { id: "a".into(), name: "Old name".into(), exe, runner: "proton".into(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        std::fs::create_dir_all(join(&root, "old-name")).unwrap();
        let mut d = EditDialog::new(Some(e.clone()), "", "", None, "");
        d.name = "New name".into();
        assert!(d.save());
        let now = store::get_entry("a").unwrap();
        assert_eq!((now.name.as_str(), now.prefix), ("New name", join(&root, "old-name")));
        // one that never ran has nothing to keep: its new name's
        store::put_entry(&Entry { id: "b".into(), name: "Fresh".into(), ..e.clone() }).unwrap();
        let mut d = EditDialog::new(store::get_entry("b"), "", "", None, "");
        d.name = "Fresher".into();
        assert!(d.save());
        assert_eq!(store::get_entry("b").unwrap().prefix, join(&root, "fresher"));
    }

    /// picks another program, as Browse does
    fn pick(d: &mut EditDialog, exe: &str) {
        d.exe = exe.into();
        d.exe_changed();
    }

    #[test]
    fn a_program_typed_with_a_tilde_is_found_out_about() {
        let h = scratch::home();
        let exe = scratch::put(&join(&h.dir, "Games/Example Quest/game.exe"), "MZ");
        // left the field, and saved without leaving it (with a name given already)
        for leaves in [true, false] {
            let mut d = EditDialog::new(None, "game", "", None, "");
            d.exe = "~/Games/Example Quest/game.exe".into();
            if leaves {
                d.exe_changed();
                assert_eq!((d.runner.as_str(), d.name.as_str()), ("proton", "Example Quest"));
            } else {
                d.name = "Mine".into();
            }
            assert!(d.save());
            let e = store::get_entry(&d.e.id).unwrap();
            assert_eq!((e.runner.as_str(), e.exe, e.name.as_str()), ("proton", exe.clone(), if leaves { "Example Quest" } else { "Mine" }));
        }
        // Native clicked by hand stays, through the field and another program
        let mut d = EditDialog::new(None, "game", &exe, None, "");
        d.set_runner("native");
        d.own_runner = Some("native".into());
        d.exe_changed();
        pick(&mut d, &scratch::put(&join(&h.dir, "Games/b.exe"), "MZ"));
        assert_eq!(d.runner, "native");
        // a Linux program after a Windows one, and back to what was clicked for those
        let mut d = EditDialog::new(None, "game", &exe, None, "");
        d.set_runner("wine");
        d.own_runner = Some("wine".into());
        pick(&mut d, &scratch::script(&join(&h.dir, "Games/run.sh"), ""));
        assert_eq!(d.runner, "native");
        pick(&mut d, &exe);
        assert_eq!(d.runner, "wine");
        // an entry set up as Native for an .exe stays so
        let e = Entry { id: "n".into(), name: "N".into(), exe: exe.clone(), runner: "native".into(), ..Entry::new() };
        let mut d = EditDialog::new(Some(e), "", "", None, "");
        pick(&mut d, &join(&h.dir, "Games/b.exe"));
        assert_eq!((d.runner.as_str(), d.name.as_str()), ("native", "N"));
    }

    #[test]
    fn another_program_starts_afresh() {
        let h = scratch::home();
        let f = |p: &str| scratch::put(&join(&h.dir, p), "MZ");
        // A: a VR game with EasyAntiCheat and BattlEye; B has none of it
        let (a, b) = (f("A quest/a quest.exe"), f("B tale/b tale.exe"));
        f("A quest/openvr_api.dll");
        f("A quest/EasyAntiCheat/EasyAntiCheat_x64.dll");
        f("A quest/BattlEye/BEService.exe");
        let flags = |d: &EditDialog| (d.vr, d.eac, d.battleye, d.name.clone());
        let mut d = EditDialog::new(None, "game", "", None, "");
        let (of_a, of_b) = ((true, true, true, "A quest".to_string()), (false, false, false, "B tale".to_string()));
        for _ in 0..2 {
            pick(&mut d, &a);
            assert_eq!(flags(&d), of_a);
            pick(&mut d, &b);
            assert_eq!(flags(&d), of_b);
        }
        // the same when it was opened for A (dropped on the window)
        let mut d = EditDialog::new(None, "game", &a, None, "");
        assert_eq!(flags(&d), of_a);
        pick(&mut d, &b);
        assert_eq!(flags(&d), of_b);
        // what was set by hand stays
        d.vr = true;
        d.by_hand[0] = true;
        d.name = "My name".into();
        pick(&mut d, &a);
        d.eac = false;
        d.by_hand[1] = true;
        pick(&mut d, &b);
        pick(&mut d, &a);
        assert_eq!(flags(&d), (true, false, true, "My name".into()));
    }

    #[test]
    fn the_icon_is_the_program_s() {
        let h = scratch::home();
        // (no icon in these: what's looked at is whose it would be)
        let f = |p: &str| scratch::put(&join(&h.dir, p), "MZ");
        let (a, b) = (f("a.exe"), f("b.exe"));
        let mut d = EditDialog::new(None, "game", "", None, "");
        pick(&mut d, &a);
        assert!(d.auto_icon && d.icon_src.is_none());
        // as if A had one
        d.icon_src = Some(IconSrc::Exe);
        d.icon_img = Some(RgbaImage::new(2, 2));
        pick(&mut d, &b);
        assert!(d.icon_src.is_none() && d.icon_img.is_none());
        // one that was chosen stays
        let png = join(&h.dir, "i.png");
        RgbaImage::new(2, 2).save(&png).unwrap();
        d.set_icon_file(&png);
        pick(&mut d, &a);
        assert!(d.icon_src == Some(IconSrc::File) && d.icon_img.is_some());
    }

    #[test]
    fn the_icon_saved_is_the_one_shown() {
        let h = scratch::home();
        store::put_entry(&Entry { id: "a".into(), name: "A".into(), exe: "sh".into(), ..Entry::new() }).unwrap();
        let png = join(&h.dir, "i.png");
        let (red, blue) = (image::Rgba([200, 0, 0, 255]), image::Rgba([0, 0, 200, 255]));
        RgbaImage::from_pixel(8, 8, red).save(&png).unwrap();
        let mut d = EditDialog::new(store::get_entry("a"), "", "", None, "");
        d.set_icon_file(&png);
        // another picture takes the file's place before Save is clicked
        RgbaImage::from_pixel(8, 8, blue).save(&png).unwrap();
        assert!(d.save() && d.trouble.is_empty());
        let kept = imaging::load(&join(&store::icons_dir(), &store::get_entry("a").unwrap().icon)).unwrap();
        assert_eq!(*kept.get_pixel(3, 3), red);
    }

    #[test]
    fn an_icon_that_cannot_be_written_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let h = scratch::home();
        // (it has an icon already)
        scratch::put(&join(&store::icons_dir(), "old.png"), "x");
        store::put_entry(&Entry { id: "a".into(), name: "A".into(), exe: "sh".into(), icon: "old.png".into(), ..Entry::new() }).unwrap();
        let png = join(&h.dir, "i.png");
        RgbaImage::new(8, 8).save(&png).unwrap();
        let mut d = EditDialog::new(store::get_entry("a"), "", "", None, "");
        d.set_icon_file(&png);
        d.name = "B".into();
        let mode = |m| std::fs::set_permissions(store::icons_dir(), std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o500);
        let saved = d.save();
        mode(0o700);
        // the rest of it is saved, the icon it had stays, and what didn't work is named
        let now = store::get_entry("a").unwrap();
        assert!(saved && now.name == "B" && now.icon == "old.png" && isfile(&join(&store::icons_dir(), "old.png")));
        assert!(d.trouble.len() == 1 && d.trouble[0].starts_with("Its icon couldn't be saved"), "{:?}", d.trouble);
        assert_eq!(util::listdir(&store::icons_dir()), ["old.png"]);
    }

    #[test]
    fn a_picked_version_is_there_again() {
        let h = scratch::home();
        let dir = runners::proton_install_dir();
        let (nine, ten) = (scratch::proton(&join(&dir, "GE-Proton11-9")), scratch::proton(&join(&dir, "GE-Proton11-10")));
        let exe = scratch::put(&join(&h.dir, "g.exe"), "MZ");
        let e = Entry { id: "a".into(), name: "A".into(), exe: exe.clone(), runner: "proton".into(), version: nine.clone(), ..Entry::new() };
        let mut d = EditDialog::new(Some(e.clone()), "", "", None, "");
        assert_eq!(d.version, nine);
        d.version = ten.clone();
        for r in ["wine", "native", "proton"] {
            d.set_runner(r);
        }
        assert_eq!(d.version, ten);
        // Default is a choice too, and one that's gone stays to be seen
        d.version = String::new();
        d.set_runner("wine");
        d.set_runner("proton");
        assert_eq!(d.version, "");
        d.version = nine.clone();
        d.set_runner("wine");
        std::fs::remove_dir_all(&nine).unwrap();
        d.set_runner("proton");
        assert!(d.version == nine && d.versions.iter().any(|(n, p)| *p == nine && n.ends_with("(missing)")));
        // a new one
        let mut d = EditDialog::new(None, "game", &exe, None, "");
        d.version = ten.clone();
        d.set_runner("wine");
        assert_eq!(d.version, "");
        d.set_runner("proton");
        assert_eq!(d.version, ten);
    }

    #[test]
    fn what_would_not_start_is_not_saved() {
        let h = scratch::home();
        let tools = join(&h.dir, "opt/tools");
        scratch::script(&join(&tools, "mygame"), "exit 0");
        let mut d = EditDialog::new(None, "game", "", None, "");
        d.name = "Mine".into();
        d.exe = "mygame --fast".into();
        let refused = |d: &mut EditDialog| (!d.save()).then(|| d.dialogs.pop().unwrap().title).unwrap_or_default();
        // a command only its own PATH has: found once that's under Environment
        assert_eq!(refused(&mut d), "Program not found");
        d.env = format!("PATH={tools}:{}", runners::host_env()["PATH"]);
        // quotes that don't match, in the command and in the command prefix
        d.exe = "mygame '--fast".into();
        assert_eq!(refused(&mut d), "Program");
        d.exe = "mygame --fast".into();
        d.wrapper = "gamescope \"-f --".into();
        assert_eq!(refused(&mut d), "Command prefix");
        d.wrapper = "gamescope -f --".into();
        // a folder to start in that isn't there
        d.cwd = join(&h.dir, "nowhere");
        assert_eq!(refused(&mut d), "Folder not found");
        d.cwd = String::new();
        assert!(d.save());
        let e = store::get_entry(&d.e.id).unwrap();
        assert_eq!((e.exe.as_str(), e.wrapper.as_str()), ("mygame --fast", "gamescope -f --"));
        // one that was set before may be on a drive that's away: the rest can still be changed
        store::update_entry(&e.id, |x| x.cwd = join(&h.dir, "nowhere")).unwrap();
        let mut d = EditDialog::new(store::get_entry(&e.id), "", "", None, "");
        d.name = "Renamed".into();
        assert!(d.save());
        assert_eq!(store::get_entry(&e.id).unwrap().cwd, join(&h.dir, "nowhere"));
    }

    #[test]
    fn a_program_named_from_where_vessel_started_is_saved_in_full() {
        let h = scratch::home();
        let script = util::normpath(&scratch::put(&join(&h.dir, "games/demo.sh"), "exit 0\n"));
        let up = "../".repeat(40);
        let mut d = EditDialog::new(None, "game", "", None, "");
        d.exe = format!("{up}{}", &script[1..]);
        d.cwd = format!("{up}{}", &dirname(&script)[1..]);
        assert!(d.save());
        let e = store::get_entry(&d.e.id).unwrap();
        assert_eq!((e.exe, e.cwd, e.runner.as_str()), (script.clone(), dirname(&script), "native"));
    }

    #[test]
    fn saving_keeps_what_happened_meanwhile() {
        let _h = scratch::home();
        let e = Entry { id: "a".into(), name: "A".into(), exe: "sh".into(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        let mut d = EditDialog::new(store::get_entry("a"), "", "", None, "");
        store::add_playtime("a", 600.0);
        d.name = "B".into();
        assert!(d.save());
        let now = store::get_entry("a").unwrap();
        assert_eq!((now.name.as_str(), now.playtime, now.last_played > 0), ("B", 600, true));
    }

    #[test]
    fn a_save_that_fails_keeps_the_pictures() {
        let _h = scratch::home();
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::new(4, 6).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let cover = imaging::save_cover("a", &png).unwrap();
        let e = Entry { id: "a".into(), name: "A".into(), exe: "sh".into(), cover: cover.clone(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        let good = std::fs::read(store::library_file()).unwrap();
        std::fs::write(store::library_file(), "[{").unwrap();
        let mut d = EditDialog::new(Some(e), "", "", None, "");
        d.set_cover(png);
        assert!(!d.save() && d.dialogs.len() == 1);
        assert_eq!(util::listdir(&store::covers_dir()), [cover.clone()]);
        // and once it can be saved, the new one takes its place
        std::fs::write(store::library_file(), good).unwrap();
        assert!(d.save());
        let now = store::get_entry("a").unwrap();
        assert!(now.cover != cover && util::listdir(&store::covers_dir()) == [now.cover]);
    }

    /// an icon saved twice in a second is two files (#1252), and the old pictures go once the shortcut that
    /// showed them could be written (#1253)
    #[test]
    fn pictures_never_take_each_others_place() {
        use std::os::unix::fs::PermissionsExt;
        let _h = scratch::home();
        let img = |c: u8| RgbaImage::from_pixel(4, 4, image::Rgba([c, 0, 0, 255]));
        let names: Vec<String> = (0..20).map(|i| imaging::save_icon("a", &img(i)).unwrap()).collect();
        for (i, n) in names.iter().enumerate() {
            assert_eq!(imaging::load(&join(&store::icons_dir(), n)).unwrap(), img(i as u8));
            assert!(imaging::made_for("a", n) && !imaging::made_for("b", n));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        img(9).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let cover = imaging::save_cover("a", &png).unwrap();
        let theirs = imaging::save_cover("a-2", &png).unwrap();
        let e = Entry { id: "a".into(), name: "A".into(), exe: "sh".into(), cover: cover.clone(), icon: names[0].clone(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        shortcuts::make_shortcut(&e, false).unwrap();
        let file = shortcuts::shortcut_path(&e, false);
        let mode = |m: u32| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
        let mut d = EditDialog::new(Some(e), "", "", None, "");
        d.set_cover(png);
        mode(0o400);
        assert!(d.save() && !d.trouble.is_empty(), "saved, its shortcut isn't");
        assert!(util::exists(&join(&store::covers_dir(), &cover)), "the shortcut shows it still");
        mode(0o600);
        let mut d = EditDialog::new(store::get_entry("a"), "", "", None, "");
        assert!(d.save() && d.trouble.is_empty());
        let now = store::get_entry("a").unwrap();
        let mut left = [now.cover, theirs];
        left.sort();
        let mut there = util::listdir(&store::covers_dir());
        there.sort();
        assert_eq!(there, left);
        assert_eq!(util::listdir(&store::icons_dir()), [now.icon]);
    }
}
