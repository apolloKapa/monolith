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

    /// a key as the window gets it: through App::raw_input first (the path bar's Tab and Escape)
    fn hooked_key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.h.input_mut().events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
        }
        let ctx = self.h.ctx.clone();
        let mut raw = std::mem::take(self.h.input_mut());
        self.app(|a| a.raw_input(&ctx, &mut raw));
        *self.h.input_mut() = raw;
        self.h.step();
        self.h.step();
    }

    fn typed_path(&self) -> Option<String> {
        self.app(|a| {
            let id = a.active();
            a.pane(id).unwrap().edit_path.as_ref().map(|(t, _)| t.clone())
        })
    }

    /// the menus open now are all inside the window; how many there are
    fn menus_inside(&self, what: &str) -> usize {
        let screen = self.h.ctx.content_rect();
        self.h.ctx.memory(|m| {
            let open: Vec<egui::Rect> = m.layer_ids().filter(|l| l.order == egui::Order::Foreground && m.areas().is_visible(l)).filter_map(|l| m.area_rect(l.id)).collect();
            for r in &open {
                assert!(screen.expand(0.5).contains_rect(*r), "{what}: a menu at {r:?} is not inside {screen:?}");
            }
            open.len()
        })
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

/// the window asked to close while a copy goes on: a question first; stopped, it tidies up and
/// closes; "when it's done": it closes by itself after. Run: --ignored closing_while_copying
#[test]
#[ignore]
fn closing_while_copying() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Closing");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("there")).unwrap();
    std::fs::write(dir.join("film.mkv"), vec![9u8; 40 << 20]).unwrap();
    let closes = |b: &Bench| b.h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close)));
    let mut b = Bench::new(1040.0, 680.0, &out);
    b.wait(200);
    b.settled();
    b.go(&dir);
    for (stop, name) in [(true, "a"), (false, "b")] {
        crate::ops::LIMIT.store(if stop { 4 << 20 } else { 30 << 20 }, std::sync::atomic::Ordering::Relaxed);
        std::fs::create_dir_all(dir.join(format!("there/{name}"))).unwrap();
        let ctx = b.h.ctx.clone();
        let j = crate::ops::transfer(&ctx, vec![dir.join("film.mkv")], dir.join(format!("there/{name}")), crate::ops::Conflict::KeepBoth, false);
        b.app(|a| { a.sh.jobs.push(j); a.dialog = Some(Dialog::Closing); });
        b.wait(300);
        b.shot(&format!("closing-{name}"));
        assert!(!closes(&b));
        b.app(|a| a.answer(&ctx, Some(if stop { crate::ops::Conflict::Replace } else { crate::ops::Conflict::KeepBoth })));
        let mut closed = false;
        for _ in 0..400 { b.wait(20); if closes(&b) { closed = true; break; } }
        assert!(closed, "it closes once nothing is going on");
        let left: Vec<u64> = std::fs::read_dir(dir.join(format!("there/{name}"))).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).collect();
        assert_eq!(left, if stop { vec![] } else { vec![40u64 << 20] }, "nothing cut off is left");
        b.app(|a| a.sh.closing = false);
    }
    crate::ops::LIMIT.store(0, std::sync::atomic::Ordering::Relaxed);
}

/// the 31 December batch from Monolith's issues, on a real window: a JPEG XL picture gets its own
/// small picture and shows in Quick look (#131); the status bar says how much is here, and with its
/// setting how much the folder holds all the way down (#130); the Trash has a button to empty it
/// (#123). Run: --ignored issue_batch_1231 (it needs ffmpeg, djxl or magick for the first part)
#[test]
#[ignore]
fn issue_batch_1231() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Batch1231");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Inside/Deeper")).unwrap();
    std::fs::write(dir.join("notes.txt"), vec![b'x'; 1500]).unwrap();
    std::fs::write(dir.join("Inside/big.bin"), vec![0u8; 3_000_000]).unwrap();
    std::fs::write(dir.join("Inside/Deeper/more.bin"), vec![0u8; 2_000_000]).unwrap();
    // (a JPEG XL made here, by whichever tool this computer has)
    let png = dir.join("sky.png");
    image::RgbaImage::from_fn(640, 360, |x, y| image::Rgba([(x / 3) as u8, (y / 2) as u8, 160, 255])).save(&png).unwrap();
    let jxl = dir.join("sky.jxl");
    let made = std::process::Command::new("cjxl").arg(&png).arg(&jxl).output().is_ok_and(|o| o.status.success()) || std::process::Command::new("magick").arg(&png).arg(&jxl).output().is_ok_and(|o| o.status.success());
    let mut b = Bench::new(1040.0, 680.0, &out);
    b.wait(200);
    b.settled();
    b.go(&dir);
    if made && jxl.is_file() {
        assert!(crate::thumbs::decode(&std::fs::read(&jxl).unwrap()).is_none(), "the readers built in can read it now: the tools aren't needed");
        b.until("both pictures have their small picture", |a| a.sh.thumbs.ready() >= 2);
        b.shot("batch-jxl-thumb");
        let at = b.at("sky.jxl");
        b.click(at);
        b.key(Modifiers::NONE, Key::Space);
        b.until("Quick look shows the picture", |a| a.preview.as_ref().is_some_and(|p| matches!(p.shown, crate::preview::Shown::Picture { .. })));
        b.wait(200);
        b.shot("batch-jxl-quicklook");
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(100);
    } else {
        eprintln!("no cjxl or magick here: the JPEG XL part was left out");
    }
    // (nothing chosen: the files here added up; then the whole folder, once it is counted)
    let empty = Pos2::new(900.0, 560.0);
    b.click(empty);
    b.wait(100);
    b.shot("batch-status-here");
    b.app(|a| a.sh.settings.status_folder = true);
    let d2 = dir.clone();
    b.until("the folder is added up", move |a| { let m = std::fs::metadata(&d2).map(|m| std::os::unix::fs::MetadataExt::mtime(&m)).unwrap_or(0); a.sh.sizes.get(&d2, m).is_some_and(|t| t.bytes >= 5_000_000) });
    b.shot("batch-status-whole");
    b.app(|a| a.sh.settings.status_folder = false);
    // (the Trash: empty, no button; with something in it, the button, and it asks first)
    let id = b.app(|a| a.active());
    b.act(Action::Go(id, Place::Trash));
    b.settled();
    b.shot("batch-trash-empty");
    assert!(b.h.query_by_label("Empty the trash…").is_none(), "nothing to empty: no button");
    crate::ops::trash_one(&dir.join("notes.txt")).unwrap();
    b.act(Action::Reload);
    b.settled();
    b.until("the Trash shows it", |a| !a.tabs[id.0].panes[id.1].entries.is_empty());
    b.shot("batch-trash-button");
    b.h.get_by_label("Empty the trash…").click();
    b.wait(200);
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::EmptyTrash(_)))), "the button asks before it empties");
    b.shot("batch-trash-asks");
}

/// the Convert to menu on a video and on a song, with everything they can become
#[test]
#[ignore]
fn convert_menus() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1040.0, 900.0, &out);
    b.wait(200);
    b.settled();
    for (folder, file, shot) in [("Videos", "holiday.mp4", "c1-video"), ("Music", "demo.mp3", "c2-song")] {
        let p = b.at(folder);
        b.click(p);
        b.key(Modifiers::NONE, Key::Enter);
        b.settled();
        assert_eq!(b.here(), home.join(folder));
        let p = b.at(file);
        b.right_click(p);
        b.wait(80);
        b.h.get_by_label("Convert to").hover();
        b.wait(400);
        b.shot(shot);
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(100);
        b.key(Modifiers::ALT, Key::ArrowUp);
        b.settled();
    }
}

/// "Use as wallpaper" (#81) with a stand-in for Monolith's command, and RAR without its program,
/// then with it (#82)
#[test]
#[ignore]
fn wallpaper_and_rar() {
    use std::os::unix::fs::PermissionsExt;
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let program = |p: &Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let bin = std::env::var("PATH").unwrap().split(':').map(PathBuf::from).find(|p| p.ends_with("fake")).expect("the scratch folder's own programs");
    let _ = std::fs::remove_file(bin.join("rar"));
    assert!(!crate::rar::here(), "this needs a PATH without rar");
    // (what it was asked, a NUL after each word; how it answers is read from a file)
    program(&home.join(".local/bin/monolith"), "#!/bin/sh\nprintf '%s\\0' \"$@\" > \"$HOME/asked\"\n. \"$HOME/answer\"\n"); // (not words)
    let answer = |t: &str| std::fs::write(home.join("answer"), t).unwrap();
    let pics = home.join("Wallpapers");
    std::fs::create_dir_all(&pics).unwrap();
    let names = ["-rf plain.jpg", "it's \"mine\" $(touch ruined).jpg", "two\nlines.jpg"];
    for n in names {
        std::fs::copy(home.join("Pictures/photo-1.jpg"), pics.join(n)).unwrap();
    }
    std::fs::copy(home.join("Videos/holiday.mp4"), pics.join("film.mp4")).unwrap();
    std::fs::write(pics.join("notes.txt"), "words").unwrap();
    let mut b = Bench::new(1040.0, 1000.0, &out);
    b.wait(200);
    b.settled();
    b.go(&pics);
    b.wait(400);
    let menu_for = |b: &mut Bench, name: &str, shot: &str| {
        b.close_menus();
        let at = b.at(name);
        b.right_click(at);
        b.wait(300);
        if !shot.is_empty() {
            b.shot(shot);
        }
    };
    // (as soon as it's said: a toast goes again by itself)
    let used = |b: &mut Bench| {
        b.app(|a| a.sh.toast = None);
        b.h.get_by_label("Use as wallpaper").click();
        b.until("Monolith answered", |a| a.sh.toast.is_some());
        b.app(|a| a.sh.toast.as_ref().map(|t| (t.text.clone(), t.error))).unwrap()
    };
    answer("echo ok");
    // (each name whole, as one word)
    for (k, n) in names.iter().chain(&["film.mp4"]).enumerate() {
        let _ = std::fs::remove_file(home.join("asked"));
        menu_for(&mut b, n, if k == 0 { "w1-menu" } else { "" });
        let said = used(&mut b);
        let asked = std::fs::read_to_string(home.join("asked")).unwrap();
        assert_eq!(asked, format!("wallpaper\0set\0--\0{}\0", pics.join(n).display()));
        assert_eq!(said, (format!("“{n}” is your wallpaper now"), false));
        if k == 0 {
            b.shot("w2-done");
        }
    }
    assert!(!home.join("ruined").exists() && !pics.join("ruined").exists());
    // (the shell isn't there, a file it refuses, an older Monolith)
    for (says, want) in [("exit 3", "Monolith didn't answer"), ("echo 'too large' >&2; exit 1", "Couldn't use it as wallpaper: too large"), ("exit 0", "update it")] {
        answer(says);
        menu_for(&mut b, "film.mp4", "");
        let t = used(&mut b);
        assert!(t.1 && t.0.contains(want), "{t:?}");
        if says == "exit 3" {
            b.shot("w3-no-answer");
        }
    }
    // not for a text, nor without Monolith
    menu_for(&mut b, "notes.txt", "");
    assert!(b.h.query_by_label("Use as wallpaper").is_none());
    b.h.get_by_label("Compress to").hover();
    b.wait(500);
    b.shot("r1-menu");
    b.h.get_by_label("RAR").click();
    b.wait(600);
    b.shot("r2-dialog");
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::Rar))));
    // installed while that is open
    program(&bin.join("rar"), "#!/bin/sh\n"); // (not words)
    b.wait(1500);
    b.shot("r3-here-now");
    b.h.get_by_label("Close").click();
    b.wait(400);
    menu_for(&mut b, "notes.txt", "");
    b.h.get_by_label("Compress to").hover();
    b.wait(500);
    b.shot("r4-menu");
    b.h.get_by_label("RAR").click();
    b.wait(500);
    assert!(b.app(|a| a.dialog.is_none()), "RAR is made now, nothing asked");
    std::fs::remove_file(bin.join("rar")).unwrap();
    b.key(Modifiers::NONE, Key::Escape);
    // (Monolith's settings gone: it isn't on this computer, whatever is called monolith)
    std::fs::remove_file(util::monolith_settings()).unwrap();
    menu_for(&mut b, "film.mp4", "w4-no-monolith");
    assert!(b.h.query_by_label("Use as wallpaper").is_none());
}

/// icons in the theme's colour: none, folders, every icon; and the setting
#[test]
#[ignore]
fn icon_tint() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let _ = home;
    let mut b = Bench::new(1040.0, 640.0, &out);
    b.wait(200);
    b.settled();
    for (k, name) in ["tint0-none", "tint1-folders", "tint2-all"].iter().enumerate() {
        b.app(|a| a.sh.settings.icon_tint = k as u8);
        b.wait(150);
        b.settled();
        if k == 2 {
            let p = b.at("Documents");
            b.click(p);
            b.key(Modifiers::NONE, Key::Enter);
            b.settled();
            b.wait(300);
        }
        b.shot(name);
    }
    b.key(Modifiers::COMMAND, Key::Comma);
    b.wait(300);
    b.shot("tint3-settings");
}

/// Settings as pages (each one shot), and every file icon in the theme's colour
#[test]
#[ignore]
fn settings_pages() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Tinted");
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["app.exe", "disc.iso", "tool.AppImage", "notes.txt", "song.mp3", "film.mkv", "sheet.ods", "code.rs"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let mut b = Bench::new(1100.0, 760.0, &out);
    b.wait(200);
    b.settled();
    b.app(|a| a.sh.settings.icon_tint = 2);
    let p = b.at("Tinted");
    b.click(p);
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    b.wait(300);
    b.shot("sp0-files-tinted");
    b.key(Modifiers::COMMAND, Key::Comma);
    b.wait(300);
    for (i, page) in crate::ui::SETTING_PAGES.iter().enumerate() {
        b.h.get_by_role_and_label(egui::accesskit::Role::Tab, page).click();
        b.wait(250);
        b.shot(&format!("sp{}-{}", i + 1, page.to_lowercase().replace(' ', "-")));
    }
    // (off: the icon set's own colours)
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Icons").click();
    b.wait(200);
    b.h.get_by_label("Icons in the theme's colour").click();
    b.wait(300);
    b.shot("sp-icons-off");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
    b.shot("sp-files-untinted");
}

/// a drive in the side bar has a menu (it had none): what each kind of drive gets in it. With a
/// stand-in udisks on a scratch bus (DBUS_SYSTEM_BUS_ADDRESS), "Safely remove" is pressed too
#[test]
#[ignore]
fn drive_menus() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1040.0, 860.0, &out);
    b.wait(200);
    b.settled();
    // (made up: the system, a second disk inside, a stick with a part mounted and one not, a phone)
    let d = |name: &str, device: &str, mount: Option<PathBuf>, removable: bool| crate::places::Drive { name: name.into(), device: device.into(), mount, removable };
    let drives = vec![
        d("System", "/dev/standin-sys", Some(PathBuf::from("/")), false),
        d("games", "/dev/standin-int", Some(home.join("Videos")), false),
        d("KINGSTON", "/dev/standin-sdz1", Some(home.join("Music")), true),
        d("8.0 GB drive", "/dev/standin-sdz3", None, true),
        d("Pixel", "mtp:001,005", None, true),
    ];
    // (the side bar reads this computer's own drives as it opens: once that is in, the made-up ones)
    b.wait(2500);
    let menu_of = |b: &mut Bench, name: &str, shot: &str| -> Vec<bool> {
        b.close_menus();
        b.app(|a| a.sh.drives = drives.clone());
        b.wait(120);
        b.app(|a| a.sh.drives = drives.clone());
        b.h.step();
        let at = b.h.get_by_role_and_label(egui::Role::Link, name).rect().center();
        b.right_click(at);
        b.wait(350);
        if !shot.is_empty() {
            b.shot(shot);
        }
        assert_eq!(b.menus_inside(name), 1, "{name}: its menu is open");
        ["Open", "Open in a new tab", "Mount", "Unmount", "Safely remove", "Properties"].iter().map(|l| b.h.query_by_label(l).is_some()).collect()
    };
    //                                                        Open   tab    Mount  Unmnt  Remove Props
    assert_eq!(menu_of(&mut b, "System", "dm1-system"), [true, true, false, false, false, true], "the system's drive: nothing lets go of it");
    assert_eq!(menu_of(&mut b, "games", "dm2-inside"), [true, true, false, true, false, true], "a disk inside: let go, not taken out");
    assert_eq!(menu_of(&mut b, "KINGSTON", "dm3-stick"), [true, true, false, true, true, true], "a stick");
    assert_eq!(menu_of(&mut b, "8.0 GB drive", "dm4-stick-not-mounted"), [false, false, true, false, true, false], "a stick's part that isn't mounted");
    assert_eq!(menu_of(&mut b, "Pixel", "dm5-phone"), [true, false, false, false, false, false], "a phone: opened, nothing else");
    // its path copied from the menu
    menu_of(&mut b, "KINGSTON", "");
    b.h.get_by_label("Open in a new tab").click();
    b.wait(300);
    assert_eq!(b.app(|a| a.tabs.len()), 2, "a tab of its own");
    assert_eq!(b.here(), home.join("Music"));
    b.shot("dm6-new-tab");
    // (only with the stand-in: the real udisks is never asked to take anything out)
    if std::env::var("DBUS_SYSTEM_BUS_ADDRESS").is_ok_and(|a| a.contains("/scratchpad/")) {
        menu_of(&mut b, "KINGSTON", "");
        b.h.get_by_label("Safely remove").click();
        b.until("the drive is taken out", |a| a.sh.drive_busy.is_none());
        b.wait(300);
        b.shot("dm7-removed");
        let said = b.app(|a| a.sh.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default());
        println!("after Safely remove: {said:?}; now at {:?}", b.here());
        assert_ne!(b.here(), home.join("Music"), "the tab that was inside the drive is moved out of it");
    }
}

/// Settings → Menu items → Compress and extract in their own colour (#148): off, the rows are as
/// every other; on, "Compress to" and "Extract here" are in the accent colour, and kept
#[test]
#[ignore]
fn pack_colour() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Packing");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "words").unwrap();
    // (a zip with nothing in it: the end record alone)
    let mut zip = vec![0x50, 0x4b, 0x05, 0x06];
    zip.extend_from_slice(&[0; 18]);
    std::fs::write(dir.join("old.zip"), zip).unwrap();
    let mut b = Bench::new(1040.0, 860.0, &out);
    b.wait(200);
    b.settled();
    b.app(|a| a.sh.settings.pack_colour = false);
    let p = b.at("Packing");
    b.click(p);
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    b.wait(300);
    let menu_for = |b: &mut Bench, name: &str, shot: &str| {
        b.close_menus();
        let at = b.at(name);
        b.right_click(at);
        b.wait(300);
        b.shot(shot);
        b.close_menus();
    };
    menu_for(&mut b, "notes.txt", "pc1-off-file");
    b.key(Modifiers::COMMAND, Key::Comma);
    b.wait(300);
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Menu items").click();
    b.wait(250);
    b.shot("pc2-settings-off");
    b.h.get_by_label("Compress and extract in their own colour").click();
    b.wait(300);
    b.shot("pc3-settings-on");
    assert!(b.app(|a| a.sh.settings.pack_colour), "the switch switches it on");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
    menu_for(&mut b, "notes.txt", "pc4-on-file");
    menu_for(&mut b, "old.zip", "pc5-on-archive");
    b.app(|a| a.sh.settings.pack_colour = false);
}

/// a highlight colours the file's own icon (not a box behind it); a picture with a preview gets
/// a frame in the colour
#[test]
#[ignore]
fn highlight_colours_the_icon() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1040.0, 560.0, &out);
    b.wait(200);
    b.settled();
    let p = b.at("Music");
    b.click(p);
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    for (name, colour) in [("demo.mp3", "Yellow"), ("Night Drive", "Teal"), ("loop.ogg", "Pink")] {
        let p = b.at(name);
        b.right_click(p);
        b.wait(80);
        b.h.get_by_label("Highlight").hover();
        b.wait(300);
        b.h.get_by_label(colour).click();
        b.wait(200);
    }
    b.key(Modifiers::NONE, Key::Escape);
    b.settled();
    b.wait(300);
    b.shot("hl1-music");
    let got = b.app(|a| a.sh.marks.get(&home.join("Music/demo.mp3")).and_then(|m| m.colour.clone()));
    assert_eq!(got.as_deref(), Some("Yellow"));
    b.app(|a| a.sh.settings.view = crate::settings::View::List);
    b.settled();
    b.wait(200);
    b.shot("hl2-list");
}

/// the tidying and editing added in 8.0.4: Edit, Checksum, an archive opened like a folder,
/// copies, what fills a folder, Trim
#[test]
#[ignore]
fn tidy_and_edit() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    std::fs::copy(home.join("Pictures/photo-1.jpg"), home.join("Pictures/photo-1 copy.jpg")).unwrap();
    std::fs::create_dir_all(home.join("Pictures/old")).unwrap();
    std::fs::copy(home.join("Pictures/photo-1.jpg"), home.join("Pictures/old/IMG_0001.jpg")).unwrap();
    let mut b = Bench::new(1040.0, 760.0, &out);
    b.wait(200);
    b.settled();
    let go = |b: &mut Bench, name: &str| {
        let p = b.at(name);
        b.click(p);
        b.key(Modifiers::NONE, Key::Enter);
        b.settled();
    };
    // Edit on a photo
    go(&mut b, "Pictures");
    let p = b.at("photo-2.jpg");
    b.right_click(p);
    b.wait(80);
    b.h.get_by_label("Edit").hover();
    b.wait(400);
    b.shot("t1-edit-menu");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(100);
    // copies in Pictures: the two of photo-1 ticked, the oldest kept
    b.app(|a| {
        let here = a.tabs[a.tab].panes[0].place.dir().unwrap().to_path_buf();
        a.perform(crate::app::Action::FindCopies(here), &egui::Context::default());
    });
    b.until("the copies were found", |a| matches!(&a.dialog, Some(crate::app::Dialog::Copies { hunt, .. }) if hunt.got.lock().unwrap().is_some()));
    b.wait(300);
    b.shot("t2-copies");
    let n = b.app(|a| match &a.dialog { Some(crate::app::Dialog::Copies { ticked, .. }) => ticked.len(), _ => 0 });
    assert_eq!(n, 2, "two of the three photo-1s ticked");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    // Checksum in Properties
    let p = b.at("photo-2.jpg");
    b.click(p);
    b.key(Modifiers::ALT, Key::Enter);
    b.wait(200);
    b.h.get_by_label("Checksum").click();
    b.until("the checksums were read", |a| matches!(&a.dialog, Some(crate::app::Dialog::Properties(p)) if p.sums.as_ref().is_some_and(|s| s.got.lock().unwrap().is_some())));
    let sha = b.app(|a| match &mut a.dialog {
        Some(crate::app::Dialog::Properties(p)) => {
            let s = p.sums.as_ref().unwrap().got.lock().unwrap().clone().unwrap().unwrap();
            p.pasted = s[0].to_uppercase();
            s[0].clone()
        }
        _ => String::new(),
    });
    assert_eq!(sha.len(), 64);
    b.wait(300);
    b.shot("t3-checksum");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    // an archive opened like a folder
    b.key(Modifiers::ALT, Key::ArrowUp);
    b.settled();
    go(&mut b, "Downloads");
    go(&mut b, "papers.zip");
    b.until("the archive was opened", |a| a.tabs[a.tab].panes[0].place.dir().is_some_and(|d| d.ends_with("papers.zip")));
    b.settled();
    b.wait(300);
    b.shot("t4-archive");
    let inside: Vec<String> = b.app(|a| a.tabs[a.tab].panes[0].entries.iter().map(|e| e.name.clone()).collect());
    assert!(inside.contains(&"budget.csv".to_string()) && inside.contains(&"notes.txt".to_string()), "{inside:?}");
    b.key(Modifiers::ALT, Key::ArrowUp);
    b.settled();
    assert_eq!(b.here(), home.join("Downloads"), "up from an archive: where it is");
    // what fills home
    b.key(Modifiers::ALT, Key::ArrowUp);
    b.settled();
    b.app(|a| a.perform(crate::app::Action::WhatFills((a.tab, 0), a.tabs[a.tab].panes[0].place.dir().unwrap().to_path_buf()), &egui::Context::default()));
    b.until("home was measured", |a| matches!(&a.dialog, Some(crate::app::Dialog::Fills { survey, .. }) if survey.got.lock().unwrap().is_some()));
    b.wait(300);
    b.shot("t5-what-fills");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    // Trim on a song
    go(&mut b, "Music");
    let p = b.at("demo.mp3");
    b.right_click(p);
    b.wait(80);
    b.h.get_by_label("Edit").hover();
    b.wait(300);
    b.h.get_by_label("Trim…").click();
    b.wait(300);
    b.shot("t6-trim");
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
    // (the other windows told, to show it at once (#118))
    let note = std::fs::read_to_string(crate::moves::dir().join("last")).unwrap_or_default();
    assert!(note.contains("Music/sticker.png"), "{note}");

    // the same name already there: a question
    std::fs::write(home.join("Pictures/sticker.png"), b"another").unwrap();
    b.act(Action::Transfer { sources: vec![home.join("Pictures/sticker.png")], dest: home.join("Music"), moving: false });
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::Conflict { .. }))));
    b.wait(200);
    b.shot("13-conflict");
    // (Keep both is each one's answer at first)
    b.h.get_by_label("Go on").click();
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
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel").click();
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
    // (Settings has pages: the switch is on Files)
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Files").click();
    b.wait(200);
    b.h.get_by_label("Show hidden files").scroll_to_me();
    b.wait(300);
    b.h.get_by_label("Show hidden files").click();
    b.wait(80);
    b.shot("26-settings-switching");
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.settings.hidden), !hidden, "the switch turned hidden files on");
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Look").click();
    b.wait(200);
    b.h.get_by_label("A list").scroll_to_me();
    b.wait(300);
    b.h.get_by_label("A list").click();
    b.wait(400);
    assert_eq!(b.app(|a| a.sh.settings.view), crate::settings::View::List);
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Drives").click();
    b.wait(200);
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

/// Strata in another language (#63): the side bar, the status bar and the right-click menus, as the
/// report showed them in English. Run with STRATA_LANG=es (or any other code)
#[test]
#[ignore]
fn translated() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let code = crate::i18n::lang();
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();
    b.go(&home);
    b.wait(300);
    b.shot(&format!("t1-{code}-home"));
    b.right_click(pos2(1000.0, 640.0));
    b.wait(250);
    b.shot(&format!("t2-{code}-menu"));
    b.close_menus();
    let at = b.at("todo.md");
    b.right_click(at);
    b.wait(250);
    b.shot(&format!("t3-{code}-file-menu"));
    b.close_menus();
    // (the menu button's, the dialogs, and every page of Settings)
    b.click(pos2(1100.0 - 23.0, 23.0));
    b.wait(300);
    b.shot(&format!("t4-{code}-main-menu"));
    b.close_menus();
    let pics: Vec<PathBuf> = (1..4).map(|i| home.join(format!("Pictures/photo-{i}.jpg"))).collect();
    let id = b.app(|a| a.active());
    let entry = b.app(|a| { let p = a.pane(id).unwrap(); (0..p.shown.len()).map(|i| p.entry(i).clone()).find(|e| e.name == "Pictures") }).unwrap();
    let dialogs: Vec<(&str, Action)> = vec![
        ("properties", Action::Properties(vec![entry])),
        ("connect", Action::ConnectAsk(String::new())),
        ("nearby", Action::NearbyAsk),
        ("empty-trash", Action::EmptyTrashAsk),
        ("delete", Action::DeleteAsk(pics.clone())),
        ("pattern", Action::SelectPatternAsk(id)),
        ("rename-many", Action::RenameMany(id, pics.clone())),
        ("copies", Action::FindCopies(home.clone())),
        ("fills", Action::WhatFills(id, home.clone())),
        ("about", Action::About),
        ("open-with", Action::OpenWithAsk(pics.clone(), "image/jpeg".into())),
    ];
    for (n, a) in dialogs {
        b.act(a);
        b.wait(700);
        b.shot(&format!("t5-{code}-{n}"));
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(250);
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(150);
    }
    b.app(|a| a.sh.settings.automount = true);
    b.key(Modifiers::COMMAND, Key::Comma);
    b.wait(400);
    for (i, page) in crate::ui::SETTING_PAGES.iter().enumerate() {
        b.h.get_by_role_and_label(egui::accesskit::Role::Tab, crate::i18n::tr(page)).click();
        b.wait(250);
        b.shot(&format!("t6-{code}-{i}-{}", page.to_lowercase().replace(' ', "-")));
    }
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    // (a list, narrow: the columns' names)
    b.act(Action::Split);
    b.app(|a| a.sh.settings.view = View::List);
    b.wait(300);
    b.shot(&format!("t7-{code}-list"));
}

/// the side bar's icon styles picked in Settings → Icons (#73), and the toolbar's X (#75): off at
/// first, on by its switch, at the far right, and it closes the window
#[test]
#[ignore]
fn side_icons_and_close() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    std::fs::create_dir_all(home.join("Public")).unwrap();
    std::fs::create_dir_all(home.join("Templates")).unwrap();
    std::fs::write(home.join(".config/gtk-3.0/bookmarks"), ["Projects", "Public", "Templates", "Music/Night%20Drive"].map(|d| format!("file://{}/{d}\n", home.display())).concat()).unwrap();
    let mut b = Bench::new(1100.0, 900.0, &out);
    b.wait(200);
    b.settled();
    b.act(Action::Star(vec![home.join("Pictures")], true));
    b.act(Action::Collect(vec![home.join("Pictures/photo-1.jpg")], true));
    b.wait(600);
    let closes = |b: &Bench| b.h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close)));
    b.shot("si0-original");
    // (off: that corner has the menu button, no X)
    assert!(b.h.query_by_label("Close the window (Ctrl+Q)").is_none());
    for (round, dark) in [(0, true), (1, false)] {
        if round == 1 {
            b.act(Action::Colours(crate::theme::Colours::Light));
            b.wait(300);
        }
        b.key(Modifiers::COMMAND, Key::Comma);
        b.wait(300);
        b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Icons").click();
        b.wait(300);
        b.h.get_by_role_and_label(egui::accesskit::Role::RadioButton, if round == 0 { "Lines" } else { "Original" }).click();
        b.wait(400);
        b.shot(&format!("si1-settings-dark-{dark}"));
        assert_eq!(b.app(|a| a.sh.settings.side_icons), if round == 0 { crate::side_icons::Style::Lines } else { crate::side_icons::Style::Set });
        b.h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Lines").click();
        b.wait(200);
        if round == 0 {
            b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Toolbar").click();
            b.wait(300);
            b.h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Close button").click();
            b.wait(300);
            b.shot("si2-toolbar-page");
        }
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(400);
        b.shot(&format!("si3-lines-dark-{dark}"));
    }
    // (the tree in the side bar, in the same style)
    b.app(|a| a.sh.settings.side_tree = true);
    b.wait(400);
    b.shot("si4-tree");
    assert!(!closes(&b));
    let x = pos2(1100.0 - 23.0, 23.0);
    b.h.event(Event::PointerMoved(x));
    b.wait(900);
    b.shot("si5-close-tip");
    for pressed in [true, false] {
        b.h.event(Event::PointerButton { pos: x, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        b.h.step();
    }
    assert!(closes(&b), "the X closes the window");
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

/// Refresh is on the toolbar, and pressing it reads the folder again (run: --ignored refresh_button)
#[test]
#[ignore]
fn refresh_button() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Refresh");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("one.txt"), "x").unwrap();
    for w in [900.0, 540.0, 500.0, 460.0] {
        let mut b = Bench::new(w, 420.0, &out);
        b.wait(200);
        b.settled();
        b.go(&dir);
        let id = b.app(|a| a.active());
        b.shot(&format!("refresh-{w}"));
        let menu = b.h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("menu-at"))).expect("the menu");
        assert!(menu.right() <= w - 4.0, "{w} wide: the menu's button ends at {}", menu.right());
        // (at the narrowest there is no room for it: F5 does it)
        if w == 460.0 {
            continue;
        }
        // (nothing shown any more: only reading the folder again brings it back)
        b.app(|a| a.tabs[id.0].panes[id.1].shown.clear());
        let bar = b.app(|a| a.sh.settings.tools.iter().position(|t| t == "reload")).expect("the button");
        let up = b.h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("refresh-at"))).expect("drawn");
        assert_eq!(bar, 3);
        b.click(up.center());
        b.until("the folder read again", |a| a.tabs[id.0].panes[id.1].shown.len() == 1);
    }
}

/// renaming a long name: the text goes along with the cursor in every view (run: --ignored rename_long)
#[test]
#[ignore]
fn rename_long() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Long names");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let name = "Επικοινωνίες δεδομένων (δεύτερη έκδοση, διορθωμένη) with a long ending to it, and longer still so no column holds it.txt";
    std::fs::write(dir.join(name), "x").unwrap();
    std::fs::write(dir.join("short.txt"), "x").unwrap();
    let mut b = Bench::new(700.0, 420.0, &out);
    b.wait(200);
    b.settled();
    b.go(&dir);
    let id = b.app(|a| a.active());
    for view in [View::Icons, View::List, View::Compact] {
        b.app(|a| a.sh.settings.view = view);
        let view = format!("{view:?}");
        b.wait(200);
        for (f, long) in [(name, true), ("short.txt", false)] {
            b.act(Action::Rename(id, dir.join(f)));
            b.wait(150);
            let seen = |b: &Bench, at: &str| {
                let (x, l, r) = b.h.ctx.data(|d| d.get_temp::<(f32, f32, f32)>(egui::Id::unique("rename-seen"))).expect("the box");
                assert!(x >= l - 1.5 && x <= r + 1.5, "{view}, {at}: the cursor at {x}, the box from {l} to {r}");
            };
            for (key, times) in [(Key::Home, 1), (Key::ArrowRight, 30), (Key::ArrowRight, 40), (Key::End, 1), (Key::ArrowLeft, 45), (Key::Home, 1), (Key::End, 1)] {
                for _ in 0..times {
                    b.h.key_press(key);
                    b.h.step();
                    b.h.step();
                    seen(&b, &format!("{key:?}"));
                }
                if long && key == Key::ArrowLeft {
                    b.shot(&format!("rename-{view}-middle"));
                }
            }
            b.shot(&format!("rename-{view}-{}", if long { "end" } else { "short" }));
            b.h.key_press(Key::Escape);
            b.wait(80);
        }
    }
}

/// Back out of folders inside a place: the side bar still says where you are (run: --ignored side_back)
#[test]
#[ignore]
fn side_back() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(900.0, 560.0, &out);
    b.wait(200);
    b.settled();
    for d in ["Documents/Old stuff/2019", "Documents/Old stuff/2019/Trips", "Documents", "Projects/site"] {
        b.go(&home.join(d));
    }
    let id = b.app(|a| a.active());
    for i in 1..=3 {
        b.act(Action::Back(id));
        b.settled();
        b.wait(700);
        b.shot(&format!("side-back-{i}"));
    }
    b.go(&home.join("Projects/site"));
    b.wait(700);
    b.shot("side-back-bookmark");
}

/// the collection: put together from three folders, copied, compressed, replaced, a name changed,
/// one gone, emptied (run: --ignored collection)
#[test]
#[ignore]
fn collection() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    assert!(std::env::var_os("STRATA_RECENT_TEST").is_some(), "run with STRATA_RECENT_TEST=1 (the scratch home's lists are written)");
    let _ = crate::gathered::clear();
    let into = home.join("Put together");
    let _ = std::fs::remove_dir_all(&into);
    std::fs::write(home.join("Documents/notes.txt"), "from documents").unwrap();
    std::fs::write(home.join("Downloads/notes.txt"), "from downloads").unwrap();
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();
    let id = b.app(|a| a.active());
    b.act(Action::Go(id, Place::Collection));
    b.settled();
    b.wait(300);
    b.shot("g01-nothing");

    // from its menu, then with the key
    b.go(&home.join("Pictures"));
    let p = b.at("photo-1.jpg");
    b.right_click(p);
    b.wait(250);
    b.shot("g02-menu");
    b.h.get_by_label("Put in the collection").click();
    b.wait(120);
    b.close_menus();
    for d in ["Documents", "Downloads"] {
        b.go(&home.join(d));
        let p = b.at("notes.txt");
        b.button(p, PointerButton::Primary, Modifiers::NONE);
        b.key(Modifiers::COMMAND, Key::G);
        b.wait(100);
    }
    b.act(Action::Collect(vec![home.join("Projects/site"), home.join("Documents/notes.txt")], true));
    assert_eq!(b.app(|a| a.sh.collected.len()), 4, "one in it already isn't put in twice");
    b.act(Action::Go(id, Place::Collection));
    b.settled();
    b.key(Modifiers::COMMAND, Key::Num2);
    b.wait(400);
    b.shot("g03-collection");

    // copied: the second notes.txt gets a number, said beforehand
    let set = |b: &mut Bench, to: &Path| {
        let to = to.to_string_lossy().into_owned();
        b.app(|a| {
            let Some(Dialog::Collection { dest, .. }) = &mut a.dialog else { panic!("no question") };
            *dest = to;
        });
        b.wait(350);
    };
    b.h.get_by_label("Copy to…").click();
    b.wait(350);
    b.shot("g04-copy");
    set(&mut b, &home.join("Projects/site/in"));
    b.shot("g05-inside-itself");
    set(&mut b, &into);
    b.shot("g06-copy-named");
    b.h.get_by_label("Copy").click();
    b.until("copied", |a| a.dialog.is_none() && a.sh.jobs.is_empty());
    let read = |n: &str| std::fs::read_to_string(into.join(n)).unwrap_or_else(|e| format!("{n}: {e}"));
    assert_eq!((read("notes.txt").as_str(), read("notes (1).txt").as_str()), ("from documents", "from downloads"));
    assert!(into.join("photo-1.jpg").is_file() && into.join("site/index.html").is_file());

    // again, replacing what is there: both notes are there after it, not only the second
    std::fs::write(into.join("notes.txt"), "old").unwrap();
    std::fs::remove_file(into.join("notes (1).txt")).unwrap();
    b.h.get_by_label("Copy to…").click();
    b.wait(200);
    set(&mut b, &into);
    b.h.get_by_label("Copy").click();
    b.until("asked", |a| matches!(a.dialog, Some(Dialog::Conflict { .. })));
    // (it slides into place first)
    b.wait(500);
    b.h.get_by_label("Replace all").click();
    b.wait(300);
    b.shot("g07-there-already");
    b.h.get_by_label("Go on").click();
    b.until("replaced", |a| a.dialog.is_none() && a.sh.jobs.is_empty());
    assert_eq!((read("notes.txt").as_str(), read("notes (1).txt").as_str()), ("from documents", "from downloads"));

    // into one archive, named
    b.h.get_by_label("Compress…").click();
    b.wait(200);
    set(&mut b, &into);
    b.app(|a| {
        let Some(Dialog::Collection { pack: Some((kinds, at, name)), .. }) = &mut a.dialog else { panic!("no archive") };
        *at = kinds.iter().position(|k| k.ext == "tar.gz").unwrap();
        *name = "All of it".into();
    });
    b.wait(300);
    b.shot("g08-compress");
    b.h.get_by_label("Compress").click();
    b.until("compressed", |a| a.dialog.is_none() && a.sh.jobs.is_empty());
    let l = std::process::Command::new("tar").arg("-tzf").arg(into.join("All of it.tar.gz")).output().unwrap();
    let l = String::from_utf8_lossy(&l.stdout).into_owned();
    for want in ["photo-1.jpg", "notes.txt", "notes (1).txt", "site/index.html"] {
        assert!(l.lines().any(|x| x.trim_start_matches("./") == want), "{want} in {l}");
    }
    assert!(!std::fs::read_dir(&into).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".strata-work")), "nothing left behind");

    // one renamed here goes along; one gone is said, and can be taken out
    b.act(Action::RenameDone(id, home.join("Documents/notes.txt"), "renamed.txt".into()));
    b.wait(300);
    assert!(b.app(|a| a.sh.collected.contains(&home.join("Documents/renamed.txt"))));
    std::fs::rename(home.join("Documents/renamed.txt"), home.join("Documents/notes.txt")).unwrap();
    b.act(Action::Reload);
    b.settled();
    b.wait(300);
    b.shot("g09-one-gone");
    b.h.get_by_label_contains("no longer there").click();
    b.wait(200);
    assert_eq!(b.app(|a| a.sh.collected.len()), 3);

    // side by side: the bar takes two rows, and the other folder is where it goes
    b.act(Action::Split);
    b.settled();
    b.wait(400);
    b.shot("g10-split");
    b.act(Action::Split);
    b.settled();

    // taken out again, and emptied: the files stay
    b.act(Action::Collect(vec![home.join("Projects/site")], false));
    b.h.get_by_label("Empty…").click();
    b.wait(300);
    b.shot("g11-empty");
    b.h.get_by_label("Empty it").click();
    b.wait(200);
    assert!(b.app(|a| a.sh.collected.is_empty()) && crate::gathered::all().is_empty());
    assert!(home.join("Pictures/photo-1.jpg").is_file() && home.join("Downloads/notes.txt").is_file());
    let _ = std::fs::remove_dir_all(&into);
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
    // (changed in a job, away from the window, and looked at again after (#492))
    {
        use std::os::unix::fs::PermissionsExt;
        b.h.get_by_label("Can be run as a program").click();
        b.settled();
        b.wait(300);
        let m = std::fs::metadata(pics.join("photo-2.jpg")).unwrap().permissions().mode();
        assert!(m & 0o100 != 0, "{m:o}");
        let seen = b.app(|a| if let Some(crate::app::Dialog::Properties(p)) = &a.dialog { p.rights.lock().unwrap().as_ref().map(|s| s.items[0].mode) } else { None });
        assert_eq!(seen, Some(m), "looked at again");
        std::fs::set_permissions(pics.join("photo-2.jpg"), std::fs::Permissions::from_mode(m & !0o111)).unwrap();
    }
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(100);

    // a song's tags, changed
    let song = home.join("Music/demo.mp3");
    b.act(Action::WriteTags(song.clone(), vec![Some("Night Song".into()), Some("The Band".into()), None, None, Some("3".into()), None, None, None], None));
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
    b.act(Action::Settings);
    b.wait(200);
    // (the keys are on their own page of Settings)
    b.h.get_by_role_and_label(egui::accesskit::Role::Tab, "Keys").click();
    b.wait(200);
    b.app(|a| a.sh.recording = Some("select_all"));
    b.wait(100);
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
    let kept = crate::marks::load_tabs().unwrap();
    assert_eq!(kept.tabs.len(), 2, "{kept:?}");
    assert_eq!(kept.front, 1);
    // (a split tab kept with both its sides (#102))
    b.act(Action::Split);
    b.wait(300);
    let kept = crate::marks::load_tabs().unwrap();
    assert!(kept.splits[1].is_some(), "{kept:?}");
    b.act(Action::Split);
    b.wait(300);

    // a camera plugged in: its photos copied into Pictures
    let cam = home.join("cam");
    std::fs::create_dir_all(cam.join("DCIM/100CAM")).unwrap();
    std::fs::copy(pics.join("photo-2.jpg"), cam.join("DCIM/100CAM/IMG_0001.jpg")).unwrap();
    let ctx = b.h.ctx.clone();
    b.app(|a| a.ask_drive(true, cam.clone(), &ctx));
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

/// 8.0.4's everyday things: a path step copied (and the folders above, Tab, Escape), copy to the
/// other side, the conflict question one by one, the copies list, the quick look's zoom, a closed
/// tab opened again
#[test]
#[ignore]
fn everyday() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    use egui::accesskit::Role;
    let pics = home.join("Pictures");
    let deep = home.join("Documents/Old stuff/2019/Trips/Summer in the mountains/Day one/Photos");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::create_dir_all(pics.join("Sorted/inside")).unwrap();
    // (a see-through picture, bigger than the quick look: a ring, stripes in it)
    let img = image::RgbaImage::from_fn(1600, 1200, |x, y| {
        let (dx, dy) = (x as f32 - 800.0, y as f32 - 600.0);
        let d = (dx * dx + dy * dy).sqrt();
        if (300.0..520.0).contains(&d) { image::Rgba([if (x / 8) % 2 == 0 { 240 } else { 40 }, 120, 200, 255]) } else { image::Rgba([0, 0, 0, 0]) }
    });
    img.save(pics.join("clear.png")).unwrap();
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();

    // a deep folder: the first steps make way ("…"); a step right-clicked, its path copied there
    b.go(&deep);
    b.wait(200);
    b.shot("q01-deep-path");
    b.h.get_by_role_and_label(Role::Link, "Day one").click_secondary();
    b.wait(200);
    b.shot("q02-step-menu");
    b.h.get_by_label("Copy path").click();
    b.until("the path was copied", |a| a.sh.toast.as_ref().is_some_and(|t| t.text.contains("Day one")));
    assert_eq!(crate::clip::test_text(), Some(deep.parent().unwrap().to_string_lossy().into_owned()));
    assert_eq!(b.here(), deep, "copying a step's path doesn't go there");
    b.wait(200);
    b.shot("q03-copied");
    b.h.get_by_label("The folders above").click();
    b.wait(250);
    b.shot("q04-folders-above");
    // (the side bar has a Documents too: the one in the list)
    b.h.query_all_by_label("Documents").find(|n| n.rect().top() < 120.0 && n.rect().left() > 290.0).expect("Documents in the list").click();
    b.settled();
    assert_eq!(b.here(), home.join("Documents"));

    // Ctrl+L: Tab completes a folder; several: listed; Escape goes back, the selection kept
    b.go(&home);
    b.click(b.at("Music"));
    assert_eq!(b.selected(), ["Music"]);
    b.key(Modifiers::COMMAND, Key::L);
    b.wait(100);
    b.type_text("~/Mu");
    b.hooked_key(Key::Tab);
    assert_eq!(b.typed_path().as_deref(), Some("~/Music/"));
    b.type_text("ni");
    b.hooked_key(Key::Tab);
    assert_eq!(b.typed_path().as_deref(), Some("~/Music/Night Drive/"), "any case");
    b.key(Modifiers::COMMAND, Key::A);
    b.type_text("~/P");
    b.hooked_key(Key::Tab);
    b.wait(150);
    assert_eq!(b.typed_path().as_deref(), Some("~/P"));
    assert_eq!(b.app(|a| a.tabs[0].panes[0].completions.clone()), ["Pictures", "Projects"]);
    b.shot("q05-tab-several");
    b.hooked_key(Key::Escape);
    b.wait(100);
    assert_eq!(b.typed_path(), None);
    assert_eq!(b.here(), home, "Escape doesn't go anywhere");
    assert_eq!(b.selected(), ["Music"], "…and leaves the selection");

    // side by side: copy to the other side, asked first; the clipboard kept; shown there after
    b.go(&pics);
    b.click(b.at("logo.svg"));
    b.key(Modifiers::COMMAND, Key::C);
    b.key(Modifiers::NONE, Key::F3);
    b.settled();
    b.go(&pics.join("Sorted"));
    b.key(Modifiers::NONE, Key::Tab);
    b.wait(100);
    assert_eq!(b.app(|a| a.active()), (0, 0));
    b.click(b.at("photo-1.jpg"));
    b.button(b.at("photo-2.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(b.selected(), ["photo-1.jpg", "photo-2.jpg"]);
    b.right_click(b.at("photo-2.jpg"));
    b.wait(250);
    b.shot("q06-other-side-menu");
    b.h.get_by_label("Copy to the other side…").click();
    b.wait(250);
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::SendOver { .. }))));
    b.shot("q07-asked");
    b.key(Modifiers::NONE, Key::Enter);
    b.settled();
    b.wait(200);
    assert!(pics.join("Sorted/photo-1.jpg").is_file() && pics.join("Sorted/photo-2.jpg").is_file() && pics.join("photo-1.jpg").is_file());
    assert_eq!(b.app(|a| a.sh.clip.paths.clone()), [pics.join("logo.svg")], "the clipboard is kept");
    let there: Vec<String> = b.app(|a| a.tabs[0].panes[1].selection().into_iter().map(|e| e.name).collect());
    assert_eq!(there, ["photo-1.jpg", "photo-2.jpg"], "shown on the other side");
    b.shot("q08-sent");

    // again, with photo-3: two are there now (one of them a different picture): each its own answer
    std::fs::copy(pics.join("photo-4.jpg"), pics.join("Sorted/photo-1.jpg")).unwrap();
    b.button(b.at("photo-3.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    b.key(Modifiers::SHIFT, Key::F5);
    b.wait(150);
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(300);
    assert_eq!(b.app(|a| match &a.dialog { Some(Dialog::Conflict { clashes, .. }) => clashes.len(), _ => 0 }), 2);
    b.until("both pictures are shown", |a| a.sh.thumbs.ready() >= 4);
    b.wait(300);
    b.shot("q09-conflict");
    b.app(|a| {
        if let Some(Dialog::Conflict { clashes, .. }) = &mut a.dialog {
            clashes[0].choice = crate::ops::Conflict::Replace;
            clashes[1].choice = crate::ops::Conflict::Skip;
        }
    });
    b.wait(250);
    b.shot("q10-conflict-picked");
    b.h.get_by_label("Go on").click();
    b.settled();
    let len = |p: &Path| std::fs::metadata(p).unwrap().len();
    assert_eq!(len(&pics.join("Sorted/photo-1.jpg")), len(&pics.join("photo-1.jpg")), "replaced");
    assert!(pics.join("Sorted/photo-3.jpg").is_file() && !pics.join("Sorted/photo-2 (1).jpg").exists());

    // the copies list: one paused on its way, one that failed, the ones done
    let big = home.join("Videos/big.bin");
    std::fs::File::create(&big).unwrap().set_len(512 << 20).unwrap();
    let ctx = b.h.ctx.clone();
    // (held to a speed: on one drive a copy is there at once, with nothing to stop)
    crate::ops::LIMIT.store(64 << 20, std::sync::atomic::Ordering::Relaxed);
    b.app(|a| {
        let j = crate::ops::transfer(&ctx, vec![big.clone()], home.join("Downloads"), crate::ops::Conflict::KeepBoth, false);
        j.paused.store(true, std::sync::atomic::Ordering::Relaxed);
        a.sh.jobs.push(j);
    });
    crate::ops::LIMIT.store(0, std::sync::atomic::Ordering::Relaxed);
    b.act(Action::Transfer { sources: vec![pics.join("Sorted")], dest: pics.join("Sorted/inside"), moving: false });
    b.until("the failed copy ended", |a| a.sh.finished.iter().any(|f| f.error.is_some()));
    b.wait(1200);
    b.h.get_by_label("All the work going on, and the copies done").click();
    b.wait(300);
    b.shot("q11-copies-list");
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel").click();
    b.until("the big copy stopped", |a| a.sh.jobs.is_empty());
    assert!(!home.join("Downloads/big.bin").exists(), "a stopped copy leaves nothing half done");
    b.app(|a| a.sh.jobs_open = true);
    b.wait(300);
    b.shot("q12-copies-done");
    b.app(|a| a.sh.jobs_open = false);
    std::fs::remove_file(&big).unwrap();

    // the quick look: checks behind a see-through picture, its own pixels, dragged about
    b.key(Modifiers::NONE, Key::F3);
    b.settled();
    b.click(b.at("clear.png"));
    b.app(|a| a.sh.settings.look_checker = true);
    b.key(Modifiers::NONE, Key::Space);
    b.until("the picture is read", |a| a.preview.as_ref().is_some_and(|p| matches!(p.shown, crate::preview::Shown::Picture { .. })));
    b.wait(300);
    b.shot("q13-look-checks");
    b.key(Modifiers::NONE, Key::Num1);
    b.wait(300);
    assert_eq!(b.app(|a| a.preview.as_ref().unwrap().zoom), Some(1.0));
    b.shot("q14-look-own-pixels");
    b.drag(pos2(550.0, 360.0), pos2(750.0, 460.0), PointerButton::Primary);
    b.wait(200);
    assert!(b.app(|a| a.preview.as_ref().unwrap().pan.length() > 50.0));
    b.shot("q15-look-dragged");
    b.key(Modifiers::NONE, Key::Num0);
    assert_eq!(b.app(|a| a.preview.as_ref().unwrap().zoom), None);
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    // (three selected: the arrows go through those only, the selection kept; the zoom kept too)
    b.click(b.at("photo-1.jpg"));
    b.button(b.at("photo-3.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    b.button(b.at("photo-5.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    b.app(|a| a.sh.settings.look_keep_zoom = true);
    b.key(Modifiers::NONE, Key::Space);
    b.wait(200);
    let shown = |b: &Bench| b.app(|a| a.preview.as_ref().map(|p| p.entry.name.clone()).unwrap_or_default());
    assert_eq!(shown(&b), "photo-5.jpg", "the one clicked last");
    b.key(Modifiers::NONE, Key::Num1);
    b.key(Modifiers::NONE, Key::ArrowLeft);
    b.wait(300);
    assert_eq!(shown(&b), "photo-3.jpg", "photo-4 is passed by");
    assert_eq!(b.selected().len(), 3, "the selection is kept");
    assert_eq!(b.app(|a| a.preview.as_ref().unwrap().zoom), Some(1.0), "the zoom is kept");
    b.shot("q16-look-the-selected");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);

    // a closed tab opened again: its folder and what was selected
    b.key(Modifiers::COMMAND, Key::T);
    b.settled();
    b.go(&home.join("Music"));
    b.click(b.at("demo.mp3"));
    b.key(Modifiers::COMMAND, Key::W);
    b.wait(200);
    assert_eq!(b.app(|a| (a.tabs.len(), a.sh.closed)), (1, 1));
    b.key(Modifiers::COMMAND, Key::T);
    b.settled();
    b.right_click(pos2(190.0 + 60.0, 46.0 + 15.0));
    b.wait(250);
    b.shot("q17-tab-menu");
    b.close_menus();
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    b.settled();
    b.wait(200);
    assert_eq!(b.here(), home.join("Music"));
    assert_eq!(b.selected(), ["demo.mp3"]);
    assert_eq!(b.app(|a| (a.tabs.len(), a.sh.closed)), (3, 0));
    b.shot("q18-reopened");

    // Settings → Files: the quick look's two
    b.key(Modifiers::COMMAND, Key::Comma);
    b.wait(250);
    b.h.get_by_role_and_label(Role::Tab, "Files").click();
    b.wait(250);
    b.h.get_by_label("Keep the zoom from photo to photo").scroll_to_me();
    b.wait(250);
    b.shot("q19-settings-files");
}

/// what is typed and shown stays true while files change under it: a song's tags with the song
/// written to, gone and back (#866, #868, #869), what fills a folder with one that can't be read
/// (#849), a kept search that leaves the setting alone (#885), a drive's program never run by
/// Enter, and a window for presenting (run: --ignored kept_true)
#[test]
#[ignore]
fn kept_true() {
    use crate::app::Dialog;
    use std::os::unix::fs::PermissionsExt;
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let song = home.join("Music/demo.mp3");
    let mut b = Bench::new(1100.0, 760.0, &out);
    b.wait(200);
    b.settled();
    let tag = |k: usize, v: &str| { let mut t = vec![None; 8]; t[k] = Some(v.to_string()); t };
    crate::tags::write(&song, &[Some("First".into()), Some("Band".into()), None, None, None, None, None, None], &|| false).unwrap();
    b.act(Action::Properties(vec![crate::dir::entry_of(&song).unwrap()]));
    fn form(a: &mut App) -> Option<&mut crate::tags::Form> {
        match &mut a.dialog { Some(Dialog::Properties(p)) => p.tags.as_mut()?.as_mut().ok(), _ => None }
    }
    b.app(|a| if let Some(Dialog::Properties(p)) = &mut a.dialog { p.tab = 3 });
    b.until("the tags were read", |a| form(a).is_some());
    b.app(|a| form(a).unwrap().values[0] = "Typed".into());
    // another app writes the artist, then the title too
    crate::tags::write(&song, &tag(1, "New band"), &|| false).unwrap();
    b.until("the artist came, the title typed stays", |a| form(a).is_some_and(|f| f.values[1] == "New band" && f.values[0] == "Typed" && f.clash[0].is_none()));
    crate::tags::write(&song, &tag(0, "Theirs"), &|| false).unwrap();
    b.until("both changed the title: said", |a| form(a).is_some_and(|f| f.values[0] == "Typed" && f.clash[0].as_deref() == Some("Theirs")));
    b.wait(200);
    b.shot("r01-clash");
    // gone, and back
    let away = home.join("Music/away.mp3");
    std::fs::rename(&song, &away).unwrap();
    b.until("it is said to be gone", |a| matches!(&a.dialog, Some(Dialog::Properties(p)) if p.away.is_some()));
    b.wait(200);
    b.shot("r02-gone");
    b.h.get_by_label("Save the tags").click();
    b.wait(200);
    assert!(b.app(|a| a.sh.jobs.is_empty()) && !song.exists(), "nothing can be done to it");
    std::fs::rename(&away, &song).unwrap();
    b.until("it is back", |a| matches!(&a.dialog, Some(Dialog::Properties(p)) if p.away.is_none()));
    assert!(b.app(|a| form(a).is_some_and(|f| f.values[0] == "Typed")));
    b.h.get_by_label("Save the tags").click();
    b.until("saved, and no clash left", |a| a.sh.jobs.is_empty() && form(a).is_some_and(|f| f.clash[0].is_none() && f.changes().iter().all(|c| c.is_none())));
    let t = crate::tags::read(&song).unwrap();
    assert_eq!((t[0].as_str(), t[1].as_str()), ("Typed", "New band"));
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);

    // what fills a folder, one in it shut
    let d = home.join("Filled");
    std::fs::create_dir_all(d.join("open/shut")).unwrap();
    std::fs::write(d.join("open/a.bin"), vec![1u8; 300_000]).unwrap();
    std::fs::write(d.join("b.mp4"), vec![1u8; 200_000]).unwrap();
    std::fs::set_permissions(d.join("open/shut"), std::fs::Permissions::from_mode(0)).unwrap();
    let survey = crate::tidy::survey(d.clone(), b.h.ctx.clone());
    b.app(|a| a.dialog = Some(Dialog::Fills { pane: a.active(), dir: d.clone(), survey, into: Vec::new() }));
    b.until("measured", |a| matches!(&a.dialog, Some(Dialog::Fills { survey, .. }) if survey.got.lock().unwrap().is_some()));
    b.wait(300);
    b.shot("r03-partial");
    std::fs::set_permissions(d.join("open/shut"), std::fs::Permissions::from_mode(0o700)).unwrap();
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);

    // a kept search that looks only in its folder: the setting stays
    b.app(|a| a.sh.searches = vec![crate::search::Saved { name: "Here only".into(), dir: home.clone(), text: "photo".into(), filters: Default::default(), below: false }]);
    assert!(b.app(|a| a.sh.settings.deep_search));
    let id = b.app(|a| a.active());
    b.act(Action::RunSearch(id, 0));
    b.wait(700);
    assert!(b.app(|a| a.sh.settings.deep_search && a.tabs[0].panes[0].search.is_none() && a.tabs[0].panes[0].shown.is_empty()));
    b.act(Action::ClearSearch(id));
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
    b.key(Modifiers::COMMAND, Key::F);
    b.type_text("photo");
    b.until("the next one looks inside again", |a| a.tabs[0].panes[0].search.as_ref().is_some_and(|s| s.done) && !a.tabs[0].panes[0].shown.is_empty());
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);

    // a drive's own program: Enter isn't a yes
    let prog = home.join("autorun.sh");
    std::fs::write(&prog, format!("#!/bin/sh\ntouch '{}'\n", home.join("it-ran").display())).unwrap();
    b.app(|a| a.dialog = Some(Dialog::Autorun { program: prog.clone() }));
    b.wait(200);
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(400);
    b.shot("r04-program");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(400);
    assert!(b.app(|a| a.dialog.is_none()) && !home.join("it-ran").exists());

    // a window for presenting: no previews, the setting left on
    let ready = b.app(|a| { a.sh.presenting = true; a.sh.thumbs.ready() });
    b.go(&home.join("Videos"));
    b.wait(1200);
    assert!(b.app(|a| a.sh.settings.previews && a.sh.thumbs.ready() == ready), "none is made");
    b.go(&home.join("Pictures"));
    b.wait(400);
    b.shot("r05-presenting");
}

/// 8.0.4's searches and sides: a search narrowed by kind and date, kept in the side bar and run
/// again; two folders compared (and looked inside); the line between them dragged
#[test]
#[ignore]
fn searches_and_sides() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let pics = home.join("Pictures");
    let backup = pics.join("Backup");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::copy(pics.join("photo-1.jpg"), backup.join("photo-1.jpg")).unwrap();
    // (the same size, a byte changed; and one cut short)
    let mut b2 = std::fs::read(pics.join("photo-2.jpg")).unwrap();
    let mid = b2.len() / 2;
    b2[mid] ^= 0xff;
    std::fs::write(backup.join("photo-2.jpg"), &b2).unwrap();
    let b3 = std::fs::read(pics.join("photo-3.jpg")).unwrap();
    std::fs::write(backup.join("photo-3.jpg"), &b3[..b3.len() / 2]).unwrap();
    std::fs::write(backup.join("only in the backup.txt"), "x").unwrap();
    let before: Vec<(String, u64)> = std::fs::read_dir(&backup).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len())).collect();
    let mut b = Bench::new(1100.0, 720.0, &out);
    b.wait(200);
    b.settled();

    // a search from home: "photo", narrowed to pictures from the last 7 days
    b.key(Modifiers::COMMAND, Key::F);
    b.type_text("photo");
    b.wait(600);
    b.h.get_by_label("Narrow it: kind, date, size").click();
    b.wait(250);
    b.shot("s01-narrow");
    b.app(|a| {
        let p = &mut a.tabs[0].panes[0];
        p.filters = crate::search::Filters { kind: 2, when: 2, size: 0 };
    });
    b.close_menus();
    b.until("the search found them", |a| a.tabs[0].panes[0].search.as_ref().is_some_and(|s| s.done && s.filters.kind == 2));
    b.wait(400);
    let found: Vec<String> = b.app(|a| a.tabs[0].panes[0].shown.iter().map(|&i| a.tabs[0].panes[0].entries[i].name.clone()).collect());
    assert!(found.iter().all(|n| n.starts_with("photo-") && n.ends_with(".jpg")) && found.len() >= 6, "{found:?}");
    b.shot("s02-narrowed");
    // (kept by name in the side bar, cleared, then run again from there)
    b.h.get_by_label("Keep this search…").click();
    b.wait(250);
    b.shot("s03-keep");
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(250);
    let name = b.app(|a| a.sh.searches.first().map(|s| s.name.clone())).expect("kept");
    assert!(name.starts_with("“photo”, pictures, the last 7 days in "), "{name}");
    b.h.get_by_label("Clear").click();
    b.wait(250);
    assert!(b.app(|a| a.tabs[0].panes[0].filter.is_empty() && !a.tabs[0].panes[0].filters.any()));
    b.go(&home.join("Music"));
    b.h.get_by_label(&name).click();
    b.until("the kept search ran again", |a| a.tabs[0].panes[0].search.as_ref().is_some_and(|s| s.done && s.query == "photo"));
    b.wait(300);
    assert_eq!(b.here(), home);
    b.shot("s04-run-again");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(200);
    assert!(!b.app(|a| a.tabs[0].panes[0].filters.any()), "Escape takes the filters off too");

    // two sides compared: Pictures and its backup
    b.go(&pics);
    b.key(Modifiers::NONE, Key::F3);
    b.settled();
    b.go(&backup);
    b.h.get_by_label("Menu").click();
    b.wait(200);
    b.h.get_by_label("Compare the two sides").click();
    b.wait(400);
    let diffs = |b: &Bench, p: usize| b.app(|a| a.tabs[0].panes[p].diffs.clone());
    use crate::compare::Diff;
    let (l, r) = (diffs(&b, 0), diffs(&b, 1));
    assert_eq!(l.get(&pics.join("photo-3.jpg")), Some(&Diff::Size));
    assert_eq!(l.get(&pics.join("photo-4.jpg")), Some(&Diff::Only));
    assert_eq!(r.get(&backup.join("only in the backup.txt")), Some(&Diff::Only));
    assert!(l.get(&pics.join("photo-1.jpg")).is_none() && l.get(&pics.join("photo-2.jpg")).is_none(), "same size: not marked without looking inside");
    b.close_menus();
    b.wait(300);
    b.shot("s05-compared");
    b.h.get_by_label("Menu").click();
    b.wait(200);
    b.h.get_by_label("…and look inside same-size files").click();
    b.until("the same-size files were looked into", |a| a.tabs[0].compare.as_ref().and_then(|c| c.check.as_ref()).is_some_and(|k| k.finished.load(std::sync::atomic::Ordering::Relaxed)));
    b.close_menus();
    b.wait(300);
    assert_eq!(diffs(&b, 0).get(&pics.join("photo-2.jpg")), Some(&Diff::Inside));
    assert!(diffs(&b, 0).get(&pics.join("photo-1.jpg")).is_none(), "the same inside");
    b.shot("s06-looked-inside");
    // (nothing on either side changed)
    let after: Vec<(String, u64)> = std::fs::read_dir(&backup).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len())).collect();
    assert_eq!(before, after);

    // the line between them dragged; a double-click puts it back
    b.drag(pos2(641.0, 400.0), pos2(480.0, 400.0), PointerButton::Primary);
    b.wait(300);
    let share = b.app(|a| a.tabs[0].split);
    assert!(share < 0.4, "{share}");
    b.shot("s07-wider-right");
    let line = pos2(190.0 + ((902.0 - 8.0) * share).round() + 4.0, 400.0);
    b.h.event(Event::PointerMoved(line));
    b.h.step();
    // (the bench takes one press or let-go a frame, a quarter second apart: a double-click's
    // time stretched to fit)
    b.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    for pressed in [true, false, true, false] {
        b.h.event(Event::PointerButton { pos: line, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    b.wait(200);
    b.wait(200);
    assert_eq!(b.app(|a| a.tabs[0].split), 0.5);
}

/// 8.0.4's tabs: many open (the row slides, the one in front kept in sight), one pinned, one
/// dragged to another place, and the list of them searched
#[test]
#[ignore]
fn many_tabs() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(900.0, 560.0, &out);
    b.wait(200);
    b.settled();
    for d in ["Documents", "Downloads", "Music", "Pictures", "Projects", "Videos", "Pictures/Backup"] {
        let p = home.join(d);
        std::fs::create_dir_all(&p).unwrap();
        b.act(Action::NewTab(Place::Dir(p)));
        b.wait(60);
    }
    b.settled();
    assert_eq!(b.app(|a| (a.tabs.len(), a.tab)), (8, 7));
    b.shot("t01-slid-to-the-last");
    // (the one in front is in sight: its tab is inside the row)
    let r = b.h.get_by_role_and_label(egui::Role::Tab, "Backup").rect();
    assert!(r.right() <= 900.0 - 8.0 - 68.0 + 1.0, "{r:?}");
    // pinned from its menu: to the front, no close button
    b.h.get_by_role_and_label(egui::Role::Tab, "Music").click_secondary();
    b.wait(200);
    b.shot("t02-tab-menu");
    b.h.get_by_label("Pin the tab").click();
    b.wait(300);
    let titles = |b: &Bench| b.app(|a| a.tabs.iter().map(|t| (t.panes[t.active].place.title(), t.pinned)).collect::<Vec<_>>());
    assert_eq!(titles(&b)[0], ("Music".to_string(), true));
    b.shot("t03-pinned");
    // dragged: Downloads put before Home, even dropped on the pinned one (it stays after it)
    b.act(Action::SwitchTab(0));
    b.wait(300);
    let (from, to) = (b.h.get_by_role_and_label(egui::Role::Tab, "Downloads").rect().center(), b.h.get_by_role_and_label(egui::Role::Tab, "Music").rect().left_center() + vec2(4.0, 0.0));
    b.drag(from, to, PointerButton::Primary);
    b.wait(300);
    let names: Vec<String> = titles(&b).into_iter().map(|x| x.0).collect();
    assert_eq!(names.iter().position(|n| n == "Downloads"), Some(1), "{names:?}");
    assert_eq!(names[0], "Music");
    assert_eq!(b.app(|a| a.tab), 0, "the one in front stays in front");
    // the list, searched: "back" and Enter
    b.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A);
    b.wait(250);
    assert!(b.app(|a| a.sh.tab_list));
    b.shot("t04-list");
    b.type_text("back");
    b.wait(250);
    b.shot("t05-list-found");
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(300);
    assert!(b.app(|a| !a.sh.tab_list));
    assert_eq!(b.app(|a| a.tabs[a.tab].panes[0].place.title()), "Backup");
    b.shot("t06-went-there");
    // (a pinned one closed and opened again: pinned still)
    b.act(Action::CloseTab(0));
    b.wait(200);
    b.act(Action::ReopenTab);
    b.wait(300);
    assert_eq!(titles(&b)[0], ("Music".to_string(), true));
}

/// 8.0.4's picture paste: a picture on the clipboard (with see-through parts) saved as a file,
/// its name taken already first
#[test]
#[ignore]
fn paste_picture() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let dir = home.join("Downloads");
    std::fs::write(dir.join("Screenshot.png"), "taken").unwrap();
    // (a gradient with a see-through hole, as a PNG on the clipboard)
    let mut img = image::RgbaImage::from_fn(320, 200, |x, y| image::Rgba([(x * 255 / 320) as u8, (y * 255 / 200) as u8, 180, 255]));
    for y in 60..140 {
        for x in 110..210 {
            img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    crate::clip::set_test_image(Some(png.into_inner()));
    let mut b = Bench::new(1000.0, 680.0, &out);
    b.wait(200);
    b.settled();
    b.go(&dir);
    b.key(Modifiers::COMMAND, Key::V);
    b.wait(300);
    assert!(b.app(|a| matches!(a.dialog, Some(Dialog::PastePicture { .. }))));
    // (a name that's there: Save can't be pressed until another is picked)
    b.app(|a| {
        if let Some(Dialog::PastePicture { name, .. }) = &mut a.dialog {
            *name = "Screenshot".into();
        }
    });
    b.wait(250);
    b.shot("p01-name-taken");
    b.key(Modifiers::NONE, Key::Enter);
    b.wait(200);
    assert!(b.app(|a| a.dialog.is_some()), "Enter does nothing while the name is taken");
    b.h.get_by_label("Use a free name").click();
    b.wait(200);
    b.h.get_by_label("WebP").click();
    b.wait(200);
    b.shot("p02-free-name-webp");
    b.h.get_by_label("Save").click();
    b.until("the picture was saved", |a| a.dialog.is_none() && a.picture_rx.is_none());
    b.wait(400);
    let saved = dir.join("Screenshot (1).webp");
    let back = image::open(&saved).expect("saved").to_rgba8();
    assert_eq!(back, img, "the same pixels, see-through ones too");
    assert_eq!(std::fs::read_to_string(dir.join("Screenshot.png")).unwrap(), "taken", "the other one untouched");
    assert!(b.app(|a| a.tabs[0].panes[0].selection().iter().any(|e| e.path == saved)), "the new one is selected");
    b.shot("p03-saved");
    crate::clip::set_test_image(None);
}

/// Strata as another app's file chooser: its filter, a file opened is the one picked; saving,
/// a name that is there already asked about first (run: --ignored picking) (#116)
#[test]
#[ignore]
fn picking() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let pics = home.join("Pictures");
    std::fs::write(pics.join("notes.txt"), "not a picture").unwrap();
    let answer = home.join("pick-answer.json");
    let _ = std::fs::remove_file(&answer);
    let ask = crate::chooser::Ask { title: "Open photo".into(), accept: "Open".into(), multiple: false, filters: vec![("Pictures".into(), vec![(0, "*.jpg".into()), (1, "image/png".into())])], current: Some(0), answer: answer.clone(), folder: Some(pics.clone()), ..Default::default() };
    let mut b = Bench::new(1000.0, 680.0, &out);
    b.wait(100);
    b.app(|a| a.pick = Some(crate::app::Pick::new(ask.clone())));
    b.go(&pics);
    let shown: Vec<String> = b.app(|a| a.tabs[0].panes[0].shown.iter().map(|&i| a.tabs[0].panes[0].entries[i].name.clone()).collect());
    assert!(shown.contains(&"photo-1.jpg".to_string()) && shown.contains(&"sticker.png".to_string()), "{shown:?}");
    assert!(!shown.iter().any(|n| n == "notes.txt" || n == "logo.svg"), "the app's filter: {shown:?}");
    b.shot("k01-open");
    b.h.get_by_label("Open").click();
    b.wait(100);
    assert!(b.app(|a| a.pick.as_ref().unwrap().said.is_some()), "nothing picked: said");
    let e = crate::dir::entry_of(&pics.join("photo-2.jpg")).unwrap();
    b.act(Action::Open((0, 0), vec![e]));
    b.wait(100);
    let got = std::fs::read_to_string(&answer).expect("answered");
    assert!(got.contains("photo-2.jpg") && got.contains("\"filter\":0"), "{got}");
    // saving: a name there already is asked about first
    let _ = std::fs::remove_file(&answer);
    let save = crate::chooser::Ask { title: "Save photo".into(), accept: "Save".into(), save: true, name: "photo-3.jpg".into(), answer: answer.clone(), folder: Some(pics.clone()), ..Default::default() };
    b.app(|a| a.pick = Some(crate::app::Pick::new(save.clone())));
    b.wait(150);
    b.h.get_by_label("Save").click();
    b.wait(150);
    b.shot("k02-save-there");
    assert!(!answer.exists(), "asked first");
    // (the second half of a double click on Save: not an answer to the question)
    b.h.get_by_label("Replace").click();
    b.wait(60);
    assert!(!answer.exists(), "a double click replaces nothing");
    // (another folder: the question is gone, the button saves again)
    b.go(&home.join("Documents"));
    b.wait(100);
    assert!(b.app(|a| a.pick.as_ref().unwrap().replace.is_none()));
    b.go(&pics);
    b.h.get_by_label("Save").click();
    b.wait(100);
    std::thread::sleep(std::time::Duration::from_millis(800));
    b.wait(100);
    b.h.get_by_label("Replace").click();
    b.wait(150);
    let said = b.app(|a| a.pick.as_ref().and_then(|p| p.said.clone()));
    let got = std::fs::read_to_string(&answer).unwrap_or_else(|_| panic!("answered: {said:?}"));
    assert!(got.contains("photo-3.jpg"), "{got}");
    // a program, from an app known by name: both said; a folder that isn't yours: not saved in
    let _ = std::fs::remove_file(&answer);
    let apps = home.join(".local/share/applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(apps.join("web.desktop"), "[Desktop Entry]\nName=Web Browser\n").unwrap();
    let prog = crate::chooser::Ask { name: "invoice.pdf.sh".into(), app: "web".into(), ..save.clone() };
    b.app(|a| a.pick = Some(crate::app::Pick::new(prog.clone())));
    b.wait(150);
    b.shot("k03-program");
    b.app(|a| a.pick.as_mut().unwrap().name = "a picture from the web, 2026.jpeg".into());
    b.wait(100);
    b.shot("k04-save");
    b.go(std::path::Path::new("/usr"));
    b.h.get_by_label("Save").click();
    b.wait(100);
    assert!(b.app(|a| a.pick.as_ref().unwrap().said.as_deref().is_some_and(|s| s.contains("can't save in this folder"))) && !answer.exists());
    b.app(|a| a.pick.as_mut().unwrap().name = "a/b".into());
    b.go(&pics);
    b.h.get_by_label("Save").click();
    b.wait(100);
    assert!(b.app(|a| a.pick.as_ref().unwrap().said.is_some()) && !answer.exists(), "no paths as names");
    // (a narrow window (a tile): the name over the buttons, nothing on top of anything)
    let mut n = Bench::new(620.0, 560.0, &out);
    n.wait(100);
    let both = crate::chooser::Ask { save: true, name: "photo.jpg".into(), ..ask.clone() };
    n.app(|a| a.pick = Some(crate::app::Pick::new(both.clone())));
    n.go(&pics);
    n.shot("k05-narrow");
    let spots: Vec<egui::Rect> = ["Name", "New folder", "Cancel", "Open"].iter().map(|l| n.h.get_by_label(l).rect()).collect();
    for (i, a) in spots.iter().enumerate() {
        for b in &spots[i + 1..] {
            assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{spots:?}");
        }
    }
    // (an app with questions of its own: answered here, given back (#822))
    let _ = std::fs::remove_file(&answer);
    let asks = crate::chooser::Ask { choices: vec![("enc".into(), "Encoding".into(), vec![("utf8".into(), "UTF-8".into()), ("latin".into(), "Latin-1".into())], "utf8".into()), ("ro".into(), "Open read-only".into(), vec![], "false".into())], ..ask.clone() };
    n.app(|a| a.pick = Some(crate::app::Pick::new(asks.clone())));
    n.wait(100);
    n.h.get_by_label("Open read-only").click();
    n.wait(100);
    n.shot("k06-questions");
    let e = crate::dir::entry_of(&pics.join("photo-2.jpg")).unwrap();
    n.act(Action::Open((0, 0), vec![e]));
    n.wait(100);
    let got = std::fs::read_to_string(&answer).expect("answered");
    assert!(got.contains(r#""choices":["utf8","true"]"#), "{got}");
    drop(n);
    std::fs::remove_file(apps.join("web.desktop")).unwrap();
    std::fs::remove_file(pics.join("notes.txt")).unwrap();
}

/// the right-click menus, each pictured: a file's, a folder's, several things', the empty part's,
/// a menu inside a menu, the trash's, the side bar's, the tabs' and the window's own; in a square
/// style and a round one, and in a window too small for them (run: --ignored menus)
#[test]
#[ignore]
fn menus() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let only_first = std::env::var_os("STRATA_MENUS_FIRST").is_some();
    let mut b = Bench::new(1040.0, 860.0, &out);
    b.wait(200);
    b.settled();
    // (the styles are Monolith's: its palette has to be there)
    let state = home.join(".local/state/monolith");
    if !state.join("shell-palette.json").exists() && !state.join("next-palette.json").exists() {
        let role = |c: &str| format!("{{\"dark\":{{\"color\":\"{c}\"}},\"light\":{{\"color\":\"{c}\"}},\"default\":{{\"color\":\"{c}\"}}}}");
        let text = format!("{{\"mode\":\"dark\",\"colors\":{{\"surface\":{},\"surface_container_low\":{},\"surface_container_high\":{},\"on_surface\":{},\"on_surface_variant\":{},\"primary\":{},\"on_primary\":{},\"outline_variant\":{},\"error\":{}}}}}", role("#141218"), role("#1d1b20"), role("#2b2930"), role("#e6e0e9"), role("#cac4d0"), role("#d0bcff"), role("#381e72"), role("#49454f"), role("#f2b8b5"));
        std::fs::write(state.join("shell-palette.json"), text).unwrap();
        b.wait(1200);
    }
    let pics = home.join("Pictures");
    std::fs::create_dir_all(pics.join("Albums")).unwrap();
    b.go(&pics);
    // a file
    b.right_click(b.at("photo-2.jpg"));
    b.wait(300);
    b.shot("m01-file");
    if only_first {
        return;
    }
    // (every menu stays inside the window)
    let inside = |b: &Bench, what: &str| assert!(b.menus_inside(what) >= 1, "{what}: no menu is open");
    inside(&b, "a file's menu");
    // (a row that throws away, pointed at: lit in its own colour)
    b.h.get_by_label("Move to the trash").hover();
    b.wait(300);
    b.shot("m01b-danger-hover");
    // its menus inside
    for (label, shot) in [("Open with", "m02-open-with"), ("Convert to", "m03-convert-to"), ("Edit", "m04-edit"), ("Highlight", "m05-highlight"), ("Send to", "m06-send-to"), ("Compress to", "m07-compress-to")] {
        b.h.get_by_label(label).hover();
        b.wait(400);
        b.shot(shot);
        inside(&b, label);
    }
    b.close_menus();
    // a folder
    b.right_click(b.at("Albums"));
    b.wait(300);
    b.shot("m08-folder");
    inside(&b, "a folder's menu");
    b.h.get_by_label("Convert what is inside").hover();
    b.until("the folder was looked into", |a| a.sh.inside.as_ref().is_some_and(|i| i.found.is_some()));
    b.wait(400);
    b.shot("m08b-folder-inside");
    b.h.get_by_label("More").hover();
    b.wait(400);
    b.shot("m08c-folder-more");
    inside(&b, "a folder's More");
    b.close_menus();
    // several things
    b.click(b.at("photo-1.jpg"));
    b.button(b.at("photo-2.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    b.button(b.at("photo-3.jpg"), PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(b.selected().len(), 3);
    b.right_click(b.at("photo-3.jpg"));
    b.wait(300);
    b.shot("m09-several");
    b.close_menus();
    // the empty part of the folder
    let empty = pos2(b.size.x - 200.0, b.size.y - 330.0);
    b.right_click(empty);
    b.wait(300);
    b.shot("m10-background");
    b.h.get_by_label("New from a template").hover();
    b.wait(400);
    b.shot("m10b-templates");
    b.h.get_by_label("More").hover();
    b.wait(400);
    b.shot("m10c-more");
    b.h.get_by_label("Sort by").hover();
    b.wait(400);
    b.shot("m11-sort-by");
    inside(&b, "the folder's menu");
    b.close_menus();
    // at the window's bottom right corner: it opens where it fits
    b.right_click(pos2(b.size.x - 20.0, b.size.y - 44.0));
    b.wait(300);
    b.shot("m12-background-corner");
    inside(&b, "the folder's menu in the corner");
    b.close_menus();
    // the trash
    b.act(Action::Trash(vec![pics.join("photo-6.jpg")]));
    b.settled();
    let id = b.app(|a| a.active());
    b.act(Action::Go(id, Place::Trash));
    b.settled();
    b.right_click(b.at("photo-6.jpg"));
    b.wait(300);
    b.shot("m13-trash-item");
    b.close_menus();
    b.right_click(empty);
    b.wait(300);
    b.shot("m14-trash-background");
    b.close_menus();
    // the side bar: a place, a bookmark, the trash
    b.go(&pics);
    b.h.get_by_role_and_label(egui::Role::Link, "Projects").click_secondary();
    b.wait(300);
    b.shot("m15-side-bookmark");
    b.close_menus();
    b.h.get_by_role_and_label(egui::Role::Link, "Trash").click_secondary();
    b.wait(300);
    b.shot("m16-side-trash");
    b.close_menus();
    // a tab, and the window's own menu
    b.act(Action::NewTab(Place::Dir(home.join("Music"))));
    b.settled();
    b.h.get_by_role_and_label(egui::Role::Tab, "Music").click_secondary();
    b.wait(300);
    b.shot("m17-tab");
    b.close_menus();
    b.h.get_by_label("Menu").click();
    b.wait(300);
    b.h.get_by_label("Sort by").hover();
    b.wait(400);
    b.shot("m18-window-menu");
    inside(&b, "the window's menu");
    b.close_menus();
    let tab = b.app(|a| a.tab);
    b.act(Action::CloseTab(tab));
    b.settled();
    // the keys: down the rows, into a menu inside and back out
    b.right_click(b.at("photo-2.jpg"));
    b.wait(300);
    for _ in 0..2 {
        b.key(Modifiers::NONE, Key::ArrowDown);
    }
    b.key(Modifiers::NONE, Key::ArrowRight);
    b.wait(300);
    b.shot("m19-keys");
    b.close_menus();
    // a square style and a round one
    for (style, radius) in [("terminal", 7), ("concrete", 7), ("doodle", 7), ("cyberpunk", 7), ("material", 14), ("material", 3)] {
        let was = b.app(|a| a.sh.theme.clone());
        std::fs::write(home.join(".config/monolith/next.json"), format!("{{\"theme\":{{\"style\":\"{style}\",\"radius\":{radius}}}}}")).unwrap();
        b.until(&format!("the style {style} was taken up"), |a| a.sh.theme != was);
        b.wait(500);
        b.right_click(b.at("photo-2.jpg"));
        b.wait(300);
        b.h.get_by_label("Convert to").hover();
        b.wait(400);
        b.shot(&format!("m20-style-{style}-{radius}"));
        if style == "terminal" || style == "concrete" {
            assert_eq!(b.app(|a| a.sh.theme.radius), 0.0, "{style} is square");
        }
        b.close_menus();
    }
    // light colours
    let palette = ["shell-palette.json", "next-palette.json"].iter().map(|n| state.join(n)).find(|p| p.exists()).unwrap();
    let role = |d: &str, l: &str| format!("{{\"dark\":{{\"color\":\"{d}\"}},\"light\":{{\"color\":\"{l}\"}},\"default\":{{\"color\":\"{l}\"}}}}");
    let text = format!(
        "{{\"mode\":\"light\",\"colors\":{{\"surface\":{},\"surface_container_low\":{},\"surface_container_high\":{},\"on_surface\":{},\"on_surface_variant\":{},\"primary\":{},\"on_primary\":{},\"outline_variant\":{},\"error\":{}}}}}",
        role("#141218", "#fbf8f1"), role("#1d1b20", "#f3efe4"), role("#2b2930", "#e7e2d3"), role("#e6e0e9", "#1d1b16"), role("#cac4d0", "#5c584c"), role("#d0bcff", "#8a5a00"), role("#381e72", "#ffffff"), role("#49454f", "#cfc8b4"), role("#f2b8b5", "#b3261e")
    );
    let was = b.app(|a| a.sh.theme.clone());
    std::fs::write(&palette, text).unwrap();
    std::fs::write(home.join(".config/monolith/next.json"), "{\"theme\":{\"style\":\"material\",\"radius\":7,\"mode\":\"light\"}}").unwrap();
    b.until("the light colours were taken up", |a| a.sh.theme != was && !a.sh.theme.dark);
    b.wait(500);
    b.right_click(b.at("photo-2.jpg"));
    b.wait(300);
    b.h.get_by_label("Open with").hover();
    b.wait(400);
    b.shot("m21-light");
    b.close_menus();
    b.right_click(b.at("Albums"));
    b.wait(300);
    b.shot("m22-light-folder");
    b.close_menus();
    // everything one and a half times as big (a screen scaled 150%)
    b.h.ctx.set_zoom_factor(1.5);
    b.size /= 1.5;
    b.wait(300);
    b.right_click(b.at("photo-2.jpg"));
    b.wait(300);
    b.h.get_by_label("Open with").hover();
    b.wait(400);
    b.shot("m23-scale-150");
    inside(&b, "a file's menu at 150%");
    b.close_menus();
}

/// a window too small for the menu: all of it is still inside, and what is past the end scrolls
/// into reach (run: --ignored menus_small)
#[test]
#[ignore]
fn menus_small() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(620.0, 400.0, &out);
    b.wait(200);
    b.settled();
    b.go(&home.join("Pictures"));
    b.right_click(b.at("photo-2.jpg"));
    b.wait(300);
    b.shot("m30-small-window");
    let screen = b.h.ctx.content_rect();
    assert_eq!(b.menus_inside("the menu in a small window"), 1);
    // (the rest is reached by the wheel…)
    let cut = b.h.get_by_label("Properties").rect();
    assert!(!screen.contains_rect(cut), "the window is too short for the whole menu");
    b.h.event(Event::PointerMoved(b.h.get_by_label("Copy").rect().center()));
    b.h.step();
    b.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -150.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
    b.wait(400);
    b.shot("m31-small-window-wheel");
    assert!(b.h.get_by_label("Properties").rect().top() < cut.top() - 100.0, "the wheel scrolls the menu");
    // (…and by resting the pointer on its faded end)
    let end = pos2(b.h.get_by_label("Copy").rect().center().x, screen.bottom() - 16.0);
    b.h.event(Event::PointerMoved(end));
    b.wait(2500);
    let r = b.h.get_by_label("Properties").rect();
    assert!(screen.contains_rect(r), "Properties at {r:?} is in reach");
    b.shot("m32-small-window-end");
    // a menu inside it fits too
    b.h.get_by_label("Convert to").hover();
    b.wait(400);
    b.shot("m33-small-window-inside");
    assert_eq!(b.menus_inside("the menu inside, in a small window"), 2);
    b.close_menus();
}

/// the shell's Roundness, low to high, a square style, and Strata's own: the window, a menu,
/// Settings and a dialog each time (run: --ignored round, MONOLITH_DATA at the shell's folder)
#[test]
#[ignore]
fn round() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1040.0, 700.0, &out);
    b.wait(200);
    b.settled();
    b.go(&home.join("Pictures"));
    let conf = home.join(".config/monolith/next.json");
    let all = |b: &mut Bench, name: &str| {
        b.click(b.at("photo-2.jpg"));
        b.wait(200);
        b.shot(&format!("r-{name}-1-window"));
        b.right_click(b.at("photo-3.jpg"));
        b.wait(300);
        b.h.get_by_label("Open with").hover();
        b.wait(400);
        b.shot(&format!("r-{name}-2-menu"));
        b.close_menus();
        b.act(Action::Settings);
        b.wait(400);
        b.shot(&format!("r-{name}-3-settings"));
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(300);
        b.click(b.at("photo-2.jpg"));
        b.key(Modifiers::NONE, Key::F2);
        b.wait(400);
        b.shot(&format!("r-{name}-4-rename"));
        b.key(Modifiers::NONE, Key::Escape);
        b.wait(300);
    };
    // (followed: the shell's Roundness from low to all the way up, then a square style)
    let mut last = -1.0;
    for (style, r) in [("material", 2), ("material", 7), ("material", 12), ("material", 24), ("material", 40), ("terminal", 12)] {
        std::fs::write(&conf, format!("{{\"theme\":{{\"style\":\"{style}\",\"radius\":{r}}}}}")).unwrap();
        b.until(&format!("{style} at Roundness {r} was taken up"), |a| a.sh.theme.shell.as_ref().is_some_and(|s| s.setting == r as f32 && s.style.to_lowercase() == style));
        b.wait(300);
        let t = b.app(|a| a.sh.theme.clone());
        println!("{style} {r}: radius {}, a row {}, a card {}, a dialog {}", t.radius, t.corner(32.0), t.card(), t.panel());
        if style == "terminal" {
            assert!(t.square(), "a square style stays square");
        } else {
            assert!(t.radius > last, "more Roundness in the shell is more here");
            last = t.radius;
        }
        all(&mut b, &format!("{style}-{r:02}"));
    }
    // (Strata's own: picked in Settings, it starts where the corners are now, then the slider)
    std::fs::write(&conf, "{\"theme\":{\"style\":\"material\",\"radius\":7}}").unwrap();
    b.until("Material at 7 again", |a| (a.sh.theme.radius - 12.6).abs() < 0.01);
    b.act(Action::Settings);
    b.wait(400);
    b.h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Strata's own").click();
    b.wait(400);
    assert!(b.app(|a| !a.sh.settings.round_follow && a.sh.settings.roundness == 13.0 && a.sh.theme.radius == 13.0), "its own starts where the shell's was");
    b.shot("r-own-0-starts-as-it-was");
    let knob = b.h.get_by_role_and_label(egui::accesskit::Role::Slider, "Roundness").rect();
    let (y, x0, x1) = (knob.center().y, knob.left() + 9.0, knob.right() - 9.0);
    let from = pos2(x0 + (x1 - x0) * 13.0 / 28.0, y);
    b.drag(from, pos2(x1 + 30.0, y), PointerButton::Primary);
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.theme.radius), crate::theme::ROUND_MAX, "the slider at its end, applied at once");
    b.shot("r-own-1-fully-round-settings");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
    all(&mut b, "own-fully-round");
    // (the shell changes its Roundness: Strata's own stays)
    std::fs::write(&conf, "{\"theme\":{\"style\":\"material\",\"radius\":3}}").unwrap();
    b.until("the shell's change was read", |a| a.sh.theme.shell.as_ref().is_some_and(|s| s.setting == 3.0));
    assert_eq!(b.app(|a| a.sh.theme.radius), crate::theme::ROUND_MAX);
    b.act(Action::Settings);
    b.wait(400);
    let from = pos2(x1, y);
    b.drag(from, pos2(x0 + (x1 - x0) * 5.0 / 28.0, y), PointerButton::Primary);
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.theme.radius), 5.0);
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
    all(&mut b, "own-05");
    b.act(Action::Settings);
    b.wait(400);
    b.drag(pos2(x0 + (x1 - x0) * 5.0 / 28.0, y), pos2(x0 - 40.0, y), PointerButton::Primary);
    b.wait(300);
    assert!(b.app(|a| a.sh.theme.square()), "0 is square");
    b.shot("r-own-2-square-settings");
    // (its own on a square style: its own)
    b.drag(pos2(x0, y), pos2(x0 + (x1 - x0) * 16.0 / 28.0, y), PointerButton::Primary);
    b.wait(200);
    std::fs::write(&conf, "{\"theme\":{\"style\":\"terminal\",\"radius\":12}}").unwrap();
    b.until("Terminal was taken up", |a| a.sh.theme.frame > 0.0);
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.theme.radius), 16.0);
    b.shot("r-own-3-on-a-square-style");
    // (followed again: square, as the style)
    b.h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Follow Monolith").click();
    b.wait(400);
    assert!(b.app(|a| a.sh.settings.round_follow && a.sh.theme.square()));
    b.shot("r-own-4-followed-again");
    // (no Monolith here: only the slider, and it is what counts)
    std::fs::remove_file(&conf).unwrap();
    b.until("the shell's settings are gone", |a| a.sh.theme.shell.is_none());
    b.wait(300);
    assert_eq!(b.app(|a| a.sh.theme.radius), 16.0);
    b.shot("r-own-5-no-monolith");
    b.key(Modifiers::NONE, Key::Escape);
    b.wait(300);
}

/// the progress window: a copy on its way (its speed, what is left, about how long), details
/// open, paused, two jobs at once, one cancelled, a move to another drive, a move within one
/// (no window), packing and unpacking, light and square (run: --ignored progress, with
/// STRATA_OTHER_DRIVE a scratch folder on another drive than the scratch home)
#[test]
#[ignore]
fn progress() {
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::Ordering;
    const MB: u64 = 1 << 20;
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    // (the files worked on: in the scratch folder, and on another drive a scratch folder too)
    let root = out.parent().unwrap().to_path_buf();
    let work = root.join("work");
    assert!(work.starts_with(&root) && root.join(".strata-scratch").is_file());
    let other = PathBuf::from(std::env::var_os("STRATA_OTHER_DRIVE").expect("STRATA_OTHER_DRIVE must be set"));
    assert!(other.file_name().is_some_and(|n| n.to_string_lossy().starts_with("claude-1000-strata-")) && other.join(".strata-scratch").is_file(), "the other drive's folder must be a scratch one");
    let _ = std::fs::remove_dir_all(&work);
    let down = work.join("Downloads");
    for d in [down.join("Holiday videos"), down.join("Project backup"), down.join("Photos"), down.join("Notes"), work.join("Videos"), work.join("Light"), other.join("Archive")] {
        std::fs::create_dir_all(&d).unwrap();
    }
    assert_ne!(std::fs::metadata(&work).unwrap().dev(), std::fs::metadata(&other).unwrap().dev(), "STRATA_OTHER_DRIVE is on the same drive");
    let plain = |p: &Path, mb: u64| std::fs::write(p, vec![0x5au8; (mb * MB) as usize]).unwrap();
    for k in 1..=6 {
        plain(&down.join(format!("Holiday videos/clip-{k:02}.mp4")), 16);
    }
    for n in ["site.tar", "photos-2019.tar", "mail.mbox"] {
        plain(&down.join("Project backup").join(n), 16);
    }
    for k in 0..200 {
        std::fs::write(down.join(format!("Notes/note-{k:03}.txt")), "a note\n").unwrap();
    }
    // (nothing a packer can make smaller: packing and unpacking take their time)
    let mut x = 0x2545f4914f6cdd1du64;
    for k in 1..=6 {
        let mut v = vec![0u8; (24 * MB) as usize];
        for c in v.chunks_exact_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            c.copy_from_slice(&x.to_le_bytes());
        }
        std::fs::write(down.join(format!("Photos/IMG_{:04}.raw", 4100 + k)), v).unwrap();
    }
    assert!(std::process::Command::new("tar").arg("--bzip2").arg("-cf").arg(down.join("photos-2019.tar.bz2")).arg("-C").arg(&down).arg("Photos").status().unwrap().success());

    let mut b = Bench::new(1040.0, 700.0, &out);
    b.wait(200);
    b.settled();
    b.go(&down);
    let jobs = |b: &Bench| b.app(|a| a.sh.jobs.clone());
    let shown = |b: &Bench| b.app(|a| a.sh.jobs_pop);
    let details = |b: &mut Bench, on: bool| {
        if b.app(|a| a.sh.settings.job_details) != on {
            b.h.get_by_label_contains(if on { "More details" } else { "Fewer details" }).click();
            b.wait(250);
        }
    };

    // ── a copy: nothing for the first second, then the window by itself ──
    crate::ops::LIMIT.store(6 * MB, Ordering::Relaxed);
    b.act(Action::Transfer { sources: vec![down.join("Holiday videos")], dest: work.join("Videos"), moving: false });
    let copy = jobs(&b).pop().expect("the copy started");
    b.wait(500);
    assert!(!shown(&b), "not within the first second");
    b.until("the progress window shows by itself", |a| a.sh.jobs_pop);
    assert!(copy.started.elapsed().as_secs_f64() >= 1.0);
    b.until("there is enough to go on for the time left", |_| copy.left().is_some());
    assert_eq!((copy.total.load(Ordering::Relaxed), copy.items.load(Ordering::Relaxed), copy.unit()), (96 * MB, 6, crate::ops::Unit::Bytes));
    let v = copy.speed().unwrap() / MB as f64;
    assert!((4.5..=7.5).contains(&v), "about the 6 MiB a second it is held to: {v}");
    assert_eq!(copy.headline(), "Copying 6 items from Downloads to Videos");
    details(&mut b, false);
    b.shot("p-01-copy");
    details(&mut b, true);
    b.wait(400);
    b.shot("p-02-copy-details");
    // ── paused: nothing is copied; Resume goes on ──
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause").click();
    b.wait(700);
    let held = copy.done.load(Ordering::Relaxed);
    b.wait(700);
    assert!(copy.paused.load(Ordering::Relaxed) && copy.done.load(Ordering::Relaxed) == held, "paused: nothing more is copied");
    b.shot("p-03-paused-details");
    details(&mut b, false);
    b.shot("p-04-paused");
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Resume").click();
    b.wait(300);
    assert!(!copy.paused.load(Ordering::Relaxed));
    // ── a second job: a move to another drive; both in the one window ──
    b.act(Action::Transfer { sources: vec![down.join("Project backup")], dest: other.join("Archive"), moving: true });
    let mv = jobs(&b).pop().expect("the move started");
    assert!(mv.id != copy.id);
    b.until("the move has its time left too", |_| mv.left().is_some() && copy.left().is_some());
    assert_eq!(mv.headline(), "Moving 3 items from Downloads to Archive");
    assert_eq!(b.menus_inside("the progress window with two jobs"), 1);
    b.shot("p-05-two-jobs");
    details(&mut b, true);
    b.wait(300);
    b.shot("p-06-two-jobs-details");
    details(&mut b, false);
    // ── the copy cancelled: it stops, and no half-written file is left ──
    assert!(!copy.finished.load(Ordering::SeqCst), "the copy is still going");
    b.h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Cancel").next().unwrap().click();
    b.until("the copy stopped", |_| copy.finished.load(Ordering::SeqCst));
    assert!(copy.stopped() && copy.error.lock().unwrap().is_none());
    let came: Vec<(String, u64)> = std::fs::read_dir(work.join("Videos/Holiday videos")).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len())).collect();
    assert!(came.len() < 6 && came.iter().all(|(n, len)| n.starts_with("clip-") && *len == 16 * MB), "only whole files: {came:?}");
    b.wait(300);
    assert!(shown(&b) && jobs(&b).len() == 1, "the move goes on, its window stays");
    b.shot("p-07-move-after-the-copy-was-cancelled");
    // ── done: the window goes by itself ──
    mv.limit.store(0, Ordering::Relaxed);
    b.until("the move ended", |a| a.sh.jobs.is_empty());
    b.wait(200);
    assert!(!shown(&b), "gone with the last of the work");
    assert!(mv.error.lock().unwrap().is_none() && !down.join("Project backup").exists());
    assert_eq!(std::fs::read_dir(other.join("Archive/Project backup")).unwrap().count(), 3);
    b.shot("p-08-done-the-window-is-gone");
    // ── a move within the drive: given its new place at once, no window ──
    b.act(Action::Transfer { sources: vec![down.join("Notes")], dest: work.join("Videos"), moving: true });
    let rn = jobs(&b).pop();
    for _ in 0..80 {
        b.h.step();
        assert!(!shown(&b), "a rename shows no progress window");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(jobs(&b).is_empty() && rn.is_none_or(|j| j.error.lock().unwrap().is_none()));
    assert_eq!(std::fs::read_dir(work.join("Videos/Notes")).unwrap().count(), 200);
    // ── packing (7z says how far it is itself) ──
    crate::ops::LIMIT.store(0, Ordering::Relaxed);
    let photos = down.join("Photos");
    let kinds = crate::convert::targets_for(&[crate::dir::entry_of(&photos).unwrap()]);
    let kind = |ext: &str| kinds.iter().find(|t| t.ext == ext && t.missing.is_none()).unwrap_or_else(|| panic!("{ext} can be made here")).clone();
    let leftovers = |d: &Path| -> Vec<String> { std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("strata-work") || n.ends_with(".7z") || n.ends_with(".tar.xz")).collect() };
    b.act(Action::Convert(vec![photos.clone()], kind("7z"), down.clone()));
    let pack = jobs(&b).pop().expect("the packing started");
    b.until("the packing shows and has its time left", |a| a.sh.jobs_pop && (pack.left().is_some() || pack.finished.load(Ordering::SeqCst)));
    assert!(!pack.finished.load(Ordering::SeqCst), "still packing");
    assert_eq!((pack.unit(), pack.total.load(Ordering::Relaxed)), (crate::ops::Unit::Bytes, 144 * MB), "its percent is read as it goes, in bytes of what is packed");
    let f = pack.fraction().unwrap();
    assert!(f > 0.05 && f < 0.95, "on its way: {f}");
    assert_eq!(pack.headline(), "Compressing “Photos” in Downloads");
    b.shot("p-09-compress");
    // (paused: the packer itself is held; cancelled: nothing of it is left)
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause").click();
    b.wait(600);
    let held = pack.done.load(Ordering::Relaxed);
    b.wait(900);
    assert!(pack.done.load(Ordering::Relaxed) == held && !pack.finished.load(Ordering::SeqCst), "paused: the packer works no more");
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel").click();
    b.until("the packing stopped", |a| a.sh.jobs.is_empty());
    assert!(leftovers(&down).is_empty(), "nothing half-made left: {:?}", leftovers(&down));
    // (tar.xz: xz takes a folder this small in whole before it packs any of it. Once it has read
    // it all there is no telling how far it is, and none is told: a bar going to and fro)
    b.act(Action::Convert(vec![photos.clone()], kind("tar.xz"), down.clone()));
    let pack = jobs(&b).pop().expect("the packing started");
    b.until("the packing shows", |a| a.sh.jobs_pop);
    b.wait(1200);
    assert!(!pack.finished.load(Ordering::SeqCst), "still packing");
    assert!(pack.fraction().is_none() && pack.left().is_none() && pack.speed().is_none(), "nothing made up: {:?}", pack.fraction());
    b.shot("p-09b-compress-no-telling-how-far");
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel").click();
    b.until("the packing stopped", |a| a.sh.jobs.is_empty());
    assert!(leftovers(&down).is_empty(), "nothing half-made left: {:?}", leftovers(&down));
    // ── unpacking (tar.bz2: how far into the archive, and the files so far) ──
    std::fs::remove_dir_all(&photos).unwrap();
    b.act(Action::Extract(vec![down.join("photos-2019.tar.bz2")], down.clone()));
    let unpack = jobs(&b).pop().expect("the unpacking started");
    b.until("the unpacking shows", |a| a.sh.jobs_pop);
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause").click();
    b.wait(500);
    let held = unpack.done.load(Ordering::Relaxed);
    b.wait(700);
    assert!(unpack.done.load(Ordering::Relaxed) == held && !unpack.finished.load(Ordering::SeqCst), "paused: the unpacker is held");
    b.h.get_by_role_and_label(egui::accesskit::Role::Button, "Resume").click();
    b.until("the unpacking has its time left", |_| unpack.left().is_some() || unpack.finished.load(Ordering::SeqCst));
    assert!(!unpack.finished.load(Ordering::SeqCst), "still unpacking");
    assert_eq!(unpack.unit(), crate::ops::Unit::Bytes, "read off the unpacker: how far into the archive it is");
    assert_eq!(unpack.headline(), "Extracting “photos-2019.tar.bz2” in Downloads");
    details(&mut b, false);
    b.shot("p-10-extract");
    details(&mut b, true);
    b.wait(250);
    b.shot("p-11-extract-details");
    details(&mut b, false);
    b.until("the unpacking ended", |a| a.sh.jobs.is_empty());
    assert!(unpack.error.lock().unwrap().is_none(), "{:?}", unpack.error.lock().unwrap());
    let got: Vec<u64> = std::fs::read_dir(down.join("Photos")).unwrap().flatten().map(|e| e.metadata().unwrap().len()).collect();
    assert!(got.len() == 6 && got.iter().all(|l| *l == 24 * MB), "{got:?}");
    b.wait(200);
    assert!(!shown(&b));
    // ── light, then a square style ──
    b.act(Action::Colours(crate::theme::Colours::Light));
    b.wait(400);
    crate::ops::LIMIT.store(5 * MB, Ordering::Relaxed);
    b.act(Action::Transfer { sources: vec![down.join("Holiday videos")], dest: work.join("Light"), moving: false });
    let copy = jobs(&b).pop().expect("the copy started");
    b.until("the copy shows and has its time left", |a| a.sh.jobs_pop && copy.left().is_some());
    b.shot("p-12-light");
    details(&mut b, true);
    b.wait(300);
    b.shot("p-13-light-details");
    b.act(Action::Colours(crate::theme::Colours::Auto));
    let conf = home.join(".config/monolith/next.json");
    for (style, frame) in [("terminal", 1.0), ("concrete", 3.0)] {
        std::fs::write(&conf, format!("{{\"theme\":{{\"style\":\"{style}\",\"radius\":12}}}}")).unwrap();
        b.until(&format!("{style} was taken up"), |a| a.sh.theme.square() && a.sh.theme.shell.as_ref().is_some_and(|s| s.style.to_lowercase() == style));
        let _ = frame;
        b.wait(400);
        assert!(!copy.finished.load(Ordering::SeqCst), "still copying");
        details(&mut b, true);
        b.shot(&format!("p-14-square-{style}-details"));
        details(&mut b, false);
        b.shot(&format!("p-15-square-{style}"));
    }
    // (closed away: the work goes on, the status bar still shows it, and it isn't shown again by itself)
    b.h.get_by_label_contains("Close this").click();
    b.wait(1500);
    assert!(!shown(&b) && !copy.finished.load(Ordering::SeqCst) && jobs(&b).len() == 1);
    b.shot("p-16-closed-away-the-status-bar-still-shows-it");
    copy.cancel.store(true, Ordering::Relaxed);
    b.until("the copy stopped", |a| a.sh.jobs.is_empty());
    crate::ops::LIMIT.store(0, Ordering::Relaxed);
    // (the files made for this: gone again)
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(other.join("Archive"));
}

/// what floats, coming and going, a picture per frame (60 a second): the progress window, its
/// details, a second job, a menu, a dialog. `film-<what>-NN.png`, to be looked at side by side
#[test]
#[ignore]
fn film() {
    use std::sync::atomic::Ordering;
    const MB: u64 = 1 << 20;
    let Some((out, _home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let root = out.parent().unwrap().to_path_buf();
    let work = root.join("film");
    assert!(work.starts_with(&root) && root.join(".strata-scratch").is_file());
    let _ = std::fs::remove_dir_all(&work);
    for d in ["from/one", "from/two", "to"] {
        std::fs::create_dir_all(work.join(d)).unwrap();
    }
    for k in 0..4 {
        std::fs::write(work.join(format!("from/one/clip-{k}.mp4")), vec![1u8; (16 * MB) as usize]).unwrap();
        std::fs::write(work.join(format!("from/two/song-{k}.mp3")), vec![2u8; (16 * MB) as usize]).unwrap();
    }
    let mut b = Bench::new_dt(1040.0, 700.0, &out, 1.0 / 60.0);
    b.wait(300);
    b.go(&work.join("from"));
    let reel = |b: &mut Bench, what: &str, n: usize| {
        for k in 0..n {
            b.shot(&format!("film-{what}-{k:02}"));
        }
    };
    crate::ops::LIMIT.store(4 * MB, Ordering::Relaxed);
    b.app(|a| a.sh.settings.job_details = false);
    b.act(Action::Transfer { sources: vec![work.join("from/one")], dest: work.join("to"), moving: false });
    let one = b.app(|a| a.sh.jobs[0].clone());
    while !b.app(|a| a.sh.jobs_pop) {
        b.h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    reel(&mut b, "open", 14);
    b.until("a graph to show", |_| one.pace.lock().unwrap().graph.len() >= 6);
    b.h.get_by_label_contains("More details").click();
    reel(&mut b, "more", 18);
    let full = b.app(|a| a.pops.leaving());
    assert_eq!(full, 0, "nothing closed yet");
    b.act(Action::Transfer { sources: vec![work.join("from/two")], dest: work.join("to"), moving: false });
    reel(&mut b, "second", 18);
    let two = b.app(|a| a.sh.jobs[1].clone());
    two.cancel.store(true, Ordering::Relaxed);
    while b.app(|a| a.sh.jobs.len()) > 1 {
        b.h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    reel(&mut b, "second-off", 18);
    b.h.get_by_label_contains("Fewer details").click();
    reel(&mut b, "fewer", 18);
    assert!(!b.app(|a| a.sh.settings.job_details), "the message about the stopped one doesn't cover the button");
    one.cancel.store(true, Ordering::Relaxed);
    while b.app(|a| !a.sh.jobs.is_empty()) {
        b.h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(b.app(|a| a.pops.leaving()), 1, "the progress window is on its way out");
    reel(&mut b, "close", 10);
    assert_eq!(b.app(|a| a.pops.leaving()), 0, "and gone");
    crate::ops::LIMIT.store(0, Ordering::Relaxed);
    // a menu
    let at = b.at("one");
    b.h.event(Event::PointerMoved(at));
    b.h.step();
    for pressed in [true, false] {
        b.h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    reel(&mut b, "menu", 14);
    b.h.key_press(Key::Escape);
    reel(&mut b, "menu-off", 10);
    // a dialog
    b.app(|a| a.dialog = Some(crate::app::Dialog::Settings));
    reel(&mut b, "dialog", 14);
    b.h.key_press(Key::Escape);
    reel(&mut b, "dialog-off", 10);
    let _ = std::fs::remove_dir_all(&work);
}

/// a button on the top bar never moves the window, the empty bar dragged does; and an app chosen
/// for a file is the one a double-click opens it with from then on
#[test]
#[ignore]
fn arrows_and_chosen_apps() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let moves = |b: &Bench| b.h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::StartDrag)));
    let mut b = Bench::new_dt(1000.0, 680.0, &out, 0.016);
    b.wait(100);
    b.go(&home.join("Pictures"));
    b.go(&home.join("Documents"));
    // each arrow, pressed, held for a second and moved a little: gone to, the window left alone
    for (name, to) in [("Back", "Pictures"), ("Forward", "Documents"), ("Up a folder", "")] {
        let at = b.h.get_by_label_contains(name).rect().center();
        b.h.event(Event::PointerMoved(at));
        b.wait(60);
        for pressed in [true, false] {
            b.h.event_modifiers(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }, Modifiers::NONE);
            for _ in 0..12 {
                b.h.step();
                assert!(!moves(&b), "{name} moved the window");
            }
        }
        b.settled();
        let here = b.app(|a| a.tabs[0].panes[0].place.dir().unwrap().to_path_buf());
        assert_eq!(here, home.join(to), "{name}");
    }
    // (an arrow dragged far off: still not the window)
    let drag = |b: &mut Bench, from: Pos2| {
        let mut moved = 0;
        b.h.event(Event::PointerMoved(from));
        b.wait(60);
        b.h.event_modifiers(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }, Modifiers::NONE);
        b.h.step();
        assert!(!moves(b), "pressed only");
        for k in 1..=20 {
            b.h.event(Event::PointerMoved(from + vec2(4.0 * k as f32, 0.0)));
            b.h.step();
            moved += moves(b) as i32;
        }
        b.h.event_modifiers(Event::PointerButton { pos: from + vec2(80.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }, Modifiers::NONE);
        b.wait(60);
        moved
    };
    let back = b.h.get_by_label_contains("Back").rect().center();
    assert_eq!(drag(&mut b, back), 0, "dragged from an arrow");
    // the bar itself, in its margin and in the empty part of the path: moved, once
    assert_eq!(drag(&mut b, pos2(back.x, 3.0)), 1, "the bar's margin");
    assert_eq!(drag(&mut b, pos2(700.0, back.y)), 1, "the path's empty part");

    // ---- the app chosen for a file
    let ran = home.join("ran");
    let run = home.join("fake-open.sh");
    std::fs::write(&run, format!("#!/bin/sh\necho \"$1\" >> '{}'\n", ran.display())).unwrap();
    std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let apps = home.join(".local/share/applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(apps.join("fake-open.desktop"), format!("[Desktop Entry]\nType=Application\nName=Fake opener\nExec={} %f\n", run.display())).unwrap();
    let docs = home.join("Documents");
    std::fs::write(docs.join("thing.qqz"), [1u8, 0, 2]).unwrap();
    std::fs::copy(home.join("Downloads/papers.zip"), docs.join("letter.docx")).unwrap();
    b.go(&docs);
    b.wait(2500);
    let read = || std::fs::read_to_string(&ran).unwrap_or_default();
    let entry = |n: &str| crate::dir::entry_of(&docs.join(n)).unwrap();
    // no app for it: asked, and what is chosen is kept
    b.act(Action::Open((0, 0), vec![entry("thing.qqz")]));
    b.wait(100);
    assert!(b.app(|a| matches!(&a.dialog, Some(Dialog::OpenWith { always: true, none: true, .. }))), "asked which app");
    b.shot("o01-asked");
    let pick = |b: &mut Bench| {
        b.h.event(Event::Text("fake op".into()));
        b.wait(100);
        b.shot("o03-found");
        b.h.get_by_label_contains("Fake opener").click();
        b.wait(600);
    };
    pick(&mut b);
    assert_eq!(read().lines().count(), 1, "opened: {}", read());
    b.act(Action::Open((0, 0), vec![entry("thing.qqz")]));
    b.wait(600);
    assert!(b.app(|a| a.dialog.is_none()), "not asked again");
    assert_eq!(read().lines().count(), 2, "opened with the app chosen: {}", read());
    // a type xdg-open has another name for (a zip to it): the choice is found all the same
    b.act(Action::OpenWithAsk(vec![docs.join("letter.docx")], entry("letter.docx").mime));
    b.wait(100);
    b.shot("o02-another-app");
    pick(&mut b);
    b.act(Action::Open((0, 0), vec![entry("letter.docx")]));
    b.wait(600);
    assert_eq!(read().lines().filter(|l| l.ends_with("letter.docx")).count(), 2, "{}", read());
    let list = std::fs::read_to_string(home.join(".config/mimeapps.list")).unwrap();
    assert!(list.contains("wordprocessingml.document=fake-open.desktop") && list.contains("application/octet-stream=fake-open.desktop"), "{list}");
}

/// Compress: a video, then songs and pictures together, by the menu and the window it opens
#[test]
#[ignore]
fn compress() {
    let Some((out, home)) = guard() else { panic!("STRATA_SHOTS is not set") };
    let mut b = Bench::new(1040.0, 680.0, &out);
    b.wait(200);
    b.settled();
    let open = |b: &mut Bench, dir: &str| {
        let p = home.join(dir);
        b.app(|a| { let id = a.active(); let ctx = egui::Context::default(); a.perform(Action::Go(id, Place::Dir(p)), &ctx); });
        b.wait(300);
        b.settled();
    };
    let done = |b: &mut Bench| {
        b.until("it was done", |a| a.sh.jobs.is_empty() && a.sh.toast.is_some());
        b.h.step();
        b.app(|a| a.sh.toast.as_ref().map(|t| (t.text.clone(), t.error)).unwrap())
    };
    open(&mut b, "Videos");
    let p = b.at("holiday.mp4");
    b.right_click(p);
    b.wait(300);
    b.shot("c1-menu");
    b.h.get_by_label("Compress this video…").click();
    b.wait(700);
    b.shot("c2-window");
    b.h.get_by_label("Fit a size").click();
    b.wait(500);
    b.shot("c3-size");
    b.h.get_by_label("25").click();
    b.wait(200);
    assert!(b.app(|a| matches!(&a.dialog, Some(Dialog::Compress { mb, .. }) if mb == "25")));
    b.h.get_by_label("Small").click();
    b.wait(400);
    b.h.get_by_label("Compress").click();
    let (said, wrong) = done(&mut b);
    assert!(!wrong && said.contains("smaller"), "{said}");
    b.shot("c4-done");
    assert!(home.join("Videos/holiday (small).mp4").is_file());
    assert_eq!(b.app(|a| (a.sh.settings.smaller.level, a.sh.settings.smaller.mb)), (2, 25.0));
    open(&mut b, "Music");
    b.key(Modifiers::COMMAND, Key::A);
    b.wait(200);
    let p = b.at("demo.mp3");
    b.right_click(p);
    b.wait(300);
    b.h.get_by_label("Compress these files…").click();
    b.wait(700);
    b.h.get_by_label("Balanced").click();
    b.h.get_by_label("Replace the originals (they go to the trash)").click();
    b.wait(400);
    b.shot("c5-songs");
    b.h.get_by_label("Compress").click();
    let (said, wrong) = done(&mut b);
    assert!(!wrong && said.contains("Left as they were: 1"), "{said}");
    b.shot("c6-songs-done");
    b.app(|a| a.sh.toast = None);
    assert!(home.join("Music/field recording.mp3").is_file() && !home.join("Music/field recording.flac").exists());
    b.key(Modifiers::COMMAND, Key::Z);
    done(&mut b);
    b.shot("c7-undone");
    assert!(!home.join("Music/field recording.mp3").exists() && home.join("Music/field recording.flac").is_file());
}
