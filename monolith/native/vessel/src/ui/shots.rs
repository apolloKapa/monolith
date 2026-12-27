//! Draws every screen offscreen in each look and saves pictures of them: without Monolith (as
//! Vessel has always been), and with it in its styles, dark and light, at a low and a high
//! Roundness. Run by hand on a scratch home (it refuses anything else):
//!
//!   VESSEL_SHOTS=<dir>/shots HOME=<dir>/home XDG_…=<dir>/home/… <test binary> --ignored shots
//!
//! <dir> must hold a file named .vessel-scratch. MONOLITH_DATA may point at the shell's folder
//! (its styles, read only); VESSEL_SHOTS_PALETTE at a palette of the shell's to use (read only).

use super::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use egui::{Event, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// where the pictures go and the scratch home, when this is a scratch run (else None)
fn guard() -> Option<(PathBuf, PathBuf)> {
    let out = PathBuf::from(std::env::var("VESSEL_SHOTS").ok()?);
    let home = PathBuf::from(std::env::var("HOME").ok()?);
    let scratch = out.parent()?.to_path_buf();
    let inside = |p: &Path| p.starts_with(&scratch);
    let xdg = ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"].iter().all(|v| std::env::var(v).is_ok_and(|d| inside(Path::new(&d))));
    if !scratch.join(".vessel-scratch").is_file() || !inside(&home) || !xdg || !scratch.starts_with("/tmp") {
        panic!("not a scratch home: nothing is drawn or written");
    }
    std::fs::create_dir_all(&out).unwrap();
    Some((out, home))
}

/// a palette of the shell's: the one given, else one made up here
fn palette() -> serde_json::Value {
    if let Some(j) = std::env::var("VESSEL_SHOTS_PALETTE").ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()) {
        return j;
    }
    let role = |d: &str, l: &str| serde_json::json!({ "dark": { "color": d }, "light": { "color": l }, "default": { "color": d } });
    serde_json::json!({ "colors": {
        "surface": role("#141218", "#fbf8f1"), "surface_container_low": role("#1d1b20", "#f3efe4"), "surface_container_high": role("#2b2930", "#e7e2d3"),
        "on_surface": role("#e6e0e9", "#1d1b16"), "on_surface_variant": role("#cac4d0", "#5c584c"), "primary": role("#d0bcff", "#8a5a00"),
        "on_primary": role("#381e72", "#ffffff"), "outline_variant": role("#49454f", "#cfc8b4"), "error": role("#f2b8b5", "#b3261e"), "on_error": role("#601410", "#ffffff"),
    } })
}

/// Monolith as it would be set up: its palette and its settings' theme part (`theme`: JSON)
fn monolith(home: &Path, theme: &str, light: bool, see: Option<f32>) {
    let state = home.join(".local/state/monolith");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(home.join(".config/monolith")).unwrap();
    let mut p = palette();
    // (the shell's own fills are the dark mode's here: left out, the palette's light ones are used)
    if light {
        p.as_object_mut().unwrap().remove("shell");
    }
    if let Some(see) = see {
        p["shell"]["see"] = see.into();
    }
    std::fs::write(state.join("shell-palette.json"), p.to_string()).unwrap();
    let mode = if light { "light" } else { "dark" };
    std::fs::write(home.join(".config/monolith/next.json"), format!("{{\"theme\":{{\"mode\":\"{mode}\",{theme}}}}}")).unwrap();
}

fn no_monolith(home: &Path) {
    let _ = std::fs::remove_file(home.join(".local/state/monolith/shell-palette.json"));
    let _ = std::fs::remove_file(home.join(".config/monolith/next.json"));
}

/// a library to look at: covers made here, one without, a favourite, a VR one, a hidden one
fn library(home: &Path) -> String {
    let covers = home.join(".local/share/vessel/covers");
    std::fs::create_dir_all(&covers).unwrap();
    std::fs::create_dir_all(home.join(".config/vessel")).unwrap();
    let games = home.join("Games/Hollow Peak");
    std::fs::create_dir_all(&games).unwrap();
    let exe = games.join("HollowPeak.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    let names = [("Hollow Peak", [0xff, 0x7a, 0x59], [0x2b, 0x10, 0x55]), ("Tidewater", [0x00, 0xc9, 0xa7], [0x1b, 0x27, 0x35]), ("Lanterns of Ash", [0xff, 0xd1, 0x66], [0xef, 0x47, 0x6f]),
                 ("Glass Orchard", [0x89, 0xf7, 0xfe], [0x66, 0xa6, 0xff]), ("Signal Lost", [0x84, 0x5e, 0xc2], [0x12, 0x12, 0x20]), ("Paper Kites", [0xf9, 0xf8, 0x71], [0xf2, 0x8b, 0x30])];
    let mut list = Vec::new();
    for (i, (name, a, b)) in names.iter().enumerate() {
        let cover = format!("s{i}.png");
        let img = image::RgbImage::from_fn(300, 450, |x, y| {
            let k = (x as f32 / 300.0 * 0.35 + y as f32 / 450.0 * 0.65).clamp(0.0, 1.0);
            image::Rgb([0, 1, 2].map(|c| (a[c] as f32 + (b[c] as f32 - a[c] as f32) * k) as u8))
        });
        img.save(covers.join(&cover)).unwrap();
        let mut e = Entry::new();
        e.id = format!("shot{i}");
        e.name = name.to_string();
        e.exe = exe.to_string_lossy().into_owned();
        e.runner = if i % 3 == 2 { "native".into() } else { "proton".into() };
        e.cover = if i == 4 { String::new() } else { cover };
        e.favorite = i == 1;
        e.vr = i == 3;
        e.nsfw = i == 5;
        e.added = 1_760_000_000 + i as i64;
        e.playtime = [5400, 0, 81_000, 600, 0, 12_300][i];
        e.last_played = if e.playtime > 0 { util::now_secs() - 86_400 * (i as i64 + 1) } else { 0 };
        list.push(e.to_json());
    }
    let mut app = Entry::new();
    app.id = "shotapp".into();
    app.name = "Mod Manager".into();
    app.kind = "app".into();
    app.exe = "flatpak run org.example.ModManager".into();
    list.push(app.to_json());
    std::fs::write(home.join(".config/vessel/library.json"), serde_json::Value::Array(list).to_string()).unwrap();
    exe.to_string_lossy().into_owned()
}

/// what the page of the first game shows: Steam's word on it, saves with a few backups, achievements; the
/// second one is several on Steam, the third one unknown there
fn page_data(home: &Path) {
    use crate::{about, achievements, saves};
    let shot = |i: usize| format!("https://pics.example/{i}.jpg");
    let scene = |w: u32, h: u32, k: f32| image::RgbaImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let ridge = 0.62 + 0.12 * (u * 9.0 + k).sin() + 0.05 * (u * 31.0 + k * 3.0).sin();
        let c = if v > ridge { [22.0 + k * 9.0, 24.0, 48.0] } else { [250.0 - 90.0 * v, 130.0 + 60.0 * v - k * 9.0, 90.0 + 120.0 * v] };
        image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255])
    });
    let shots: Vec<_> = (0..7).map(|i| serde_json::json!({"path_thumbnail": shot(i), "path_full": shot(i)})).collect();
    about::put("1234", serde_json::json!({"name": "Hollow Peak", "short_description": "Climb a mountain that remembers every fall. Carve your own way up, trade rope for stories in the huts, and find out who lit the lamps above the clouds.",
        "developers": ["Peak Team"], "publishers": ["Lantern House"], "genres": [{"description": "Action"}, {"description": "Adventure"}, {"description": "Indie"}],
        "release_date": {"date": "17 Sep, 2024"}, "metacritic": {"score": 88}, "screenshots": shots, "achievements": {"total": 24}}), serde_json::json!({"median_forever": 742}));
    about::put_picture("https://shared.steamstatic.com/store_item_assets/steam/apps/1234/library_hero.jpg", &scene(1920, 620, 0.4));
    (0..7).for_each(|i| about::put_picture(&shot(i), &scene(1200, 675, i as f32)));
    achievements::tests::put(&home.to_string_lossy(), 24);
    for i in 0..24 {
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([60 + i as u8 * 7, 120, 200 - i as u8 * 6, 255]));
        about::put_picture(&achievements::icon_url("1234", &format!("{}{i}.jpg", if i == 0 || i == 2 { "c" } else { "g" })), &img);
    }
    let shares: Vec<_> = (0..24).map(|i| serde_json::json!({"name": format!("ACH_{i}"), "percent": format!("{}", 80.0 - 3.1 * i as f32)})).collect();
    std::fs::write(Path::new(&about::dir()).join("1234-shares.json"), serde_json::json!({"achievementpercentages": {"achievements": shares}}).to_string()).unwrap();
    store::update_entry("shot0", |e| {
        e.steam = "1234".into();
        e.beat = 750;
        e.playtime = 28_000;
    }).unwrap();
    store::update_entry("shot2", |e| e.steam = "-".into()).unwrap();
    let (e, s) = (store::get_entry("shot0").unwrap(), store::settings());
    let dir = join(&runners::wine_prefix(&e, &s), "drive_c/users/steamuser/AppData/LocalLow/Peak Team/Hollow Peak");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(home.join(".cache/vessel/save-places.yaml"), "\nHollow Peak:\n  files:\n    \"<home>/AppData/LocalLow/Peak Team/Hollow Peak\":\n      tags:\n        - save\n").unwrap();
    let list = saves::list(false);
    for (i, auto) in [true, false, true, true, true].into_iter().enumerate() {
        std::fs::write(join(&dir, "slot1.sav"), vec![7u8; 900_000 + i * 220_000]).unwrap();
        saves::back_up(&e, &s, &saves::places(&e, &s, list.as_deref()), auto, i == 3, None).unwrap();
    }
}

struct Bench<'a> {
    h: Harness<'a>,
    app: Rc<RefCell<VesselApp>>,
    out: PathBuf,
}

impl Bench<'_> {
    fn new(out: &Path) -> Bench<'static> {
        let (_tx, rx) = std::sync::mpsc::channel();
        let (launcher, lrx) = Launcher::new();
        let app = Rc::new(RefCell::new(VesselApp::new(launcher, lrx, rx, Default::default())));
        app.borrow_mut().checked_update = true;
        let a = app.clone();
        let h = Harness::builder().with_accessibility_check(false).with_size(vec2(1100.0, 720.0)).with_pixels_per_point(1.0).wgpu().build_ui(move |ui| a.borrow_mut().frame(ui));
        // (the sender is kept alive: a closed channel is nothing the window minds, but as it runs)
        std::mem::forget(_tx);
        Bench { h, app, out: out.to_path_buf() }
    }

    /// frames for this long, in real time (covers are made on threads, the shell's files looked
    /// at once a second)
    fn wait(&mut self, ms: u64) {
        for _ in 0..(ms / 20).max(2) {
            self.h.step();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn shot(&mut self, name: &str) {
        self.wait(260);
        let img = self.h.render().expect("render");
        img.save(self.out.join(format!("{name}.png"))).unwrap();
    }

    /// until the look made from the files as they are now is the one drawn with
    fn taken_up(&mut self, what: &str) {
        for _ in 0..400 {
            self.h.step();
            let now = self.app.borrow().look.clone();
            let want = {
                let a = self.app.borrow();
                let f = a.look_from.clone();
                super::super::shell::load_with(&f.0, &f.1, &f.2, f.3, f.4)
            };
            if now == want {
                self.wait(200);
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("never taken up: {what}");
    }

    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.h.event(Event::PointerMoved(pos));
        self.h.step();
        self.h.event(Event::PointerButton { pos, button, pressed: true, modifiers: Default::default() });
        self.h.step();
        self.h.event(Event::PointerButton { pos, button, pressed: false, modifiers: Default::default() });
        self.h.step();
    }

    fn escape(&mut self) {
        self.h.key_press(Key::Escape);
        self.wait(120);
    }

    /// a game's page: top and further down, another one Steam doesn't know, a narrow window, a big screenshot
    fn pages(&mut self, look: &str) {
        let ctx = self.h.ctx.clone();
        self.app.borrow_mut().reload();
        self.app.borrow_mut().open_page(&ctx, "shot0");
        self.wait(900);
        self.shot(&format!("{look}-p1-page"));
        self.h.set_size(vec2(1100.0, 1250.0));
        self.shot(&format!("{look}-p2-page-tall"));
        self.h.get_by_label("Screenshot 2").click();
        self.wait(500);
        self.h.set_size(vec2(1100.0, 720.0));
        self.shot(&format!("{look}-p4-big"));
        assert!(self.app.borrow().page.as_ref().is_some_and(|p| p.big() == Some(1)));
        self.h.key_press(Key::ArrowLeft);
        self.h.key_press(Key::ArrowLeft);
        self.wait(100);
        assert!(self.app.borrow().page.as_ref().is_some_and(|p| p.big() == Some(6)));
        self.escape();
        self.h.set_size(vec2(560.0, 1500.0));
        self.wait(500);
        self.shot(&format!("{look}-p3-page-narrow"));
        self.h.set_size(vec2(1100.0, 720.0));
        self.h.step();
        self.app.borrow_mut().open_page(&ctx, "shot3");
        self.app.borrow_mut().page.as_mut().unwrap().ask_which();
        self.wait(400);
        self.shot(&format!("{look}-p7-which"));
        self.app.borrow_mut().open_page(&ctx, "shot2");
        self.wait(500);
        self.shot(&format!("{look}-p5-unknown"));
        self.app.borrow_mut().open_page(&ctx, "shot5");
        self.wait(400);
        self.shot(&format!("{look}-p6-private"));
        self.escape();
        assert!(self.app.borrow().page.is_none());
        self.wait(100);
    }

    /// every screen of the main window, named `<look>-…`
    fn screens(&mut self, look: &str) {
        self.pages(look);
        self.app.borrow_mut().set("kind", "game");
        self.app.borrow_mut().set("view", "grid");
        self.wait(400);
        self.shot(&format!("{look}-1-grid"));
        // (the menu of a tile, by a real right click on it, and the menu inside it)
        let at = self.app.borrow().hit.get(1).map(|(_, r)| r.center()).expect("a tile");
        self.click(at, PointerButton::Secondary);
        self.wait(200);
        self.h.get_by_label("Wine / Proton").hover();
        self.wait(500);
        self.shot(&format!("{look}-3-menu"));
        self.escape();
        self.escape();
        // (parked off the tiles: none is drawn pointed at)
        self.h.event(Event::PointerMoved(Pos2::new(400.0, 30.0)));
        self.app.borrow_mut().set("view", "list");
        self.wait(300);
        self.shot(&format!("{look}-2-list"));
        self.app.borrow_mut().set("view", "grid");
        let first = self.app.borrow().entries.first().map(|e| e.id.clone()).unwrap();
        self.app.borrow_mut().edit(&first);
        self.shot(&format!("{look}-4-edit"));
        let ctx = self.h.ctx.clone();
        if let Some((d, _)) = &mut self.app.borrow_mut().edit {
            d.open_covers(&ctx);
        }
        self.shot(&format!("{look}-7-covers"));
        self.app.borrow_mut().edit = None;
        self.app.borrow_mut().open_settings(&ctx, false);
        self.shot(&format!("{look}-5-settings"));
        for (n, y) in [("b", 520.0), ("c", 1060.0), ("d", 1e6)] {
            if let Some(d) = &mut self.app.borrow_mut().settings {
                d.scroll_at = Some(y);
            }
            self.shot(&format!("{look}-5{n}-settings"));
        }
        self.app.borrow_mut().settings = None;
        self.app.borrow_mut().remove(&first);
        self.shot(&format!("{look}-6-dialog"));
        self.app.borrow_mut().dialogs.clear();
        // (the questions about a folder that's added, a picture for one of two with the same name, and files a
        // move left)
        let games = self.app.borrow().s.games_root.clone();
        self.app.borrow_mut().import_folder(&join(&games, "Hollow Peak"));
        self.shot(&format!("{look}-6b-folder"));
        self.app.borrow_mut().dialogs.clear();
        {
            let mut a = self.app.borrow_mut();
            a.entries[1].name = a.entries[0].name.clone();
            a.entries[1].exe = join(&games, "Hollow Peak Demo/HollowPeak.exe");
            a.ask_cover("/x/picture.png", Some(&first));
        }
        self.shot(&format!("{look}-6c-cover"));
        {
            let mut a = self.app.borrow_mut();
            a.dialogs.clear();
            a.reload();
            let left = ["saves/slot1.sav", "log.txt"].map(|f| format!("/media/old/Hollow Peak/{f}"));
            a.dialogs.push(stayed_behind("/media/old/Hollow Peak", &join(&games, "Hollow Peak"), &left));
        }
        self.shot(&format!("{look}-6d-stayed"));
        self.app.borrow_mut().dialogs.clear();
        self.wait(100);
    }
}

/// the small run window, its form and its loading page, in the look the files give now
fn quickrun(out: &Path, exe: &str, look: &str) {
    use super::super::quickrun::QuickRun;
    let q = Rc::new(RefCell::new(QuickRun::new(exe)));
    let h = q.borrow().height();
    let q2 = q.clone();
    let mut harness = Harness::builder().with_accessibility_check(false).with_size(vec2(500.0, h)).with_pixels_per_point(1.0).wgpu().build_ui(move |ui| q2.borrow_mut().show_frame(ui));
    let frames = |harness: &mut Harness, n: usize| {
        for _ in 0..n {
            harness.step();
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    frames(&mut harness, 12);
    harness.render().unwrap().save(out.join(format!("{look}-8-quickrun.png"))).unwrap();
    q.borrow_mut().fake_loading();
    frames(&mut harness, 8);
    harness.render().unwrap().save(out.join(format!("{look}-9-quickrun-loading.png"))).unwrap();
    q.borrow_mut().end_fake_loading();
}

/// every screen in every look
#[test]
#[ignore]
fn shots() {
    let Some((out, home)) = guard() else { panic!("VESSEL_SHOTS is not set") };
    let only = std::env::var("VESSEL_SHOTS_ONLY").unwrap_or_default();
    let wanted = |name: &str| only.is_empty() || only.split(',').any(|o| name.starts_with(o));
    no_monolith(&home);
    let exe = library(&home);
    page_data(&home);
    store::save_settings(&[("look", "auto".into()), ("round_follow", true.into()), ("roundness", 12.into()), ("theme", "Midnight".into()), ("accent", "".into())]).unwrap();
    let mut b = Bench::new(&out);
    b.wait(600);

    // Without Monolith: as Vessel has always been, dark and light, and its own Roundness
    assert!(!b.app.borrow().look.monolith && !b.app.borrow().t.shell, "no Monolith here");
    if wanted("none") {
        b.screens("none-dark");
        quickrun(&out, &exe, "none-dark");
        b.app.borrow_mut().set("theme", "Light");
        b.taken_up("the Light theme");
        b.screens("none-light");
        b.app.borrow_mut().set("theme", "Midnight");
        for (name, v) in [("none-own-square", 0), ("none-own-round", 28)] {
            store::save_settings(&[("roundness", v.into())]).unwrap();
            b.app.borrow_mut().reload();
            b.taken_up(name);
            b.screens(name);
        }
        store::save_settings(&[("roundness", 12.into())]).unwrap();
        b.app.borrow_mut().reload();
        b.taken_up("Vessel's usual corners");
    }

    // With Monolith: its styles, dark and light, a low and a high Roundness, see-through panels
    let looks: [(&str, &str, bool, Option<f32>); 12] = [
        ("material-dark", "\"style\":\"material\",\"radius\":7", false, None),
        ("material-light", "\"style\":\"material\",\"radius\":7", true, None),
        ("material-low", "\"style\":\"material\",\"radius\":2", false, None),
        ("material-high", "\"style\":\"material\",\"radius\":20", false, None),
        ("terminal", "\"style\":\"terminal\",\"radius\":12", false, None),
        ("concrete", "\"style\":\"concrete\",\"radius\":12", false, None),
        ("cyberpunk", "\"style\":\"cyberpunk\",\"radius\":7", false, None),
        ("aero", "\"style\":\"aero\",\"radius\":7", false, None),
        ("aqua", "\"style\":\"aqua\",\"radius\":7", false, None),
        ("doodle", "\"style\":\"doodle\",\"radius\":7", false, None),
        ("liquid", "\"style\":\"liquid\",\"radius\":7", false, Some(0.5)),
        ("paper-light", "\"style\":\"paper\",\"radius\":7", true, None),
    ];
    for (name, theme, light, see) in looks {
        if !wanted(name) {
            continue;
        }
        monolith(&home, theme, light, see);
        b.wait(1200);
        b.taken_up(name);
        {
            let a = b.app.borrow();
            assert!(a.look.monolith && a.t.shell && a.t.light == light, "{name}: Monolith's look");
            if ["terminal", "concrete", "cyberpunk"].contains(&name) {
                assert!(a.t.square(), "{name} is square");
            }
        }
        b.wait(500);
        b.screens(name);
        quickrun(&out, &exe, name);
    }

    // The choices in Settings, by real clicks: the look changes at once, and Cancel takes it back
    if wanted("switch") {
        monolith(&home, "\"style\":\"material\",\"radius\":20", false, None);
        b.wait(1200);
        b.taken_up("Material for the switches");
        let ctx = b.h.ctx.clone();
        b.app.borrow_mut().open_settings(&ctx, false);
        if let Some(d) = &mut b.app.borrow_mut().settings {
            d.scroll_at = Some(0.0);
        }
        b.wait(300);
        b.h.get_all_by_label("Vessel's own").next().expect("the Look's choice").click();
        b.wait(400);
        assert!(!b.app.borrow().t.shell && b.app.borrow().t.round_shell, "Vessel's own colours, Monolith's corners still");
        b.shot("switch-1-own-look");
        b.h.get_all_by_label("Vessel's own").last().expect("the Roundness's choice").click();
        b.wait(400);
        assert!(!b.app.borrow().t.shell && !b.app.borrow().t.round_shell, "Vessel's own corners too");
        b.shot("switch-2-own-look-own-corners");
        b.h.get_all_by_label("Follow Monolith").next().expect("the Look's choice").click();
        b.wait(400);
        assert!(b.app.borrow().t.shell && !b.app.borrow().t.round_shell, "Monolith's colours with Vessel's corners");
        b.shot("switch-3-monolith-look-own-corners");
        b.h.get_by_label("Cancel").click();
        b.wait(400);
        assert!(b.app.borrow().settings.is_none(), "Cancel closed it");
        assert!(b.app.borrow().t.shell && b.app.borrow().t.round_shell, "Cancel: back to what is saved");
    }

    // Monolith is here, Vessel keeps its own: its theme and its corners, as without Monolith
    if wanted("own") {
        monolith(&home, "\"style\":\"terminal\",\"radius\":12", false, None);
        store::save_settings(&[("look", "own".into()), ("round_follow", false.into())]).unwrap();
        b.app.borrow_mut().reload();
        b.wait(1200);
        b.taken_up("Vessel's own beside Monolith");
        assert!(b.app.borrow().look.monolith && !b.app.borrow().t.shell && !b.app.borrow().t.square());
        b.screens("own-beside-monolith");
        store::save_settings(&[("look", "auto".into()), ("round_follow", true.into())]).unwrap();
    }
    no_monolith(&home);
}
