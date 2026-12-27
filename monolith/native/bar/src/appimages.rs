//! AppImages (Mod+I), as the shell's core/AppImages.qml and apps/AppImagesWindow.qml: the folder
//! (software.appimages, ~/Appimages) watched, and an AppImage put there set up like an installed app
//! (its entry in the launcher and the dock, its icon: scripts/appimages.py sync); a window listing
//! them, each to run, add to your apps, take out of them or delete; an AppImage dropped on the
//! window (from the file manager, the browser's downloads) is set up the same way.

use std::io::{BufRead, BufReader};
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: u32 = 760;
pub const H: u32 = 680;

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
/// finished copying is synced a moment later; once a few seconds after the start too. The switch
/// and the folder are looked at again every few seconds: they were read once at the start, so a
/// new folder kept the old one watched, and turning it on or off did nothing till a restart (#34)
pub fn watch() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(8));
        // (each watcher's word comes tagged with its folder: one for a folder no longer watched is let go)
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let mut cur: Option<(String, Option<std::process::Child>)> = None;
        let names = |f: &str| -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.to_lowercase().ends_with(".appimage")).collect(); v.sort(); v };
        let mut seen: Vec<String> = Vec::new();
        let mut polled = std::time::Instant::now();
        let mut began = polled;
        loop {
            let want = (settings()["software"]["appimagesAuto"].as_bool() != Some(false)).then(folder);
            // (the watcher ended (the folder gone, inotifywait killed): started again, it stopped
            // for good and new AppImages were missed (#708))
            // (at once, it can't watch there (a folder on a drive that isn't in, no watches left):
            // looked at every 30 s instead, or it was started again every five seconds for good)
            if let Some((f, Some(c))) = &mut cur { if !matches!(c.try_wait(), Ok(None)) { cur = (began.elapsed() < Duration::from_secs(20)).then(|| (f.clone(), None)); } }
            if want != cur.as_ref().map(|c| c.0.clone()) {
                if let Some((_, Some(mut c))) = cur.take() { let _ = c.kill(); let _ = c.wait(); }
                cur = None;
                if let Some(f) = want {
                    let _ = std::fs::create_dir_all(&f);
                    let _ = run(&["sync", &f]);
                    let mut cmd = Command::new("inotifywait");
                    cmd.args(["-m", "-q", "-e", "close_write,moved_to,moved_from,delete", "--format", "%f"]).arg(&f).stdout(Stdio::piped()).stderr(Stdio::null());
                    #[cfg(target_os = "linux")]
                    unsafe { cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
                    let child = cmd.spawn().ok().map(|mut c| {
                        if let Some(out) = c.stdout.take() {
                            let (tx, tag) = (tx.clone(), f.clone());
                            std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) { if l.to_lowercase().ends_with(".appimage") && tx.send(tag.clone()).is_err() { return; } });
                        }
                        c
                    });
                    seen = names(&f);
                    polled = std::time::Instant::now();
                    began = polled;
                    cur = Some((f, child));
                }
            }
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(from) if cur.as_ref().is_some_and(|c| c.0 == from) => {
                    // (a run of changes, a copy finishing: one sync 1.5 s after the last)
                    while rx.recv_timeout(Duration::from_millis(1500)).is_ok() {}
                    let _ = run(&["sync", &from]);
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    // (no inotifywait: the folder looked at every 30 s)
                    if let Some((f, None)) = &cur {
                        if polled.elapsed() >= Duration::from_secs(30) {
                            polled = std::time::Instant::now();
                            let now = names(f);
                            if now != seen { seen = now; let _ = run(&["sync", f]); }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

#[derive(Clone, Debug)]
pub struct Item { pub file: String, pub name: String, pub comment: String, pub icon: String, pub added: bool, pub in_folder: bool, pub size: u64 }

pub fn list() -> Vec<Item> {
    let Some(out) = run(&["list", &folder()]) else { return Vec::new() };
    let v: Value = serde_json::from_slice(&out).unwrap_or_default();
    v["items"].as_array().into_iter().flatten().filter_map(|i| Some(Item {
        file: i["file"].as_str()?.to_string(), name: i["name"].as_str().unwrap_or("").to_string(), comment: i["comment"].as_str().unwrap_or("").to_string(),
        icon: i["icon"].as_str().unwrap_or("").to_string(), added: i["added"].as_bool() == Some(true), in_folder: i["inFolder"].as_bool() != Some(false), size: i["size"].as_u64().unwrap_or(0),
    })).collect()
}

/// one set up like an installed app: moved into the folder, or (`keep`) left where it is. The
/// helper's answer: {ok, file, name} or {ok: false, error}
pub fn add(file: &str, keep: bool) -> Value {
    let f = folder();
    let _ = std::fs::create_dir_all(&f);
    let mut a = vec!["add", f.as_str(), file];
    if keep { a.push("--keep"); }
    match run(&a) { Some(out) => serde_json::from_slice(&out).unwrap_or_default(), None => serde_json::json!({ "ok": false, "error": "It couldn't be set up" }) }
}

/// its entry away (`delete`: the file too)
pub fn remove(file: &str, delete: bool) -> bool {
    let mut a = vec!["remove", file];
    if delete { a.push("--delete"); }
    run(&a).is_some()
}

/// the files in a drop (text/uri-list): the local ones, as paths
pub fn dropped(uris: &str) -> Vec<String> {
    let unescape = |s: &str| -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() {
                if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) { out.push(v); i += 3; continue; }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).to_string()
    };
    uris.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.strip_prefix("file://")).map(|r| unescape(r.strip_prefix("localhost").unwrap_or(r))).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Close, Folder, KeepFiles, Run(usize), Add(usize), Remove(usize), Delete(usize), OpenJob(usize) }

/// one being set up: its name, its file, working / done / failed, and why it failed
#[derive(Clone, Debug)]
pub struct Job { pub name: String, pub file: String, pub state: u8, pub error: String }

pub struct State {
    pub items: Vec<Item>, pub scroll: f32, pub max_scroll: f32,
    /// the list as drawn: gliding to `scroll` after a wheel's notch
    pub glide: crate::draw::Glide,
    /// the row whose Delete was pressed once ("Delete the file?"), and when
    /// Delete pressed once: the row, when, and the file it was for (#706: the list can change under
    /// it, another one finishing its setup, and the row then be another file's)
    pub confirm: Option<(usize, std::time::Instant, String)>,
    pub hover: Option<Hit>,
    /// something being dragged over the window, and what's being set up
    pub drop_hover: bool, pub jobs: Vec<Job>,
    pub icons: Option<crate::icons::Icons>,
}

impl State {
    pub fn new() -> State { State { items: list(), scroll: 0.0, glide: Default::default(), max_scroll: 0.0, confirm: None, hover: None, drop_hover: false, jobs: Vec::new(), icons: None } }
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// leave dropped files where they are (software.appimagesKeep)
pub fn keep_files() -> bool { settings()["software"]["appimagesKeep"].as_bool() == Some(true) }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = p.colors.clone();
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let container = c.m("surface_container", (5, 5, 5), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let (frame, on_primary) = (c.m("surface", (19, 19, 24), 1.0), c.m("on_primary", (0, 0, 0), 1.0));
    let mut hits = Vec::new();
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, frame, s, crate::draw::rim(c.hair, frame)); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 21.0 * s, s, accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 21.0 * s);
    // (the margin: 18, more as Roundness makes the window's corners cut in)
    let m = crate::draw::pad_in(22.0, wl, hl, 18.0);
    // the header
    Painter::pill(&mut pm, m * s, m * s, 44.0 * s, 44.0 * s, 22.0 * s, accent);
    glyph_f(p, &mut pm, "deployed_code", m + 22.0, m + 22.0, 24.0, on_primary, s, true);
    p.text_k(&mut pm, "AppImages", (m + 56.0) * s, (m + 12.0) * s, 20.0 * s, text, 5);
    let home = std::env::var("HOME").unwrap_or_default();
    let fol = folder().replacen(&home, "~", 1);
    // (shortened to fit before the close button: it ran off the window's edge)
    let said = p.fit(&crate::i18n::trf("Drop one here and it's ready to go: in {}, in the launcher and the dock, with its own icon", &[&fol]), 11.5 * s, 0, (wl - 2.0 * m - 56.0 - 40.0) * s);
    p.text_k(&mut pm, &said, (m + 56.0) * s, (m + 33.0) * s, 11.5 * s, sub, 0);
    glyph_f(p, &mut pm, "close", wl - m - 16.0, m + 16.0, 22.0, if st.hover == Some(Hit::Close) { text } else { sub }, s, false);
    hits.push((wl - m - 34.0, m - 2.0, 36.0, 36.0, Hit::Close));
    // the drop zone: a dashed outline, lit while something's dragged over it
    let (zx, zy, zw, zh) = (m, m + 44.0 + 14.0, wl - 2.0 * m, 170.0);
    let on = st.drop_hover;
    let zr = crate::draw::theme_corner(170.0, 14.0);
    crate::draw::capped(zr * s, || Painter::pill(&mut pm, zx * s, zy * s, zw * s, zh * s, zh / 2.0 * s, if on { alpha(accent, 0.14) } else { container }));
    {
        // (the outline: 2 px, dashes of 8 with gaps of 7 along a rounded rectangle; solid when lit)
        let r = if crate::draw::look().square { 0.0 } else { zr };
        let mut pb = tiny_skia::PathBuilder::new();
        if let Some(rr) = tiny_skia::Rect::from_xywh((zx + 1.0) * s, (zy + 1.0) * s, (zw - 2.0) * s, (zh - 2.0) * s) {
            let k = 0.5523;
            let (x0, y0, x1, y1, rr_) = (rr.left(), rr.top(), rr.right(), rr.bottom(), r * s);
            pb.move_to(x0 + rr_, y0);
            pb.line_to(x1 - rr_, y0); pb.cubic_to(x1 - rr_ + rr_ * k, y0, x1, y0 + rr_ - rr_ * k, x1, y0 + rr_);
            pb.line_to(x1, y1 - rr_); pb.cubic_to(x1, y1 - rr_ + rr_ * k, x1 - rr_ + rr_ * k, y1, x1 - rr_, y1);
            pb.line_to(x0 + rr_, y1); pb.cubic_to(x0 + rr_ - rr_ * k, y1, x0, y1 - rr_ + rr_ * k, x0, y1 - rr_);
            pb.line_to(x0, y0 + rr_); pb.cubic_to(x0, y0 + rr_ - rr_ * k, x0 + rr_ - rr_ * k, y0, x0 + rr_, y0);
            pb.close();
        }
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(if on { accent } else { alpha(text, 0.35) });
            paint.anti_alias = true;
            let stroke = tiny_skia::Stroke { width: 2.0 * s, dash: if on { None } else { tiny_skia::StrokeDash::new(vec![8.0 * s, 7.0 * s], 0.0) }, ..Default::default() };
            pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
        }
    }
    let cx = zx + zw / 2.0;
    glyph_f(p, &mut pm, if on { "download" } else { "upload_file" }, cx, zy + 50.0, if on { 52.0 } else { 46.0 }, if on { accent } else { sub }, s, on);
    let t1 = if on { "Let go to set it up" } else { "Drop AppImages here" };
    let tw = p.width_k(t1, 16.0 * s, 5) / s;
    p.text_k(&mut pm, t1, (cx - tw / 2.0) * s, (zy + 100.0) * s, 16.0 * s, text, 5);
    let t2 = "from your file manager, the browser's downloads, anywhere";
    let tw = p.width_k(t2, 11.5 * s, 0) / s;
    p.text_k(&mut pm, t2, (cx - tw / 2.0) * s, (zy + 124.0) * s, 11.5 * s, sub, 0);
    // leave dropped files where they are
    let ky = zy + zh + 12.0;
    let keep = keep_files();
    let (tx, ty) = (m, ky);
    Painter::pill(&mut pm, tx * s, ty * s, 52.0 * s, 32.0 * s, 16.0 * s, if keep { accent } else { highest });
    let d = if keep { 24.0 } else { 16.0 };
    Painter::pill(&mut pm, (tx + if keep { 52.0 - d - 4.0 } else { 8.0 }) * s, (ty + 16.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if keep { on_primary } else { sub });
    p.text_k(&mut pm, "Leave dropped files where they are (don't move them into the folder)", (tx + 64.0) * s, (ty + 16.0) * s, 11.5 * s, text, 0);
    hits.push((tx, ty, 52.0, 32.0, Hit::KeepFiles));
    // what's being set up
    let mut y = ky + 32.0 + 12.0;
    for (k, j) in st.jobs.iter().enumerate() {
        let col = match j.state { 2 => alpha(danger, 0.14), 1 => alpha(accent, 0.12), _ => high };
        Painter::pill(&mut pm, m * s, y * s, (wl - 2.0 * m) * s, 50.0 * s, 14.0 * s, col);
        let g = match j.state { 0 => "progress_activity", 1 => "check_circle", _ => "error" };
        glyph_f(p, &mut pm, g, m + 25.0, y + 25.0, 22.0, if j.state == 2 { danger } else { accent }, s, j.state != 0);
        let say = match j.state { 0 => format!("Setting up {}…", j.name), 1 => format!("{} is in your apps", j.name), _ => format!("{}: {}", j.name, j.error) };
        p.text_k(&mut pm, &crate::secure::cap(say, 80), (m + 48.0) * s, (y + 25.0) * s, 13.0 * s, text, 5);
        if j.state == 1 {
            let bw = 80.0;
            let bx = wl - m - 12.0 - bw;
            Painter::pill(&mut pm, bx * s, (y + 8.0) * s, bw * s, 34.0 * s, 10.0 * s, if st.hover == Some(Hit::OpenJob(k)) { highest } else { high });
            let lw = p.width_k("Open", 12.5 * s, 0) / s;
            p.text_k(&mut pm, "Open", (bx + (bw - lw) / 2.0) * s, (y + 25.0) * s, 12.5 * s, text, 0);
            hits.push((bx, y + 8.0, bw, 34.0, Hit::OpenJob(k)));
        }
        y += 56.0;
    }
    // every AppImage
    let head = y + 4.0;
    p.text_k(&mut pm, "Your AppImages", (m + 4.0) * s, (head + 17.0) * s, 11.5 * s, sub, 0);
    let fl = "Open folder";
    let fw = p.width_k(fl, 12.5 * s, 0) / s + 30.0 + 20.0;
    let fx = wl - m - fw;
    Painter::pill(&mut pm, fx * s, head * s, fw * s, 34.0 * s, 10.0 * s, if st.hover == Some(Hit::Folder) { highest } else { high });
    glyph_f(p, &mut pm, "folder_open", fx + 22.0, head + 17.0, 18.0, text, s, false);
    p.text_k(&mut pm, fl, (fx + 38.0) * s, (head + 17.0) * s, 12.5 * s, text, 0);
    hits.push((fx, head, fw, 34.0, Hit::Folder));
    let count = format!("{} {}", st.items.len(), if st.items.len() == 1 { "app" } else { "apps" });
    let cw = p.width_k(&count, 11.5 * s, 0) / s;
    p.text_k(&mut pm, &count, (fx - 12.0 - cw) * s, (head + 17.0) * s, 11.5 * s, sub, 0);
    let top = head + 34.0 + 8.0;
    let bottom = hl - m;
    // (the rows in a layer cut to the list, so one half scrolled away is cut cleanly)
    let Some(mut layer) = tiny_skia::Pixmap::new(w, h) else { return hits };
    if (st.glide.to - st.scroll).abs() > 0.01 { st.glide.go(st.scroll, false); }
    let scroll_now = st.glide.now();
    let mut ry = top - scroll_now;
    let items = st.items.clone();
    if st.icons.is_none() { st.icons = Some(crate::icons::Icons::new(&c.text_hex)); }
    {
        let mut lm = layer.as_mut();
        if items.is_empty() { p.text_k(&mut lm, "None yet. Drop one above.", (m + 4.0) * s, (top + 20.0) * s, 13.0 * s, sub, 0); }
        for (i, it) in items.iter().enumerate() {
            let rh = 62.0;
            if ry + rh > top && ry < bottom {
                let hov = st.hover.is_some_and(|hh| matches!(hh, Hit::Run(k) | Hit::Add(k) | Hit::Remove(k) | Hit::Delete(k) if k == i));
                crate::draw::capped(crate::draw::theme_corner(62.0, 10.0) * s, || Painter::pill(&mut lm, m * s, ry * s, (wl - 2.0 * m) * s, rh * s, rh / 2.0 * s, if hov { high } else { container }));
                // its icon (the app's own, from its entry), else a plain one
                let isz = (38.0 * s).round() as u32;
                let icons = st.icons.as_mut().expect("icons");
                let name = if !it.icon.is_empty() && icons.get(&it.icon, isz).is_some() { it.icon.as_str() } else { "application-x-executable" };
                let pic = icons.get(name, isz);
                if let Some(pic) = pic { crate::draw::blit_over(&mut lm, pic, ((m + 12.0) * s).round() as i32, ((ry + (rh - 38.0) / 2.0) * s).round() as i32, None); }
                else { glyph_f(p, &mut lm, "deployed_code", m + 31.0, ry + rh / 2.0, 26.0, sub, s, false); }
                // its buttons, from the right: Delete, Add to apps / Remove, Run
                let mut bx = wl - m - 10.0;
                let confirming = st.confirm.as_ref().is_some_and(|(k, t, f)| *k == i && *f == it.file && t.elapsed().as_secs() < 4);
                let mut btns: Vec<(String, &str, Hit, bool)> = Vec::new();
                btns.push((if confirming { "Delete the file?".into() } else { "Delete".into() }, "delete", Hit::Delete(i), false));
                if it.added { btns.push(("Remove".into(), "", Hit::Remove(i), false)); } else { btns.push(("Add to apps".into(), "", Hit::Add(i), true)); }
                btns.push(("Run".into(), "play_arrow", Hit::Run(i), false));
                for (label, ic, hit, primary) in btns {
                    let lw = p.width_k(&label, 12.5 * s, 0) / s;
                    let bw = lw + 32.0 + if ic.is_empty() { 0.0 } else { 24.0 };
                    bx -= bw;
                    let lit = st.hover == Some(hit);
                    let (bg, fg) = if primary { (if lit { alpha(accent, 0.85) } else { accent }, on_primary) } else if matches!(hit, Hit::Delete(_)) && confirming { (alpha(danger, if lit { 0.3 } else { 0.2 }), danger) } else { (if lit { highest } else { high }, text) };
                    Painter::pill(&mut lm, bx * s, (ry + 14.0) * s, bw * s, 34.0 * s, 10.0 * s, bg);
                    let mut lx = bx + 16.0;
                    if !ic.is_empty() { glyph_f(p, &mut lm, ic, lx + 9.0, ry + 31.0, 18.0, fg, s, false); lx += 24.0; }
                    p.text_k(&mut lm, &label, lx * s, (ry + 31.0) * s, 12.5 * s, fg, 0);
                    let (t0, b0) = ((ry + 14.0).max(top), (ry + 48.0).min(bottom));
                    if b0 > t0 { hits.push((bx, t0, bw, b0 - t0, hit)); }
                    bx -= 8.0;
                }
                // its name, and how big it is, whether it's in your apps, where it is
                let room = (bx - (m + 62.0) - 8.0) * s;
                let cut = |p: &mut Painter, t: &str, px: f32, k: u8| { let mut t = t.to_string(); while t.chars().count() > 2 && p.width_k(&t, px, k) > room { t.pop(); t.pop(); t.push('…'); } t };
                let name = cut(p, &it.name, 13.5 * s, 5);
                p.text_k(&mut lm, &name, (m + 62.0) * s, (ry + 22.0) * s, 13.5 * s, text, 5);
                let mut meta = format!("{:.0} MB", it.size as f64 / 1_048_576.0);
                if !it.added { meta.push_str("  ·  not in your apps yet"); }
                if !it.in_folder { meta.push_str(&format!("  ·  {}", it.file.replacen(&home, "~", 1))); }
                let meta = cut(p, &meta, 11.0 * s, 0);
                p.text_k(&mut lm, &meta, (m + 62.0) * s, (ry + 41.0) * s, 11.0 * s, sub, 0);
            }
            ry += rh + 6.0;
        }
    }
    crate::draw::blit_clip(&mut pm, &layer, 0.0, top * s, w as f32, (bottom - top).max(1.0) * s);
    st.max_scroll = (ry + scroll_now - bottom).max(0.0);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}
