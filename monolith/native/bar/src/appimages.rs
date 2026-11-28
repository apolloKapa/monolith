//! AppImages (Mod+I), as the shell's core/AppImages.qml and apps/AppImagesWindow.qml: the folder
//! (software.appimages, ~/Appimages) watched, and an AppImage put there set up like an installed app
//! (its entry in the launcher and the dock, its icon: scripts/appimages.py sync); a window listing
//! them, each with Remove (its entry taken away; the file kept, or deleted too).

use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: u32 = 760;
pub const H: u32 = 640;

fn settings() -> Value { crate::prefs::load() }

pub fn folder() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let f = settings()["software"]["appimages"].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{home}/Appimages"));
    if let Some(r) = f.strip_prefix('~') { format!("{home}{r}") } else { f }
}

fn script() -> Option<std::path::PathBuf> { Some(crate::makepal::shell_dir()?.join("scripts/appimages.py")) }

/// scripts/appimages.py with these words (waited for)
fn run(args: &[&str]) -> Option<Vec<u8>> {
    let o = Command::new("python3").arg(script()?).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then_some(o.stdout)
}

/// set up whatever is in the folder and not yet (and drop entries whose file went)
pub fn sync() { let _ = run(&["sync", &folder()]); }

/// the folder watched (unless software.appimagesAuto is off): an AppImage arriving, leaving or
/// finished copying is synced a moment later; once a few seconds after the start too
pub fn watch() {
    if settings()["software"]["appimagesAuto"].as_bool() == Some(false) { return; }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(8));
        let f = folder();
        let _ = std::fs::create_dir_all(&f);
        let _ = run(&["sync", &f]);
        let child = unsafe {
            Command::new("inotifywait").args(["-m", "-q", "-e", "close_write,moved_to,moved_from,delete", "--format", "%f"]).arg(&f)
                .stdout(Stdio::piped()).stderr(Stdio::null())
                .pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) })
                .spawn()
        };
        match child {
            Ok(mut c) => {
                let Some(out) = c.stdout.take() else { return };
                let (tx, rx) = std::sync::mpsc::channel::<()>();
                std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) { if l.to_lowercase().ends_with(".appimage") && tx.send(()).is_err() { return; } });
                // (a run of changes, a copy finishing: one sync 1.5 s after the last)
                loop {
                    if rx.recv().is_err() { return; }
                    while rx.recv_timeout(Duration::from_millis(1500)).is_ok() {}
                    let _ = run(&["sync", &folder()]);
                }
            }
            // (no inotifywait: the folder looked at every 30 s)
            Err(_) => {
                let names = || -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.to_lowercase().ends_with(".appimage")).collect(); v.sort(); v };
                let mut seen = names();
                loop {
                    std::thread::sleep(Duration::from_secs(30));
                    let now = names();
                    if now != seen { seen = now; let _ = run(&["sync", &folder()]); }
                }
            }
        }
    });
}

#[derive(Clone, Debug)]
pub struct Item { pub file: String, pub name: String, pub comment: String, pub added: bool, pub size: u64 }

pub fn list() -> Vec<Item> {
    let Some(out) = run(&["list", &folder()]) else { return Vec::new() };
    let v: Value = serde_json::from_slice(&out).unwrap_or_default();
    v["items"].as_array().into_iter().flatten().filter_map(|i| Some(Item {
        file: i["file"].as_str()?.to_string(), name: i["name"].as_str().unwrap_or("").to_string(), comment: i["comment"].as_str().unwrap_or("").to_string(),
        added: i["added"].as_bool() == Some(true), size: i["size"].as_u64().unwrap_or(0),
    })).collect()
}

/// one set up like an installed app (kept where it is)
pub fn add(file: &str) -> bool { run(&["add", file, &folder(), "--keep"]).is_some() }

/// its entry away (`delete`: the file too)
pub fn remove(file: &str, delete: bool) -> bool {
    let mut a = vec!["remove", file];
    if delete { a.push("--delete"); }
    run(&a).is_some()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Close, Folder, Remove(usize), Delete(usize), Keep, Sync }

pub struct State { pub items: Vec<Item>, pub scroll: f32, pub max_scroll: f32, pub confirm: Option<usize>, pub hover: Option<Hit> }

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let hair = c.hair;
    let (card, frame, on_primary) = (c.card(), c.frame(), c.m("on_primary", (0, 0, 0), 1.0));
    let mut hits = Vec::new();
    Painter::pill(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, hair);
    crate::notify::clear_inside(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s);
    Painter::pill(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s, frame);
    // the header
    Painter::pill(&mut pm, 18.0 * s, 18.0 * s, 44.0 * s, 44.0 * s, 13.0 * s, accent);
    glyph_f(p, &mut pm, "deployed_code", 40.0, 40.0, 24.0, on_primary, s, true);
    p.text_k(&mut pm, "AppImages", 74.0 * s, 32.0 * s, 18.0 * s, text, 5);
    let home = std::env::var("HOME").unwrap_or_default();
    let fol = folder().replacen(&home, "~", 1);
    p.text_k(&mut pm, &format!("Put one in {fol} and it's set up like an installed app: in the launcher and the dock"), 74.0 * s, 52.0 * s, 11.5 * s, sub, 0);
    glyph_f(p, &mut pm, "close", wl - 34.0, 34.0, 22.0, if st.hover == Some(Hit::Close) { text } else { sub }, s, false);
    hits.push((wl - 52.0, 16.0, 36.0, 36.0, Hit::Close));
    // the folder: open it, look again
    let y = 80.0;
    Painter::pill(&mut pm, 18.0 * s, y * s, (wl - 36.0) * s, 56.0 * s, 14.0 * s, high);
    glyph_f(p, &mut pm, "folder_open", 44.0, y + 28.0, 20.0, text, s, false);
    p.text_k(&mut pm, "Drop AppImages into the folder", 68.0 * s, (y + 20.0) * s, 13.5 * s, text, 0);
    p.text_k(&mut pm, "They're added a moment later; one that's already set up stays as it is", 68.0 * s, (y + 38.0) * s, 11.0 * s, sub, 0);
    let mut bx = wl - 18.0 - 16.0;
    for (label, hit) in [("Open the folder", Hit::Folder), ("Look again", Hit::Sync)] {
        let bw = p.width(label, 12.5 * s) / s + 32.0;
        bx -= bw;
        Painter::pill(&mut pm, bx * s, (y + 11.0) * s, bw * s, 34.0 * s, 10.0 * s, if st.hover == Some(hit) { text } else { highest });
        p.text_k(&mut pm, label, (bx + 16.0) * s, (y + 28.0) * s, 12.5 * s, if st.hover == Some(hit) { card } else { text }, 0);
        hits.push((bx, y + 11.0, bw, 34.0, hit));
        bx -= 8.0;
    }
    // the list
    let top = y + 70.0;
    let bottom = hl - 18.0;
    p.text_k(&mut pm, &format!("{} {}", st.items.len(), if st.items.len() == 1 { "AppImage" } else { "AppImages" }), 24.0 * s, (top + 8.0) * s, 12.0 * s, sub, 0);
    let mut ry = top + 24.0 - st.scroll;
    let items = st.items.clone();
    for (i, it) in items.iter().enumerate() {
        let rh = 60.0;
        if ry + rh > top + 20.0 && ry < bottom {
            Painter::pill(&mut pm, 18.0 * s, ry * s, (wl - 36.0) * s, rh * s, 14.0 * s, card);
            glyph_f(p, &mut pm, if it.added { "check_circle" } else { "pending" }, 44.0, ry + rh / 2.0, 20.0, if it.added { accent } else { sub }, s, it.added);
            p.text_k(&mut pm, &crate::secure::cap(it.name.clone(), 40), 68.0 * s, (ry + 21.0) * s, 13.5 * s, text, 5);
            let meta = format!("{} · {:.0} MB", if it.comment.is_empty() { std::path::Path::new(&it.file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { crate::secure::cap(it.comment.clone(), 60) }, it.size as f64 / 1e6);
            p.text_k(&mut pm, &meta, 68.0 * s, (ry + 40.0) * s, 11.0 * s, sub, 0);
            if st.confirm == Some(i) {
                // (remove it: the entry only, or the file too)
                let mut bx = wl - 18.0 - 14.0;
                for (label, hit, col) in [("Delete the file too", Hit::Delete(i), danger), ("Keep the file", Hit::Keep, highest)] {
                    let bw = p.width(label, 12.0 * s) / s + 28.0;
                    bx -= bw;
                    Painter::pill(&mut pm, bx * s, (ry + 13.0) * s, bw * s, 34.0 * s, 10.0 * s, if st.hover == Some(hit) { alpha(col, 0.8) } else { col });
                    p.text_k(&mut pm, label, (bx + 14.0) * s, (ry + 30.0) * s, 12.0 * s, if col == danger { card } else { text }, 0);
                    hits.push((bx, ry + 13.0, bw, 34.0, hit));
                    bx -= 8.0;
                }
            } else {
                let bw = 92.0;
                let bx = wl - 18.0 - 14.0 - bw;
                Painter::pill(&mut pm, bx * s, (ry + 13.0) * s, bw * s, 34.0 * s, 10.0 * s, if st.hover == Some(Hit::Remove(i)) { highest } else { high });
                p.text_k(&mut pm, "Remove", (bx + 20.0) * s, (ry + 30.0) * s, 12.5 * s, text, 0);
                hits.push((bx, ry + 13.0, bw, 34.0, Hit::Remove(i)));
            }
        }
        ry += rh + 6.0;
    }
    if items.is_empty() { p.text_k(&mut pm, "None yet: put an AppImage in the folder", 24.0 * s, (top + 50.0) * s, 13.0 * s, sub, 0); }
    st.max_scroll = (ry + st.scroll - bottom).max(0.0);
    hits.retain(|h| h.1 < top + 20.0 || (h.1 + h.3 > top + 20.0 && h.1 < bottom));
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}
