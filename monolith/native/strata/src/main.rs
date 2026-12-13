//! Strata: a small file manager that wears the desktop's colours and icons, and converts files.

mod actions;
mod app;
mod clip;
mod dragout;
mod convert;
mod dir;
mod exif;
mod fonts;
mod git;
mod icons;
mod keys;
mod lan;
mod marks;
mod mime;
mod net;
mod open;
mod ops;
mod places;
mod preview;
mod recent;
mod rename;
mod search;
mod service;
mod settings;
mod share;
#[cfg(test)]
mod shots;
mod skin;
mod sizes;
mod tags;
mod theme;
mod thumbs;
mod tree;
mod udisks;
mod ui;
mod util;

use std::path::PathBuf;

use dir::Place;

const HELP: &str = "Strata, a file manager

  strata [FOLDER…]     open the folders (each in a tab); with none, your home folder
  strata trash:        open the trash
  strata --select FILE…       open their folders with them selected
  strata --properties FILE…   the same, and their properties
  strata --import DRIVE       offer to copy a camera's photos into Pictures
  strata --autorun DRIVE      ask whether to run a drive's own program
  strata --service     serve org.freedesktop.FileManager1 (started by D-Bus)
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
    let _ = ui::fps::BORN.set(std::time::Instant::now());
    let mut start = Vec::new();
    let mut select: Vec<PathBuf> = Vec::new();
    let (mut selecting, mut props) = (false, false);
    // (a drive plugged in: what the automount helper asks about)
    let mut ask: Option<(bool, PathBuf)> = None;
    let mut next_ask: Option<bool> = None;
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("strata {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--service" => {
                if let Err(e) = service::run() {
                    eprintln!("strata: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--automount" => {
                if let Err(e) = udisks::helper() {
                    eprintln!("strata: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--select" => selecting = true,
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
                if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                    let place = Place::Dir(std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()));
                    if !start.contains(&place) {
                        start.push(place);
                    }
                    select.push(std::fs::canonicalize(&p).unwrap_or(p));
                }
            }
            _ => start.push(place_of(&a)),
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_app_id("strata").with_title("Strata").with_inner_size([1040.0, 680.0]).with_min_inner_size([460.0, 320.0]).with_transparent(true),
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
    let r = eframe::run_native("strata", options, Box::new(move |cc| {
        let mut app = app::App::new(&cc.egui_ctx, start);
        app.dragout = dragout_for(cc);
        app.reveal(select, props);
        if let Some((import, at)) = ask {
            app.ask_drive(import, at);
        }
        Ok(Box::new(ui::Window(app)))
    }));
    if let Err(e) = r {
        eprintln!("strata: {e}");
        std::process::exit(1);
    }
}
