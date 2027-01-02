//! Strata: a small file manager that wears the desktop's colours and icons, and converts files.

// (settings.rs writes its long list in one json!())
#![recursion_limit = "256"]

#[macro_use]
mod i18n;
mod actions;
mod app;
mod chooser;
mod chosen;
mod clip;
mod compare;
mod dragout;
mod convert;
mod dir;
mod exif;
mod fonts;
mod git;
mod glass;
mod gz;
mod icons;
mod inside;
mod keys;
mod lan;
mod marks;
mod mime;
mod moves;
mod net;
mod open;
mod phones;
mod ops;
mod pace;
mod parent;
mod places;
mod pops;
mod preview;
mod gathered;
mod rar;
mod recent;
mod rename;
mod search;
mod service;
mod settings;
mod share;
mod side_icons;
#[cfg(test)]
mod shots;
mod skin;
mod sizes;
mod smaller;
mod sums;
mod tags;
mod tidy;
mod theme;
mod thumbs;
mod tree;
mod udisks;
mod ui;
mod util;
mod wallpaper;
mod winsize;

use std::path::PathBuf;

use dir::Place;

// (not words: what --help prints stays English, as other programs' own does)
const HELP: &str = "Strata, a file manager

  strata [FOLDER…]     open the folders (each in a tab); with none, your home folder
  strata trash:        open the trash
  strata --select FILE…       open their folders with them selected
  strata --properties FILE…   the same, and their properties
  strata --import DRIVE       offer to copy a camera's photos into Pictures
  strata --autorun DRIVE      ask whether to run a drive's own program
  strata --present     a window to show to others: home, no previews, your tabs left alone
  strata --service     serve org.freedesktop.FileManager1 (started by D-Bus)
  strata --portal      serve the desktop portal's file chooser (started by D-Bus)
  strata --chooser on|off|status   make Strata the window other apps open and save files in
  strata --automount   mount drives as they are plugged in (Settings → Drives turns it on)
  strata --version
  strata --help

A file given instead of a folder opens its folder.";

/// what was asked for on the command line: folders, files (their folder), file:// addresses
fn place_of(arg: &str) -> Place {
    if arg == "trash:" || arg == "trash:/" || arg == "trash:///" {
        return Place::Trash;
    }
    let path = util::path_of_uri(arg).unwrap_or_else(|| util::expand(arg));
    let path = if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) };
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    if path.is_dir() {
        Place::Dir(path)
    } else {
        Place::Dir(path.parent().map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(util::home))
    }
}

fn main() {
    // (memory given back when it is let go: a big block (a picture being read) is the system's
    // own again the moment it's freed, and no more than two pools of small ones. glibc kept
    // each worker's pool at the most it ever held: a folder of photos shown once cost 39 MB for
    // as long as the window stayed open (#58))
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 512 * 1024);
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    let _ = ui::fps::BORN.set(std::time::Instant::now());
    let mut start = Vec::new();
    let mut select: Vec<PathBuf> = Vec::new();
    let (mut selecting, mut props) = (false, false);
    // (a drive plugged in: what the automount helper asks about)
    let mut ask: Option<(bool, PathBuf)> = None;
    let mut next_ask: Option<bool> = None;
    // (picking for another app: what it asked, from the portal service (#116))
    let mut pick: Option<chooser::Ask> = None;
    let mut next_pick = false;
    let mut next_chooser = false;
    let mut presenting = false;
    // (a name that isn't UTF-8: as its address, which keeps every byte; it ended Strata at once)
    let args = std::env::args_os().skip(1).map(|a| a.into_string().unwrap_or_else(|a| util::uri_of(&std::path::absolute(&a).unwrap_or(a.into()))));
    for a in args {
        if std::mem::take(&mut next_pick) {
            // ("-": by its pipe, as the portal service does)
            let text = if a == "-" { std::io::read_to_string(std::io::stdin()).unwrap_or_default() } else { a.clone() };
            match chooser::Ask::from_json(&text) {
                Some(ask) => pick = Some(ask),
                None => {
                    eprintln!("strata: --pick: that isn't a request");
                    std::process::exit(2);
                }
            }
            continue;
        }
        if std::mem::take(&mut next_chooser) {
            match a.as_str() {
                "on" | "off" => match chosen::set(a == "on") {
                    Ok(more) => println!("{}{}", if a == "on" { "Other apps open and save files in Strata from your next login (browsers: after they are started again)." } else { "Other apps open and save files as they did before, from your next login." }, if more.is_empty() { String::new() } else { format!("\n{more}.") }),
                    Err(e) => {
                        eprintln!("strata: {e}");
                        std::process::exit(1);
                    }
                },
                // (Monolith, at each login)
                "refresh" => chosen::refresh(),
                "status" => {
                    println!("{}", if chosen::is_on() { "on" } else { "off" });
                    if let Some(m) = chosen::missing() {
                        println!("Not all of it: {m} Run strata --chooser on again.");
                    }
                }
                _ => {
                    eprintln!("strata: --chooser on, off or status");
                    std::process::exit(2);
                }
            }
            return;
        }
        match a.as_str() {
            "--chooser" => next_chooser = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("strata {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            // (what tar is given to squeeze a .tar.gz with, on every core: gz.rs)
            g if g == "--gzip" || g.starts_with("--gzip=") => std::process::exit(gz::run(g.strip_prefix("--gzip=").and_then(|n| n.parse().ok()).unwrap_or(6))),
            "--service" => {
                if let Err(e) = service::run() {
                    eprintln!("strata: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--portal" => {
                if let Err(e) = chooser::run() {
                    eprintln!("strata: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--pick" => next_pick = true,
            "--automount" => {
                if let Err(e) = udisks::helper() {
                    eprintln!("strata: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--select" => selecting = true,
            "--present" => presenting = true,
            "--import" => next_ask = Some(true),
            "--autorun" => next_ask = Some(false),
            _ if next_ask.is_some() => {
                let p = PathBuf::from(&a);
                start.push(Place::Dir(p.clone()));
                ask = Some((next_ask.take().unwrap_or(true), p));
            }
            "--properties" => {
                selecting = true;
                props = true;
            }
            _ if selecting => {
                let p = util::path_of_uri(&a).unwrap_or_else(|| util::expand(&a));
                let p = if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) };
                if let (Some(dir), Some(name)) = (p.parent().filter(|d| d.is_dir()), p.file_name()) {
                    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
                    // (the thing itself in its real folder: a link stays the link, not what it
                    // points to (#100))
                    select.push(dir.join(name));
                    let place = Place::Dir(dir);
                    if !start.contains(&place) {
                        start.push(place);
                    }
                }
            }
            _ => start.push(place_of(&a)),
        }
    }
    if presenting && start.is_empty() {
        start.push(Place::Dir(util::home()));
    }
    if let Some(ask) = &pick {
        start = vec![Place::Dir(ask.folder.clone().filter(|d| d.is_dir()).or_else(|| places::downloads().filter(|_| ask.save)).unwrap_or_else(util::home))];
    }
    let title = pick.as_ref().map(|a| a.title.clone()).unwrap_or_else(|| "Strata".into());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_app_id("strata").with_title(title).with_inner_size(winsize::at_start(pick.is_some())).with_min_inner_size(winsize::LEAST).with_transparent(true),
        // (Ctrl+C/X/V come as keys: on files they copy and paste files, in a text field app.rs
        // turns them back into the text's own copy and paste)
        clipboard_shortcuts: false,
        ..Default::default()
    };
    fn dragout_for(cc: &eframe::CreationContext) -> Option<dragout::DragOut> {
        use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
        let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (cc.display_handle().ok()?.as_raw(), cc.window_handle().ok()?.as_raw()) else { return None };
        dragout::DragOut::new(d.display.as_ptr(), w.surface.as_ptr())
    }
    /// the window on top of the one that asked
    fn child_of(cc: &eframe::CreationContext, parent: &str) {
        use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
        if let (Ok(d), Ok(w)) = (cc.display_handle(), cc.window_handle()) {
            if let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (d.as_raw(), w.as_raw()) {
                parent::child_of(d.display.as_ptr(), w.surface.as_ptr(), parent);
            }
        }
    }
    /// what's behind the window can be shown as glass, or blurred: asked before the colours are read
    fn glass_for(cc: &eframe::CreationContext) {
        use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
        if let (Ok(d), Ok(w)) = (cc.display_handle(), cc.window_handle()) {
            if let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (d.as_raw(), w.as_raw()) {
                glass::start(d.display.as_ptr(), w.surface.as_ptr());
            }
        }
    }
    let r = eframe::run_native("strata", options, Box::new(move |cc| {
        glass_for(cc);
        let mut app = app::App::new(&cc.egui_ctx, start);
        app.sh.presenting = presenting;
        if pick.is_none() {
            udisks::resume(&app.sh.settings);
        }
        if let Some(ask) = pick {
            child_of(cc, &ask.parent);
            app.pick = Some(app::Pick::new(ask));
        }
        app.dragout = dragout_for(cc);
        if let Some(d) = &app.dragout {
            d.set_ctx(&cc.egui_ctx);
        }
        app.reveal(select, props);
        if let Some((import, at)) = ask {
            app.ask_drive(import, at, &cc.egui_ctx);
        }
        Ok(Box::new(ui::Window(app)))
    }));
    if let Err(e) = r {
        eprintln!("strata: {e}");
        std::process::exit(1);
    }
}
