//! Vessel: a launcher for the games and apps you have outside Steam.
//!
//! Add anything you can run: a Windows .exe (run through Proton, GE-Proton by default, or Wine), a native
//! binary, an AppImage, a script or a plain command such as `flatpak run ...`. Each Windows program gets its own
//! prefix. Everything Vessel knows is in ~/.config/vessel (library.json, settings.json) and
//! ~/.local/share/vessel (covers, icons, logs, prefixes of its own runners).

mod about;
mod achievements;
mod files;
mod imaging;
mod instance;
mod launcher;
mod net;
mod runners;
mod saves;
mod shortcuts;
mod skin;
mod store;
mod task;
mod tray;
mod ui;
mod util;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use store::VERSION;

const HELP: &str = "\
Vessel: a launcher for the games and apps you have outside Steam.

  vessel                 open the window
  vessel --launch ID     run one entry without the window (used by menu shortcuts)
  vessel FILE.exe        open a Windows program (or --open FILE): a small window to run it, pick
                         Proton/Wine and optionally add it to the library, like PortProton
  vessel --run FILE      run a program right away with the default runner, no window
  vessel --check         list the Proton/Wine versions and tools Vessel finds

VESSEL_WAYLAND=1 opens the window as a native Wayland window (files can't be dropped on it then).";

static APPIMAGE: OnceLock<Option<String>> = OnceLock::new();

/// the AppImage Vessel runs from (read before anything can change the environment)
pub fn appimage() -> Option<String> {
    APPIMAGE.get_or_init(|| std::env::var("APPIMAGE").ok().filter(|a| !a.is_empty())).clone()
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sigint(_: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

/// waits for a game started from the command line; Ctrl+C stops it (and is counted)
fn wait_child(mut child: std::process::Child) -> i32 {
    unsafe { libc::signal(libc::SIGINT, on_sigint as *const () as libc::sighandler_t) };
    let mut sent = false;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                use std::os::unix::process::ExitStatusExt;
                return st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0));
            }
            Ok(None) => {}
            Err(_) => return 1,
        }
        if INTERRUPTED.load(Ordering::SeqCst) && !sent {
            sent = true;
            runners::kill_group(child.id(), libc::SIGTERM);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// a menu shortcut / --run for something whose prefix is busy: it's open already, or its last run is stuck (and
/// Proton would wait for that forever). Says so instead of starting nothing; true: busy
fn cli_busy(e: &store::Entry) -> bool {
    let s = store::settings();
    let Some(u) = runners::prefix_use(e, &s) else { return false };
    let (title, msg) = match u.others.first() {
        // (another game has the prefix: starting this one from Vessel would close that, so say whose it is)
        Some(x) => (format!("Can't start {}", e.name),
                    format!("{} is still running in the same prefix. Close that first.", runners::shown_name(x, &s))),
        None => (format!("{} is still running", e.name),
                 "It's open already, or its last run is stuck. Open it from Vessel to stop that and start again.".to_string()),
    };
    eprintln!("vessel: {title}. {msg}");
    runners::notify(&title, &msg);
    true
}

fn cli_launch(eid: &str) -> i32 {
    let lib = match store::read_library() {
        Ok(l) => l,
        Err(ex) => {
            eprintln!("vessel: {ex}");
            runners::notify("Can't start it", &format!("{ex}. Open Vessel to put that right."));
            return 1;
        }
    };
    let Some(e) = lib.into_iter().find(|e| e.id == eid) else {
        eprintln!("vessel: no entry {eid}");
        return 1;
    };
    if cli_busy(&e) {
        return 1;
    }
    let s = store::settings();
    if e.vr && s.start_wivrn {
        runners::start_wivrn();
    }
    let e = runners::pinned(&e, &s);
    let child = match runners::start_process(&e, &s, None, None, false, None) {
        Ok(c) => c,
        Err(ex) => {
            eprintln!("vessel: can't start {}: {ex}", e.name);
            runners::notify(&format!("Can't start {}", e.name), &ex.0);
            return 1;
        }
    };
    // (on a clock that only runs forward: setting the PC's clock mid-game added or took hours, #919)
    let start = std::time::Instant::now();
    let since = std::time::SystemTime::now() - std::time::Duration::from_secs(2);
    launcher::note_started(&e);
    let code = wait_child(child);
    save_playtime(&e, start.elapsed().as_secs_f64());
    if let Some(Err(why)) = saves::after(&e, &s, since) {
        eprintln!("vessel: the saves of {} aren't backed up: {why}", e.name);
        runners::notify(&format!("The saves of {} aren't backed up", e.name), &format!("{}.", util::cap_first(&why)));
    }
    code
}

/// counts what was played from a menu shortcut. A library that can't be written just then is tried a few
/// more times; after that it's said where it is seen, not only on a terminal nobody looks at (#920)
fn save_playtime(e: &store::Entry, secs: f64) {
    let ended = util::now_secs();
    let mut why = String::new();
    for attempt in 0..6 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        match store::try_add_playtime(&e.id, secs, ended) {
            Ok(_) => return,
            Err(x) => why = x,
        }
    }
    eprintln!("vessel: couldn't count the playtime of {}: {why}", e.name);
    if secs >= 1.0 {
        runners::notify(&format!("{}'s playtime isn't saved", e.name),
                        &format!("The time you played ({}) couldn't be written into your library: {why}.", util::human_time(secs as i64)));
    }
}

/// `vessel --run FILE`: runs it right away (its library entry if it has one), no window
fn cli_run(path: &str) -> i32 {
    if !util::isfile(path) {
        eprintln!("vessel: no such file {path}");
        return 1;
    }
    let s = store::settings();
    let (e, known) = shortcuts::quick_entry(path, &s);
    if known {
        return cli_launch(&e.id);
    }
    if cli_busy(&e) {
        return 1;
    }
    match runners::start_process(&e, &s, None, None, false, Some(&runners::quick_log(&e))) {
        Ok(c) => wait_child(c),
        Err(ex) => {
            eprintln!("vessel: can't run {path}: {ex}");
            runners::notify(&format!("Can't run {}", util::basename(path)), &ex.0);
            1
        }
    }
}

/// prints what Vessel finds on this PC, and whether downloads work
fn cli_check() -> i32 {
    let s = store::settings();
    println!("Vessel {VERSION}");
    let pv = runners::proton_versions();
    let names: Vec<String> = pv.iter().map(|v| v.name.clone()).collect();
    let dp = runners::default_proton(&s);
    println!("Proton ({}): {}\n  default: {}", pv.len(), if names.is_empty() { "none".into() } else { names.join(", ") },
             if dp.is_empty() { "-".into() } else { dp });
    let wv = runners::wine_versions();
    let names: Vec<String> = wv.iter().map(|v| v.name.clone()).collect();
    println!("Wine ({}): {}", wv.len(), if names.is_empty() { "none".into() } else { names.join(", ") });
    let xr = runners::xrizer_dir();
    println!("VR: WiVRn {}, xrizer {}",
             if runners::wivrn_running() { "running" } else if runners::which("wivrn-server").is_some() { "installed" } else { "not installed" },
             if xr.is_empty() { "not found".into() } else { xr });
    for tool in ["umu-run", "winetricks", "mangohud", "gamemoderun", "gamescope", "bsdtar"] {
        let found = if tool == "bsdtar" { files::bsdtar() } else { runners::which(tool) };
        println!("{tool}: {}", found.unwrap_or_else(|| "not found".into()));
    }
    match net::http_get("https://api.github.com/", &[], 10) {
        Ok(_) => {
            println!("downloads: ok");
            0
        }
        Err(e) => {
            println!("downloads: FAILED ({e})");
            1
        }
    }
}

/// `clear`: a see-through window (the shell's panels are, with its Panel opacity or Liquid glass)
fn native_options(title: &str, size: [f32; 2], min: [f32; 2], fixed: bool, clear: bool) -> eframe::NativeOptions {
    let icon = imaging::app_icon(128);
    let mut vp = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id("vessel")
        .with_inner_size(size)
        .with_min_inner_size(min)
        .with_drag_and_drop(true)
        .with_transparent(clear)
        .with_icon(egui::IconData { rgba: icon.into_raw(), width: 128, height: 128 });
    if fixed {
        vp = vp.with_max_inner_size(size).with_resizable(false);
    }
    let mut o = eframe::NativeOptions { viewport: vp, ..Default::default() };
    o.run_and_return = true;
    o.persist_window = false;
    // winit only takes dropped files through X11 (XWayland); VESSEL_WAYLAND=1 keeps it a Wayland window
    let wayland = std::env::var("VESSEL_WAYLAND").is_ok_and(|v| v == "1");
    if !wayland && std::env::var("DISPLAY").is_ok_and(|d| !d.is_empty()) {
        o.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    o
}

fn run_window(paths: Vec<String>, installer: Option<instance::Install>, listener: Option<std::os::unix::net::UnixListener>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let wake: Arc<Mutex<Option<egui::Context>>> = Default::default();
    let _ = tray::TARGET.set((tx.clone(), wake.clone()));
    if let Some(l) = listener {
        instance::listen(l, tx, wake.clone());
    }
    // new GE-Proton releases, a little after start and every few hours (if Settings say so)
    net::watch_ge(wake.clone());
    launcher::end_on_signals();
    let (launcher, lrx) = launcher::Launcher::new();
    let app = Rc::new(RefCell::new(ui::app::VesselApp::new(launcher, lrx, rx, wake.clone())));
    app.borrow_mut().pending_paths = paths;
    app.borrow_mut().pending_installers.extend(installer);
    loop {
        app.borrow_mut().new_window = true;
        let clear = app.borrow().sees_through();
        app.borrow_mut().clear = clear;
        let a = app.clone();
        let r = eframe::run_native("Vessel", native_options("Vessel", [1100.0, 720.0], [700.0, 460.0], false, clear),
                                   Box::new(move |_cc| Ok(Box::new(ui::app::Wrapper(a)))));
        *wake.lock().unwrap() = None;
        if let Err(e) = r {
            eprintln!("vessel: the window couldn't open: {e}");
            break;
        }
        let mut a = app.borrow_mut();
        if a.quit || !a.hidden {
            break;
        }
        // in the tray: the window comes back for a click on the icon or another start of Vessel
        if a.wait_in_tray() {
            break;
        }
    }
    // (whichever way it ends: what was played and isn't in the library yet goes there first, and a write
    // of it that's under way is waited for, #921)
    if let Err(e) = app.borrow().launcher.save_running() {
        eprintln!("vessel: playtime wasn't saved: {e}");
    }
    instance::close();
}

fn main() {
    appimage();
    // (a name that isn't text, out of an old archive, ended Vessel here without a word: it's said now)
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let first = args.first().map(|s| s.as_str()).unwrap_or("");
    if !["-h", "--help", "-v", "--version", "--render-icon"].contains(&first) {
        shortcuts::migrate_from_hangar();
    }
    if !first.starts_with('-') || first == "--open" {
        store::tidy_logs();
    }
    match first {
        "--check" => std::process::exit(cli_check()),
        "--launch" if args.len() >= 2 => std::process::exit(cli_launch(&args[1])),
        "--run" if args.len() >= 2 => std::process::exit(cli_run(&util::abspath(&util::expanduser(&args[1])))),
        "-h" | "--help" => {
            println!("{HELP}");
            return;
        }
        "-v" | "--version" => {
            println!("Vessel {VERSION}");
            return;
        }
        // for the AppImage build: the icon as a PNG
        "--render-icon" if args.len() >= 3 => {
            let size = args[1].parse().unwrap_or(256);
            let path = args[2].clone();
            std::process::exit(if imaging::app_icon(size).save(&path).is_ok() { 0 } else { 1 });
        }
        _ => {}
    }
    // keep the file manager's "open with" pointing at this copy (an AppImage that moved, a new version)
    if store::settings().exe_opener {
        if let Err(e) = shortcuts::register_opener(true) {
            eprintln!("vessel: opening .exe files isn't set up right: {e}");
        }
    }
    let open = args.iter().any(|a| a == "--open");
    let mut paths: Vec<String> = args.iter().filter(|a| *a != "--open" && util::exists(a)).map(|a| util::abspath(a)).collect();
    let mut installer = None;
    // one program opened from the file manager (or `vessel FILE.exe`): the small run window, PortProton-style
    if paths.len() == 1 && util::isfile(&paths[0]) && !files::is_archive(&paths[0]) && (runners::is_windows(&paths[0]) || open) {
        let q = Rc::new(RefCell::new(ui::quickrun::QuickRun::new(&paths[0])));
        let (title, h) = (q.borrow().title(), q.borrow().height());
        let clear = q.borrow().sees_through();
        q.borrow_mut().clear = clear;
        let q2 = q.clone();
        if let Err(e) = eframe::run_native("Vessel", native_options(&title, [500.0, h], [500.0, h], true, clear),
                                           Box::new(move |_cc| Ok(Box::new(ui::quickrun::Wrapper(q2))))) {
            eprintln!("vessel: the window couldn't open: {e}");
            std::process::exit(1);
        }
        // the installer goes through the main window, which finds the installed game and adds it
        installer = q.borrow_mut().install.take();
        if installer.is_none() {
            return;
        }
        paths.clear();
    }
    // one Vessel at a time: starting it again brings back the running one, which may be hidden in the tray,
    // and hands it the files
    match instance::start(&paths, installer.as_ref()) {
        instance::Start::HandedOver => {}
        instance::Start::First(listener) => run_window(paths, installer, listener),
    }
}

#[cfg(test)]
mod parity {
    //! compares with the Python Vessel: VESSEL_PARITY_IN (cases, JSON) → VESSEL_PARITY_OUT (results)
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn python_parity() {
        let Ok(input) = std::env::var("VESSEL_PARITY_IN") else { return };
        let cases: Value = serde_json::from_str(&std::fs::read_to_string(input).unwrap()).unwrap();
        let s = store::settings();
        let host = runners::host_env();
        let mut out = serde_json::Map::new();
        let mut names = serde_json::Map::new();
        for p in cases["paths"].as_array().unwrap() {
            let p = p.as_str().unwrap();
            let icon = files::exe_icon(p).map(|d| hex::encode(<md5::Md5 as md5::Digest>::digest(&d))).unwrap_or_default();
            let (eac, be) = runners::looks_anticheat(p);
            names.insert(p.into(), json!({
                "guess": util::guess_name(p), "archive": util::archive_name(p), "slug": util::slug(&util::guess_name(p)),
                "installer": files::is_installer(p), "is_archive": files::is_archive(p), "icon": icon,
                "vr": runners::looks_vr(p), "eac": eac, "be": be, "steamworks": runners::uses_steamworks(p),
                "native": files::is_native_program(p),
            }));
        }
        out.insert("paths".into(), Value::Object(names));
        let mut folders = serde_json::Map::new();
        for f in cases["folders"].as_array().unwrap() {
            let f = f.as_str().unwrap();
            folders.insert(f.into(), json!(files::find_programs(f, 0.0, 6).into_iter().take(3).collect::<Vec<_>>()));
        }
        out.insert("folders".into(), Value::Object(folders));
        let mut opts = serde_json::Map::new();
        for o in cases["options"].as_array().unwrap() {
            let o = o.as_str().unwrap();
            opts.insert(o.into(), match runners::parse_launch_options(o) {
                Ok(l) => json!([l.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::BTreeMap<_, _>>(), l.pre, l.args]),
                Err(e) => json!(e.0),
            });
        }
        out.insert("options".into(), Value::Object(opts));
        let mut cmds = serde_json::Map::new();
        for e in store::library() {
            let r = match runners::build_command(&e, &s, None, None, false) {
                Ok(l) => {
                    let diff: std::collections::BTreeMap<String, String> = l.env.iter()
                        .filter(|(k, v)| host.get(*k) != Some(v) && *k != "PATH").map(|(k, v)| (k.clone(), v.clone())).collect();
                    json!({"cmd": l.cmd, "env": diff, "cwd": l.cwd})
                }
                Err(x) => json!(x.0),
            };
            cmds.insert(e.id.clone(), json!({"build": r, "label": runners::runner_label(&e, &s), "prefix": runners::prefix_of(&e, &s),
                                             "wineprefix": runners::wine_prefix(&e, &s)}));
        }
        out.insert("entries".into(), Value::Object(cmds));
        out.insert("protons".into(), json!(runners::proton_versions().iter().map(|v| [v.name.clone(), v.path.clone()]).collect::<Vec<_>>()));
        out.insert("wines".into(), json!(runners::wine_versions().iter().map(|v| [v.name.clone(), v.path.clone()]).collect::<Vec<_>>()));
        out.insert("libraries".into(), json!(runners::steam_libraries()));
        let mut sorted: Vec<String> = store::library().into_iter().map(|e| e.name).collect();
        sorted.sort_by(|a, b| util::natural_cmp(a, b));
        out.insert("sorted".into(), json!(sorted));
        out.insert("times".into(), json!([0, 30, 59, 60, 3599, 3600, 7322, 100000].iter().map(|t| util::human_time(*t)).collect::<Vec<_>>()));
        let now = util::now_secs();
        out.insert("whens".into(), json!([0, now, now - 86400, now - 5 * 86400, now - 40 * 86400].iter().map(|t| util::human_when(*t)).collect::<Vec<_>>()));
        out.insert("pw".into(), json!(cases["pw"].as_object().map(|r| store::password_ok("hunter2", r) && !store::password_ok("x", r))));
        std::fs::write(std::env::var("VESSEL_PARITY_OUT").unwrap(), serde_json::to_string_pretty(&Value::Object(out)).unwrap()).unwrap();
    }
}
