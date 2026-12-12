//! Drives the whole window offscreen with real clicks and keys, and saves pictures of it.
//! Run by hand on a scratch home (it refuses anything else):
//!
//!   STRATA_SHOTS=<dir>/out HOME=<dir>/home XDG_…=<dir>/home/… <test binary> --ignored shots
//!
//! <dir> must hold a file named .strata-scratch.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::app::{Action, App, Dialog};
use crate::dir::Place;
use crate::settings::View;
use crate::util;

type Shared = Rc<RefCell<Option<App>>>;

struct Bench<'a> {
    h: Harness<'a>,
    app: Shared,
    out: PathBuf,
    size: egui::Vec2,
}

impl Bench<'_> {
    fn new(w: f32, hgt: f32, out: &Path) -> Bench<'static> {
        Bench::new_dt(w, hgt, out, 0.25)
    }

    /// with each frame `dt` seconds on the app's clock (the movements pictured on their way)
    fn new_dt(w: f32, hgt: f32, out: &Path, dt: f32) -> Bench<'static> {
        let app: Shared = Rc::new(RefCell::new(None));
        let a2 = app.clone();
        let h = Harness::builder().with_size(vec2(w, hgt)).with_pixels_per_point(1.0).with_step_dt(dt).wgpu().build_ui(move |ui| {
            let full = ui.ctx().content_rect();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(full));
            child.set_clip_rect(full);
            let mut a = a2.borrow_mut();
            a.get_or_insert_with(|| App::new(ui.ctx(), Vec::new())).frame(&mut child);
        });
        Bench { h, app, out: out.to_path_buf(), size: vec2(w, hgt) }
    }

    fn app<R>(&self, f: impl FnOnce(&mut App) -> R) -> R {
        f(self.app.borrow_mut().as_mut().unwrap())
    }

    /// frames for this long, in real time (folders are read and files converted on threads)
    fn wait(&mut self, ms: u64) {
        for _ in 0..(ms / 20).max(2) {
            self.h.step();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn until(&mut self, what: &str, mut ok: impl FnMut(&mut App) -> bool) {
        for _ in 0..1500 {
            self.h.step();
            if self.app(&mut ok) {
                self.h.step();
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("never happened: {what}");
    }

    fn settled(&mut self) {
        self.until("folders read and work done", |a| a.sh.jobs.is_empty() && a.tabs.iter().all(|t| t.panes.iter().all(|p| !p.loading)));
        self.wait(120);
    }

    fn shot(&mut self, name: &str) {
        self.h.step();
        let img = self.h.render().expect("render");
        img.save(self.out.join(format!("{name}.png"))).unwrap();
    }

    fn act(&mut self, a: Action) {
        self.app(|app| app.sh.act(a));
        self.wait(60);
    }

    fn go(&mut self, path: &Path) {
        let id = self.app(|a| a.active());
        self.act(Action::Go(id, Place::Dir(path.to_path_buf())));
        self.settled();
    }

    /// where a thing is drawn in the active pane (the same sums as the views)
    fn at(&self, name: &str) -> Pos2 {
        self.app(|a| {
            let id = a.active();
            let n = a.tabs[id.0].panes.len() as f32;
            // (the folders are cards: 8 from the window's edges and each other, what is in them 3
            // in from the sides and 4 from the top)
            let side = if a.sh.settings.sidebar_shown { a.sh.settings.sidebar } else { 8.0 };
            let card_w = (self.size.x - side - 8.0 - 8.0 * (n - 1.0)) / n;
            let pane_w = card_w - 6.0;
            let left = side + (card_w + 8.0) * id.1 as f32 + 3.0;
            let top = 46.0 + if a.tabs.len() > 1 { 34.0 } else { 0.0 } + 4.0 + if n > 1.0 { 26.0 } else { 0.0 };
            // (the folder's own look, when it has one)
            let look = a.tabs[id.0].panes[id.1].look_in(&a.sh.settings);
            let (z, view) = (look.zoom, look.view);
            let p = a.pane(id).unwrap();
            let i = (0..p.shown.len()).find(|&i| p.entry(i).name == name).unwrap_or_else(|| panic!("{name} is not shown"));
            match view {
                View::Icons => {
                    let width = pane_w - 12.0;
                    let cols = ((width / (z + 40.0).max(96.0)).floor() as usize).max(1);
                    let (cw, ch) = (width / cols as f32, z + 12.0 + 51.0 + 6.0);
                    pos2(left + 6.0 + ((i % cols) as f32 + 0.5) * cw, top + 6.0 + (i / cols) as f32 * ch + ch * 0.4)
                }
                View::List => {
                    let row = (26.0 + (z - 32.0) / 224.0 * 24.0).round();
                    pos2(left + 120.0, top + 26.0 + 4.0 + (i as f32 + 0.5) * row)
                }
                View::Compact => {
                    let row = (24.0 + (z - 32.0) / 224.0 * 16.0).round();
                    let col_w = (180.0 + (z - 32.0) * 0.5).clamp(170.0, 300.0);
                    let rows = p.rows.max(1);
                    pos2(left + 6.0 + (i / rows) as f32 * col_w + 40.0, top + 6.0 + ((i % rows) as f32 + 0.5) * row)
                }
            }
        })
    }

    fn button(&mut self, pos: Pos2, button: PointerButton, mods: Modifiers) {
        self.h.event(Event::PointerMoved(pos));
        self.h.step();
        self.h.event_modifiers(Event::PointerButton { pos, button, pressed: true, modifiers: mods }, mods);
        self.h.step();
        self.h.event_modifiers(Event::PointerButton { pos, button, pressed: false, modifiers: mods }, mods);
        self.h.step();
        self.h.step();
    }

    fn click(&mut self, pos: Pos2) {
        self.button(pos, PointerButton::Primary, Modifiers::NONE);
    }

    fn right_click(&mut self, pos: Pos2) {
        self.button(pos, PointerButton::Secondary, Modifiers::NONE);
    }

    fn key(&mut self, mods: Modifiers, key: Key) {
        self.h.key_press_modifiers(mods, key);
        self.h.step();
        self.h.step();
    }

    fn type_text(&mut self, text: &str) {
        self.h.event(Event::Text(text.into()));
        self.h.step();
        self.h.step();
    }

    fn selected(&self) -> Vec<String> {
        self.app(|a| {
            let id = a.active();
            a.pane(id).unwrap().selection().into_iter().map(|e| e.name).collect()
        })
    }

    fn here(&self) -> PathBuf {
        self.app(|a| {
            let id = a.active();
            a.pane(id).unwrap().place.dir().map(Path::to_path_buf).unwrap_or_default()
        })
    }

    /// pressed at `from`, moved over to `to` in steps, let go there
    fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        let mods = Modifiers::NONE;
        self.h.event(Event::PointerMoved(from));
        self.h.step();
        self.h.event_modifiers(Event::PointerButton { pos: from, button, pressed: true, modifiers: mods }, mods);
        self.h.step();
        for k in 1..=10 {
            self.h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 10.0)));
            self.h.step();
        }
        self.h.event_modifiers(Event::PointerButton { pos: to, button, pressed: false, modifiers: mods }, mods);
        self.h.step();
        self.h.step();
    }

    fn close_menus(&mut self) {
        self.key(Modifiers::NONE, Key::Escape);
        self.h.event(Event::PointerGone);
        self.wait(60);
    }
}

fn guard() -> Option<(PathBuf, PathBuf)> {
    let out = PathBuf::from(std::env::var_os("STRATA_SHOTS")?);
    let root = out.parent().unwrap().to_path_buf();
    // nothing of this may ever touch a real home: the scratch folder says it is one, and every
    // folder the app uses is inside it
    assert!(root.join(".strata-scratch").is_file(), "shots run only in a scratch folder (one with a .strata-scratch file)");
    for v in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
        let p = PathBuf::from(std::env::var_os(v).unwrap_or_else(|| panic!("{v} must be set")));
        assert!(p.starts_with(&root), "{v} must be inside {}", root.display());
    }
    Some((out, util::home()))
}

#[test]
#[ignore]
fn shots() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let fake = out.parent().unwrap().join("fake");
    let mut b = Bench::new(1040.0, 680.0, &out);
    b.wait(200);
    b.settled();
    b.wait(400);
    b.shot("01-home-icons");
    assert_eq!(b.app(|a| a.sh.theme.from), "Monolith", "the Monolith palette is what colours it");
    assert_eq!(b.app(|a| a.sh.icons.theme.clone()), "YAMIS");

    // a click selects, Enter opens
    let p = b.at("Music");
    b.click(p);
    assert_eq!(b.selected(), ["Music"]);
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    assert_eq!(b.here(), home.join("Music"));
    // the list
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(300);
    b.shot("02-music-list");

    // the menu on a song: Convert to > MP3 really makes an MP3
    let p = b.at("field recording.flac");
    b.right_click(p);
    b.wait(80);
    assert_eq!(b.selected(), ["field recording.flac"]);
    b.h.get_by_label("Convert to").hover();
    b.wait(400);
    b.shot("03-convert-menu");
    b.h.get_by_label("MP3").click();
    b.wait(100);
    b.shot("04-converting");
    b.settled();
    let made = home.join("Music/field recording.mp3");
    assert!(made.is_file() && std::fs::metadata(&made).unwrap().len() > 2000, "the MP3 was made");
    assert_eq!(b.selected(), ["field recording.mp3"], "what was made is selected");
    b.shot("05-converted");

    // a folder: what is inside it, converted into a folder beside it
    let p = b.at("Night Drive");
    b.right_click(p);
    b.wait(80);
    b.h.get_by_label("Convert what is inside").hover();
    b.until("the folder was looked into", |a| a.sh.inside.as_ref().is_some_and(|i| i.found.is_some()));
    b.wait(300);
    b.h.get_by_label("3 sound files to").hover();
    b.wait(400);
    b.shot("06-folder-menu");
    b.h.get_by_label("Opus").click();
    b.wait(100);
    b.settled();
    let folder = home.join("Music/Night Drive (opus)");
    let inside: Vec<String> = std::fs::read_dir(&folder).expect("the new folder").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(inside.iter().filter(|n| n.ends_with(".opus")).count(), 3, "{inside:?}");
    assert!(inside.contains(&"cover.jpg".to_string()), "the other files came along: {inside:?}");

    // compress two things into a zip (Ctrl+click adds to the selection)
    let (p1, p2) = (b.at("demo.mp3"), b.at("loop.ogg"));
    b.click(p1);
    b.button(p2, PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(b.selected(), ["demo.mp3", "loop.ogg"]);
    b.right_click(p2);
    b.wait(80);
    b.h.get_by_label("Compress to").hover();
    b.wait(400);
    b.shot("07-compress-menu");
    b.h.get_by_label("ZIP").click();
    b.wait(100);
    b.settled();
    let zips: Vec<PathBuf> = std::fs::read_dir(home.join("Music")).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "zip")).collect();
    assert_eq!(zips.len(), 1, "one zip was made");

    // F2 renames; the name without its ending is typed over
    let p = b.at("loop.ogg");
    b.click(p);
    b.key(Modifiers::NONE, Key::F2);
    b.wait(80);
    b.type_text("rain");
    b.shot("08-renaming");
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    assert!(home.join("Music/rain.ogg").is_file() && !home.join("Music/loop.ogg").exists(), "renamed");
    assert_eq!(b.selected(), ["rain.ogg"]);

    // Delete moves to the trash, Ctrl+Z brings back
    b.key(Modifiers::NONE, Key::Delete);
    b.wait(100);
    b.settled();
    assert!(!home.join("Music/rain.ogg").exists());
    let trashed = home.join(".local/share/Trash/files/rain.ogg");
    assert!(trashed.is_file(), "in the trash");
    b.shot("09-trashed-toast");
    b.act(Action::NewTab(Place::Trash));
    b.settled();
    b.shot("10-trash");
    let tab = b.app(|a| a.tab);
    b.act(Action::CloseTab(tab));
    b.key(Modifiers::COMMAND, Key::Z);
    b.wait(100);
    b.settled();
    assert!(home.join("Music/rain.ogg").is_file() && !trashed.exists(), "back from the trash");

    // two folders side by side; pictures show themselves
    b.key(Modifiers::COMMAND, Key::Num1);
    b.key(Modifiers::NONE, Key::F3);
    b.settled();
    b.go(&home.join("Pictures"));
    b.until("previews made", |a| a.sh.thumbs.ready() >= 6);
    b.wait(300);
    b.shot("11-split");

    // drag a picture onto the other pane: it moves there
    let from = b.at("sticker.png");
    let to = pos2(190.0 + 200.0, 500.0);
    b.h.event(Event::PointerMoved(from));
    b.h.step();
    b.h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    b.h.step();
    for k in 1..=8 {
        b.h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
        b.h.step();
    }
    b.shot("12-dragging");
    b.h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    b.wait(100);
    b.settled();
    assert!(home.join("Music/sticker.png").is_file() && !home.join("Pictures/sticker.png").exists(), "dragged across");

    // the same name already there: a question
    std::fs::write(home.join("Pictures/sticker.png"), b"another").unwrap();
    b.act(Action::Transfer { sources: vec![home.join("Pictures/sticker.png")], dest: home.join("Music"), moving: false });
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::Conflict { .. }))));
    b.wait(200);
    b.shot("13-conflict");
    b.h.get_by_label("Keep both").click();
    b.wait(100);
    b.settled();
    assert!(home.join("Music/sticker (1).png").is_file(), "both kept");
    assert!(std::fs::metadata(home.join("Music/sticker.png")).unwrap().len() > 100, "the first one was not written over");

    // a rubber band over the first row selects what it touches
    b.key(Modifiers::NONE, Key::F3);
    b.settled();
    let (a, c) = (b.at("photo-1.jpg"), b.at("photo-3.jpg"));
    let start = pos2(a.x - 60.0, a.y + 105.0);
    b.h.event(Event::PointerMoved(start));
    b.h.step();
    b.h.event(Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    b.h.step();
    for k in 1..=6 {
        b.h.event(Event::PointerMoved(start + (pos2(c.x, c.y - 30.0) - start) * (k as f32 / 6.0)));
        b.h.step();
    }
    // (it fades in: shown once it has)
    b.wait(250);
    b.shot("14-rubber-band");
    b.h.event(Event::PointerButton { pos: c, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    b.h.step();
    b.h.step();

    assert_eq!(b.selected(), ["photo-1.jpg", "photo-2.jpg", "photo-3.jpg"]);

    // properties
    b.key(Modifiers::ALT, Key::Enter);
    b.wait(300);
    b.shot("15-properties");
    b.h.get_by_label("Close").click();
    b.wait(60);

    // typing a name jumps to it; the filter narrows
    b.type_text("logo");
    assert_eq!(b.selected(), ["logo.svg"]);
    b.key(Modifiers::COMMAND, Key::F);
    b.type_text("photo");
    b.wait(100);
    let shown: Vec<String> = b.app(|a| { let id = a.active(); let p = a.pane(id).unwrap(); p.shown.iter().map(|&i| p.entries[i].path.to_string_lossy().into_owned()).collect() });
    assert_eq!(shown.len(), 6, "{shown:?}");
    b.shot("16-filter");
    b.key(Modifiers::NONE, Key::Escape);
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(100);

    // the top bar's menu
    b.go(&home.join("Videos"));
    b.h.get_by_label("Menu").click();
    b.wait(200);
    b.h.get_by_label("Sort by").hover();
    b.wait(400);
    b.shot("17-menu");
    b.close_menus();

    // the desktop changes its colours and its icon set: so does the window, by itself
    let was = b.app(|a| (a.sh.theme.bg, a.sh.theme.accent));
    let palette = home.join(".local/state/monolith/shell-palette.json");
    let role = |d: &str, l: &str| format!("{{\"dark\":{{\"color\":\"{d}\"}},\"light\":{{\"color\":\"{l}\"}},\"default\":{{\"color\":\"{l}\"}}}}");
    let text = format!(
        "{{\"mode\":\"light\",\"colors\":{{\"surface\":{},\"surface_container_low\":{},\"surface_container_high\":{},\"on_surface\":{},\"on_surface_variant\":{},\"primary\":{},\"on_primary\":{},\"outline_variant\":{},\"error\":{}}}}}",
        role("#141218", "#fbf8f1"), role("#1d1b20", "#f3efe4"), role("#2b2930", "#e7e2d3"), role("#e6e0e9", "#1d1b16"), role("#cac4d0", "#5c584c"), role("#d0bcff", "#8a5a00"), role("#381e72", "#ffffff"), role("#49454f", "#cfc8b4"), role("#f2b8b5", "#b3261e")
    );
    std::fs::write(&palette, text).unwrap();
    std::fs::write(home.join(".config/monolith/next.json"), "{\"theme\":{\"mode\":\"light\",\"radius\":24}}").unwrap();
    std::fs::write(fake.join("icon-theme"), "Papirus-Light\n").unwrap();
    b.until("the new colours were taken up", |a| a.sh.theme.bg != was.0);
    b.wait(600);
    let now = b.app(|a| (a.sh.theme.bg, a.sh.theme.accent, a.sh.theme.dark, a.sh.icons.theme.clone()));
    assert!(!now.2 && now.1 != was.1, "light, with the new accent");
    assert_eq!(now.3, "Papirus-Light");
    b.go(&home);
    b.wait(400);
    b.shot("18-recoloured-home");
    b.go(&home.join("Music"));
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(300);
    b.shot("19-recoloured-list");

    // no Monolith at all: the desktop's own colours (here a GTK theme's)
    std::fs::remove_file(&palette).unwrap();
    std::fs::create_dir_all(home.join(".config/gtk-4.0")).unwrap();
    std::fs::write(home.join(".config/gtk-4.0/gtk.css"), "@define-color window_bg_color #1e1e2e;\n@define-color window_fg_color #cdd6f4;\n@define-color accent_bg_color #f5c2e7;\n@define-color accent_fg_color #11111b;\n@define-color headerbar_bg_color #181825;\n@define-color card_bg_color #313244;\n").unwrap();
    std::fs::write(fake.join("icon-theme"), "breeze-dark\n").unwrap();
    b.until("the desktop's colours were taken up", |a| a.sh.theme.from != "Monolith");
    b.wait(600);
    b.go(&home.join("Downloads"));
    b.key(Modifiers::COMMAND, Key::Num1);
    b.wait(400);
    b.shot("20-gtk-colours");
    println!("colours now from: {}", b.app(|a| a.sh.theme.from));

    // the details panel, and the question of what to open something with
    b.go(&home.join("Pictures"));
    let p = b.at("photo-2.jpg");
    b.click(p);
    b.key(Modifiers::NONE, Key::F11);
    b.wait(400);
    b.shot("22-details");
    b.key(Modifiers::NONE, Key::F11);
    b.act(Action::OpenWithAsk(vec![home.join("Pictures/photo-2.jpg")], "image/jpeg".into()));
    b.wait(300);
    b.shot("23-open-with");
    b.h.get_by_label("Cancel").click();
    b.wait(60);

    // about
    b.act(Action::About);
    b.wait(200);
    b.shot("21-about");
    b.h.get_by_label("Close").click();
    b.wait(60);

    // Settings, from the menu with real clicks: a switch slides, a choice glides, at once
    b.h.get_by_label("Menu").click();
    b.wait(200);
    b.h.get_by_label_contains("Settings").click();
    b.wait(60);
    b.shot("24-settings-opening");
    b.wait(400);
    b.shot("25-settings");
    let hidden = b.app(|a| a.sh.settings.hidden);
    b.h.get_by_label("Show hidden files").scroll_to_me();
    b.wait(300);
    b.h.get_by_label("Show hidden files").click();
    b.wait(80);
    b.shot("26-settings-switching");
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.settings.hidden), !hidden, "the switch turned hidden files on");
    b.h.get_by_label("A list").scroll_to_me();
    b.wait(300);
    b.h.get_by_label("A list").click();
    b.wait(400);
    assert_eq!(b.app(|a| a.sh.settings.view), crate::settings::View::List);
    b.h.get_by_label("Mount drives when they're plugged in").scroll_to_me();
    b.wait(400);
    b.shot("27-settings-drives");
    b.h.get_by_label("Mount drives when they're plugged in").click();
    b.wait(400);
    assert!(b.app(|a| a.sh.settings.automount), "the drive switch is on (udisks is on this PC)");
    b.shot("28-settings-automount");
    b.h.get_by_label("Done").click();
    b.wait(400);
    assert!(b.app(|a| a.dialog.is_none()));
}

/// a small window still holds together
#[test]
#[ignore]
fn small() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(520.0, 360.0, &out);
    b.wait(200);
    b.settled();
    b.go(&home.join("Music"));
    b.wait(300);
    b.shot("30-small");
    b.key(Modifiers::NONE, Key::F9);
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(200);
    b.shot("31-small-list");
}

/// the shell's styles: square ones (Terminal, Concrete), barely round (Paper), the round ones;
/// frame lines and hard shadows. MONOLITH_DATA points at the shell's styles (read only)
#[test]
#[ignore]
fn styles() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(860.0, 520.0, &out);
    b.wait(200);
    b.settled();
    b.go(&home.join("Pictures"));
    let p = b.at("photo-2.jpg");
    b.click(p);
    // (each unlike the one before: with no styles file here, Terminal and Concrete look the same)
    // (the styles are Monolith's: its palette has to be there, and an earlier test takes it away)
    let state = home.join(".local/state/monolith");
    if !state.join("shell-palette.json").exists() && !state.join("next-palette.json").exists() {
        let role = |c: &str| format!("{{\"dark\":{{\"color\":\"{c}\"}},\"light\":{{\"color\":\"{c}\"}},\"default\":{{\"color\":\"{c}\"}}}}");
        let text = format!("{{\"mode\":\"dark\",\"colors\":{{\"surface\":{},\"surface_container_low\":{},\"surface_container_high\":{},\"on_surface\":{},\"on_surface_variant\":{},\"primary\":{},\"on_primary\":{},\"outline_variant\":{},\"error\":{}}}}}", role("#141218"), role("#1d1b20"), role("#2b2930"), role("#e6e0e9"), role("#cac4d0"), role("#d0bcff"), role("#381e72"), role("#49454f"), role("#f2b8b5"));
        std::fs::write(state.join("shell-palette.json"), text).unwrap();
        b.wait(1200);
    }
    // (every style, then Material with film grain, the edge light and the lava lamp: the window's
    // background painted as the shell's (skin.rs))
    let all = ["material", "liquid", "terminal", "paper", "fjord", "doodle", "cyberpunk", "concrete", "industrial", "fluid", "christmas", "aero", "aqua", "luxe", "effects"];
    for (i, style) in all.iter().enumerate() {
        let was = b.app(|a| a.sh.theme.clone());
        let extra = if *style == "effects" { ",\"effects\":{\"grain\":true,\"edge\":true},\"lava\":{\"on\":true}" } else { "" };
        let id = if *style == "effects" { "material" } else { style };
        std::fs::write(home.join(".config/monolith/next.json"), format!("{{\"theme\":{{\"style\":\"{id}\",\"radius\":7{extra}}}}}")).unwrap();
        if i > 0 {
            b.until(&format!("the style {style} was taken up"), |a| a.sh.theme != was);
        } else {
            // (the files are looked at every 0.9 s: the first one is surely in before the next)
            b.wait(1200);
        }
        b.wait(500);
        b.shot(&format!("50-style-{style}"));
        if *style == "terminal" || *style == "concrete" {
            assert_eq!(b.app(|a| a.sh.theme.radius), 0.0, "{style} is square");
            b.act(Action::Settings);
            b.wait(400);
            b.shot(&format!("51-style-{style}-settings"));
            b.key(Modifiers::NONE, Key::Escape);
            b.wait(300);
        }
    }
}

/// big folders: how long they take to read, and to draw
#[test]
#[ignore]
fn speed() {
    let Some((out, _home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    for dir in ["/usr/bin", "/usr/lib64", "/usr/share/doc"] {
        let t = std::time::Instant::now();
        let n = crate::dir::list(&Place::Dir(dir.into())).map(|v| v.len()).unwrap_or(0);
        println!("{dir}: {n} things read in {:?}", t.elapsed());
    }
    let mut b = Bench::new(1040.0, 680.0, &out);
    b.wait(200);
    b.settled();
    for view in [Key::Num1, Key::Num2] {
        b.key(Modifiers::COMMAND, view);
        b.go(Path::new("/usr/bin"));
        let t = std::time::Instant::now();
        for _ in 0..60 {
            b.h.step();
        }
        println!("/usr/bin, 60 frames: {:?} each", t.elapsed() / 60);
        b.key(Modifiers::COMMAND, Key::A);
        let t = std::time::Instant::now();
        for _ in 0..60 {
            b.h.step();
        }
        println!("  with everything selected: {:?} each", t.elapsed() / 60);
        b.key(Modifiers::NONE, Key::Escape);
    }
    b.shot("40-usr-bin");
}

/// the side bar's marker moving between places, pictured on the way (run: --ignored side_glide)
#[test]
#[ignore]
fn side_glide() {
    let Some((out, _home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new_dt(1040.0, 680.0, &out, 1.0 / 60.0);
    b.wait(200);
    b.settled();
    // (the rows: 8 in from the window, 32 high and 2 apart; the first is Home)
    let row = |i: usize| pos2(80.0, 8.0 + 16.0 + i as f32 * 34.0);
    b.click(row(5));
    for _ in 0..80 {
        b.h.step();
    }
    b.shot("glide-0");
    b.click(row(1));
    // (frames at 60 a second: 3, 6, 10, 16, 24, 40 after the click)
    let mut n = 0;
    for (i, at) in [3, 6, 10, 16, 24, 40].iter().enumerate() {
        while n < *at {
            b.h.step();
            n += 1;
        }
        b.shot(&format!("glide-{}", i + 1));
    }
    // the tabs: the marker glides to the tab picked, its line stretching on the way
    let home = util::home();
    for _ in 0..2 {
        b.act(Action::NewTab(Place::Dir(home.clone())));
    }
    for _ in 0..80 {
        b.h.step();
    }
    b.act(Action::SwitchTab(0));
    let mut n = 0;
    for (i, at) in [4, 8, 14, 40].iter().enumerate() {
        while n < *at {
            b.h.step();
            n += 1;
        }
        b.shot(&format!("tabs-{i}"));
    }
}

/// the newer things, end to end: Recent, Starred, searching below, the quick look, renaming many
/// at once, Duplicate, the Connect dialog, folder sizes (run: --ignored features)
#[test]
#[ignore]
fn features() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    assert!(std::env::var_os("STRATA_RECENT_TEST").is_some(), "run with STRATA_RECENT_TEST=1 (the scratch home's lists are written)");
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();
    b.wait(600);
    b.shot("f01-sidebar");

    // Recent: what was opened, from the desktop's shared list
    crate::recent::add(&[home.join("Documents/notes.txt")]);
    std::thread::sleep(Duration::from_millis(1100));
    crate::recent::add(&[home.join("Pictures/photo-2.jpg")]);
    let id = b.app(|a| a.active());
    b.act(Action::Go(id, Place::Recent));
    b.settled();
    let names: Vec<String> = b.app(|a| {
        let p = a.pane(id).unwrap();
        p.shown.iter().map(|&i| p.entries[i].name.clone()).collect::<Vec<_>>()
    });
    assert_eq!(names, ["photo-2.jpg", "notes.txt"], "newest first");
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(300);
    b.shot("f02-recent-list");
    b.key(Modifiers::COMMAND, Key::Num1);

    // Starred: from an item's menu; it shows in the side bar and has its own place
    b.go(&home.join("Pictures"));
    let p = b.at("photo-1.jpg");
    b.right_click(p);
    b.wait(80);
    b.h.get_by_label("Star").click();
    b.wait(120);
    assert!(b.app(|a| crate::recent::is_starred(&a.sh.stars, &home.join("Pictures/photo-1.jpg"))));
    b.close_menus();
    b.wait(300);
    b.shot("f03-starred-badge");
    b.act(Action::Go(id, Place::Starred));
    b.settled();
    assert_eq!(b.app(|a| a.pane(id).unwrap().entries.len()), 1);

    // searching below: Ctrl+F in Home finds the notes in the folders inside
    b.go(&home);
    b.key(Modifiers::COMMAND, Key::F);
    b.type_text("notes");
    b.until("the search ended", |a| a.pane(id).unwrap().search.as_ref().is_some_and(|s| s.done));
    b.wait(200);
    let found: Vec<String> = b.app(|a| {
        let p = a.pane(id).unwrap();
        p.shown.iter().map(|&i| p.entries[i].path.strip_prefix(&home).unwrap().to_string_lossy().into_owned()).collect()
    });
    for want in ["Documents/notes.txt", "Downloads/notes.txt"] {
        assert!(found.contains(&want.to_string()), "{want} in {found:?}");
    }
    assert!(!found.iter().any(|f| f.contains(".secret")), "hidden ones stay hidden");
    b.shot("f04-search-below");
    b.key(Modifiers::NONE, Key::Escape);
    b.key(Modifiers::NONE, Key::Escape);
    b.settled();
    assert!(b.app(|a| a.pane(id).unwrap().search.is_none()));
    assert!(b.app(|a| a.pane(id).unwrap().entries.iter().any(|e| e.name == "Documents")), "the folder itself again");

    // the quick look: Space, the arrows, Escape
    b.go(&home.join("Pictures"));
    let p = b.at("photo-1.jpg");
    b.click(p);
    b.key(Modifiers::NONE, Key::Space);
    b.until("the picture is read", |a| a.preview.as_ref().is_some_and(|p| matches!(p.shown, crate::preview::Shown::Picture { .. })));
    b.wait(400);
    b.shot("f05-look-picture");
    b.key(Modifiers::NONE, Key::ArrowRight);
    assert_eq!(b.selected(), ["photo-2.jpg"]);
    b.until("the next one is read", |a| a.preview.as_ref().is_some_and(|p| p.entry.name == "photo-2.jpg" && matches!(p.shown, crate::preview::Shown::Picture { .. })));
    b.key(Modifiers::NONE, Key::Escape);
    assert!(b.app(|a| a.preview.is_none()));
    b.go(&home.join("Documents"));
    let p = b.at("notes.txt");
    b.click(p);
    b.key(Modifiers::NONE, Key::Space);
    b.until("the text is read", |a| a.preview.as_ref().is_some_and(|p| matches!(p.shown, crate::preview::Shown::Text { .. })));
    b.wait(400);
    b.shot("f06-look-text");
    b.key(Modifiers::NONE, Key::ArrowRight);
    b.key(Modifiers::NONE, Key::ArrowRight);
    b.until("the PDF is read", |a| a.preview.as_ref().is_some_and(|p| p.entry.name == "report.pdf" && !matches!(p.shown, crate::preview::Shown::Loading)));
    b.wait(400);
    b.shot("f07-look-pdf");
    b.key(Modifiers::NONE, Key::Space);
    assert!(b.app(|a| a.preview.is_none()));

    // Duplicate (Ctrl+D)
    let p = b.at("budget.csv");
    b.click(p);
    b.key(Modifiers::COMMAND, Key::D);
    b.settled();
    assert!(home.join("Documents/budget (copy).csv").is_file());

    // renaming many at once: numbered, every new name shown first, then undone
    b.go(&home.join("Pictures"));
    b.key(Modifiers::COMMAND, Key::A);
    b.key(Modifiers::NONE, Key::F2);
    assert!(b.app(|a| matches!(a.dialog, Some(crate::app::Dialog::RenameMany(_)))));
    // (a real click on the tab)
    b.wait(300);
    let r = b.h.get_by_label("Number them").rect();
    b.click(r.center());
    b.wait(80);
    assert!(b.app(|a| matches!(&a.dialog, Some(crate::app::Dialog::RenameMany(r)) if r.rule.mode == crate::rename::Mode::Number)), "the tab was picked");
    b.app(|a| {
        if let Some(crate::app::Dialog::RenameMany(r)) = &mut a.dialog {
            r.rule.template = "Trip ###".into();
        }
    });
    b.wait(300);
    b.shot("f08-rename-many");
    b.h.get_by_label("Rename 8").click();
    b.settled();
    let mut now: Vec<String> = std::fs::read_dir(home.join("Pictures")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    now.sort();
    assert_eq!(now, ["Trip 001.svg", "Trip 002.jpg", "Trip 003.jpg", "Trip 004.jpg", "Trip 005.jpg", "Trip 006.jpg", "Trip 007.jpg", "Trip 008.png"]);
    assert!(b.app(|a| crate::recent::is_starred(&a.sh.stars, &home.join("Pictures/Trip 002.jpg"))), "the star went with the rename");
    b.key(Modifiers::COMMAND, Key::Z);
    b.settled();
    assert!(home.join("Pictures/photo-1.jpg").is_file() && home.join("Pictures/logo.svg").is_file(), "undone");

    // the folders' sizes in the list
    b.go(&home);
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(1500);
    b.shot("f09-list-sizes");
    b.key(Modifiers::COMMAND, Key::Num1);

    // Connect to a server: the question, and what it says when nothing here can
    b.act(Action::ConnectAsk(String::new()));
    b.app(|a| {
        if let Some(crate::app::Dialog::Connect(c)) = &mut a.dialog {
            c.url = "sftp://me@files.example/srv".into();
        }
    });
    b.wait(400);
    b.shot("f10-connect");
    b.key(Modifiers::NONE, Key::Escape);
}

/// the second lot (Thunar's): compact view, each folder's own view, select by pattern, invert,
/// redo, links, templates, highlights, free placement, the right-drag menu, rights, song tags,
/// git, your own menu items, keys, the folder tree, tabs kept, a camera's photos
#[test]
#[ignore]
fn features2() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();
    let id = b.app(|a| a.active());
    let pics = home.join("Pictures");

    // compact: Ctrl+3; across is a column over
    b.go(&pics);
    b.key(Modifiers::COMMAND, Key::Num3);
    b.wait(300);
    assert_eq!(b.app(|a| a.tabs[id.0].panes[id.1].look_in(&a.sh.settings).view), View::Compact);
    b.click(b.at("photo-1.jpg"));
    assert_eq!(b.selected(), ["photo-1.jpg"]);
    b.shot("g01-compact");
    b.key(Modifiers::COMMAND, Key::Num1);

    // each folder its own view: a list in Pictures, icons elsewhere, the list again on coming back
    b.app(|a| a.sh.settings.per_folder = true);
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(100);
    assert_eq!(b.app(|a| a.tabs[id.0].panes[id.1].look_in(&a.sh.settings).view), View::List);
    b.go(&home);
    assert_eq!(b.app(|a| a.tabs[id.0].panes[id.1].look_in(&a.sh.settings).view), View::Icons, "the default stays icons");
    b.go(&pics);
    assert_eq!(b.app(|a| a.tabs[id.0].panes[id.1].look_in(&a.sh.settings).view), View::List, "Pictures remembers its list");
    assert!(std::fs::read_to_string(home.join(".config/strata/folders.json")).unwrap().contains("Pictures"));
    let saved = std::fs::read_to_string(home.join(".config/strata/settings.json")).unwrap_or_default();
    assert!(!saved.contains("\"view\": \"list\"") && !saved.contains("\"view\":\"list\""), "the folder's view isn't the default: {saved}");
    b.key(Modifiers::COMMAND, Key::Num1);
    b.wait(100);

    // select by pattern (Ctrl+S), then invert (Ctrl+Shift+I)
    b.key(Modifiers::COMMAND, Key::S);
    b.wait(200);
    b.type_text("*.jpg");
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(150);
    assert_eq!(b.selected().len(), 6, "{:?}", b.selected());
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    let mut inv = b.selected();
    inv.sort();
    assert_eq!(inv, ["logo.svg", "sticker.png"]);

    // redo: trashed, undone, done again
    b.click(b.at("photo-6.jpg"));
    b.key(Modifiers::NONE, Key::Delete);
    b.settled();
    assert!(!pics.join("photo-6.jpg").exists());
    b.key(Modifiers::COMMAND, Key::Z);
    b.settled();
    assert!(pics.join("photo-6.jpg").exists(), "undone");
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    b.settled();
    assert!(!pics.join("photo-6.jpg").exists(), "redone");
    b.key(Modifiers::COMMAND, Key::Z);
    b.settled();
    assert!(pics.join("photo-6.jpg").exists());

    // a link (Ctrl+M)
    b.click(b.at("photo-2.jpg"));
    b.key(Modifiers::COMMAND, Key::M);
    b.settled();
    let link = pics.join("Link to photo-2.jpg");
    assert_eq!(std::fs::read_link(&link).unwrap(), PathBuf::from("photo-2.jpg"));
    std::fs::remove_file(&link).unwrap();
    b.settled();

    // a highlight and an emblem
    b.act(Action::Highlight(vec![pics.join("photo-3.jpg")], Some("Green".into())));
    b.app(|a| a.sh.marks.change(&[pics.join("photo-4.jpg")], |m| m.emblems = vec!["emblem-favorite".into()]).unwrap());
    b.wait(300);
    b.shot("g02-highlight-emblem");

    // free placement: dragged into the empty space, it stays there
    b.act(Action::Arrange(pics.clone(), true));
    let from = b.at("photo-5.jpg");
    b.drag(from, pos2(from.x + 40.0, 560.0), PointerButton::Primary);
    b.wait(200);
    let at = b.app(|a| a.sh.folders.get(&pics).and_then(|f| f.at.get("photo-5.jpg").copied()));
    assert!(at.is_some_and(|(_, y)| y > 250.0), "placed: {at:?}");
    b.shot("g03-free");
    b.act(Action::Arrange(pics.clone(), false));

    // right-drag onto a folder: a menu asks
    std::fs::create_dir_all(pics.join("Album")).unwrap();
    b.act(Action::Reload);
    b.settled();
    b.drag(b.at("photo-1.jpg"), b.at("Album"), PointerButton::Secondary);
    b.wait(150);
    assert!(b.app(|a| a.sh.drop_ask.is_some()), "the drop menu");
    b.shot("g04-right-drop");
    b.h.get_by_label("Copy here").click();
    b.settled();
    assert!(pics.join("Album/photo-1.jpg").is_file() && pics.join("photo-1.jpg").is_file(), "copied");
    std::fs::remove_dir_all(pics.join("Album")).unwrap();

    // properties: rights
    let e = crate::dir::entry_of(&pics.join("photo-2.jpg")).unwrap();
    b.act(Action::Properties(vec![e]));
    b.app(|a| if let Some(crate::app::Dialog::Properties(p)) = &mut a.dialog { p.tab = 1 });
    b.wait(300);
    b.shot("g05-rights");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(100);

    // a song's tags, changed
    let song = home.join("Music/demo.mp3");
    b.act(Action::WriteTags(song.clone(), vec!["Night Song".into(), "The Band".into(), String::new(), String::new(), "3".into(), String::new(), String::new(), String::new()]));
    b.settled();
    let tags = crate::tags::read(&song).unwrap();
    assert_eq!((tags[0].as_str(), tags[1].as_str()), ("Night Song", "The Band"));
    let e = crate::dir::entry_of(&song).unwrap();
    b.act(Action::Properties(vec![e]));
    b.app(|a| if let Some(crate::app::Dialog::Properties(p)) = &mut a.dialog { p.tab = 3 });
    b.wait(400);
    b.shot("g06-tags");
    b.key(Modifiers::NONE, Key::Escape);

    // git: the state of each file on it
    let site = home.join("Projects/site");
    std::fs::write(site.join("index.html"), "<h1>hi</h1>\n").unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"]).args(args).current_dir(&site).output().unwrap().status.success(), "git {args:?}");
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "first"]);
    std::fs::write(site.join("index.html"), "<h1>hello</h1>\n").unwrap();
    std::fs::write(site.join("new.css"), "body{}\n").unwrap();
    b.go(&site);
    b.until("git read", |a| a.sh.repos.of(&site).is_some_and(|r| r.changed == 2));
    assert_eq!(b.app(|a| a.sh.repos.state(&site, &site.join("index.html"))), Some(crate::git::State::Changed));
    b.right_click(b.at("index.html"));
    b.wait(100);
    b.h.get_by_label_contains("Git (").hover();
    b.wait(200);
    b.shot("g07-git");
    b.close_menus();

    // your own menu item: in the menu of what it is for, and run
    b.app(|a| a.sh.customs.push(crate::actions::Custom { name: "Mark it".into(), command: "touch %d/ran-%n".into(), ..Default::default() }));
    b.right_click(b.at("index.html"));
    b.wait(100);
    b.h.get_by_label("Mark it").click();
    b.wait(600);
    assert!(site.join("ran-index.html").exists(), "the command ran");
    b.close_menus();

    // keys: Select everything set to Ctrl+Shift+A
    b.app(|a| a.sh.recording = Some("select_all"));
    b.act(Action::Settings);
    b.wait(200);
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A);
    b.wait(100);
    assert_eq!(b.app(|a| a.sh.settings.keys.get("select_all").cloned()), Some("Ctrl+Shift+A".into()));
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    b.app(|a| a.dialog = None);
    b.wait(100);
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A);
    assert_eq!(b.selected().len(), b.app(|a| a.pane(id).unwrap().shown.len()));

    // the folder tree, and the tabs kept for next time
    b.app(|a| {
        a.sh.settings.side_tree = true;
        a.sh.settings.restore_tabs = true;
    });
    b.act(Action::NewTab(Place::Dir(home.join("Music"))));
    b.wait(600);
    b.shot("g08-tree");
    let (kept, front) = crate::marks::load_tabs();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(front, 1);

    // a camera plugged in: its photos copied into Pictures
    let cam = home.join("cam");
    std::fs::create_dir_all(cam.join("DCIM/100CAM")).unwrap();
    std::fs::copy(pics.join("photo-2.jpg"), cam.join("DCIM/100CAM/IMG_0001.jpg")).unwrap();
    b.app(|a| a.ask_drive(true, cam.clone()));
    b.wait(300);
    b.shot("g09-import");
    b.h.get_by_label("Copy them").click();
    b.settled();
    let to = b.here();
    assert!(to.starts_with(&pics) && to.join("100CAM/IMG_0001.jpg").is_file(), "{}", to.display());
}

/// the whole Settings page in one picture (a tall window), with one menu item being changed
#[test]
#[ignore]
fn settings_tall() {
    let Some((out, _home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1000.0, 4400.0, &out);
    b.wait(200);
    b.settled();
    b.app(|a| {
        a.sh.customs = vec![crate::actions::Custom { name: "Make a GIF".into(), command: "ffmpeg -i %f %n.gif".into(), patterns: "*.mp4; *.mkv".into(), ..Default::default() }];
        a.sh.editing = Some(0);
        a.sh.settings.keys.insert("redo".into(), "Ctrl+Z".into());
    });
    b.app(|a| {
        // (the drive picker, with drives made up: one plugged in, one inside, one picked and out)
        a.sh.udisks = Some(true);
        a.sh.settings.automount = true;
        a.sh.settings.automount_pick = true;
        a.sh.settings.automount_only.insert("AAAA-1111".into(), "Camera card".into());
        a.sh.settings.automount_only.insert("OLD-2222".into(), "Old backup".into());
    });
    b.act(Action::Settings);
    b.app(|a| {
        a.sh.pickable = vec![
            crate::udisks::Pickable { id: "AAAA-1111".into(), name: "Camera card".into(), removable: true, at: String::new() },
            crate::udisks::Pickable { id: "BBBB-3333".into(), name: "KINGSTON".into(), removable: true, at: "/run/media/me/KINGSTON".into() },
            crate::udisks::Pickable { id: "CCCC-4444".into(), name: "953.4G drive".into(), removable: false, at: String::new() },
        ];
    });
    b.wait(500);
    b.shot("g10-settings");
    b.h.event(Event::PointerMoved(pos2(500.0, 2200.0)));
    for _ in 0..30 {
        b.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -400.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
        b.h.step();
    }
    b.wait(600);
    b.shot("g11-settings-end");
}

/// frame times in big folders (run: --ignored perf, release build): at rest, scrolling, the
/// pointer moving over the files, a filter typed; each view; 5 000 and 50 000 files
#[test]
#[ignore]
fn perf() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new_dt(1040.0, 680.0, &out, 1.0 / 60.0);
    b.wait(200);
    b.settled();
    for n in [5_000usize, 50_000] {
        let dir = home.join(format!("perf-{n}"));
        if !dir.is_dir() {
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..n {
                std::fs::write(dir.join(format!("file-{i:05}.{}", ["txt", "png", "rs", "pdf", "mp3"][i % 5])), b"x").unwrap();
            }
        }
        let t = std::time::Instant::now();
        let got = crate::dir::list(&Place::Dir(dir.clone())).map(|v| v.len()).unwrap_or(0);
        println!("{n} files: read ({got}) in {:?}", t.elapsed());
        let t = std::time::Instant::now();
        b.go(&dir);
        println!("{n} files: opened in {:?}", t.elapsed());
        for (view, name) in [(Key::Num1, "icons"), (Key::Num2, "list"), (Key::Num3, "compact")] {
            b.key(Modifiers::COMMAND, view);
            b.wait(100);
            let time = |b: &mut Bench, f: &mut dyn FnMut(&mut Bench, usize)| {
                // (the frame, and its shapes made into triangles as the window's painter does)
                let mut v: Vec<f64> = (0..60).map(|i| { let t = std::time::Instant::now(); f(b, i); b.h.step(); let o = b.h.output(); let _ = b.h.ctx.tessellate(o.shapes.clone(), o.pixels_per_point); t.elapsed().as_secs_f64() * 1000.0 }).collect();
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (v.iter().sum::<f64>() / v.len() as f64, v[v.len() * 9 / 10])
            };
            let rest = time(&mut b, &mut |_, _| {});
            let center = pos2(600.0, 360.0);
            let scroll = time(&mut b, &mut |b, _| { b.h.event(Event::PointerMoved(center)); b.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -40.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown }); });
            let hover = time(&mut b, &mut |b, i| { b.h.event(Event::PointerMoved(pos2(300.0 + (i as f32 * 11.0) % 600.0, 150.0 + (i as f32 * 7.0) % 400.0))); });
            println!("  {name:8} rest {:5.2} ms (p90 {:5.2})  scroll {:5.2} ms (p90 {:5.2})  hover {:5.2} ms (p90 {:5.2})", rest.0, rest.1, scroll.0, scroll.1, hover.0, hover.1);
        }
        // (a filter typed: Ctrl+F then letters, each frame timed)
        b.key(Modifiers::COMMAND, Key::Num1);
        b.key(Modifiers::COMMAND, Key::F);
        let mut v = Vec::new();
        for ch in "file-4".chars() {
            let t = std::time::Instant::now();
            b.h.event(Event::Text(ch.to_string()));
            b.h.step();
            v.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!("  filter typing: {:?} ms per letter", v.iter().map(|x| (x * 100.0).round() / 100.0).collect::<Vec<_>>());
        b.key(Modifiers::NONE, Key::Escape);
        b.key(Modifiers::NONE, Key::Escape);
        let t = std::time::Instant::now();
        b.key(Modifiers::COMMAND, Key::A);
        println!("  select all: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        for _ in 0..30 { b.h.step(); let o = b.h.output(); let _ = b.h.ctx.tessellate(o.shapes.clone(), o.pixels_per_point); }
        println!("  frames with everything selected: {:.2} ms each", t.elapsed().as_secs_f64() * 1000.0 / 30.0);
        b.key(Modifiers::NONE, Key::Escape);
        b.shot(&format!("perf-{n}"));
    }
}
