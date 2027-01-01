//! Desktop mode's icons: what's in your Desktop folder, on the wallpaper as on Windows. Files,
//! folders and app shortcuts (.desktop files), with Home and the Trash first; each on a grid,
//! down the screen's left side first, where you drag it (kept in
//! ~/.local/state/monolith/desktop-icons.json). A click selects, a double click opens, a right
//! click has its menu (open, rename, copy, to the trash). The folder is watched: what lands in
//! it shows at once.
//!
//! This is the part that knows files and pictures; the surfaces, the pointer and the menus are
//! in main.rs (each icon is a small surface of its own under the windows: a screen-sized one
//! would cost 15 MB on a 1440p screen for a handful of pictures).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;
use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;

/// room left at the screen's edges, and between the icon and its cell's top
pub const EDGE: i32 = 10;
const TOP: f32 = 6.0;
const LABEL_PX: f32 = 11.5;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind { Home, Trash, Folder, File, App { exec: String, terminal: bool, dir: String }, Link(String) }

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// what it's known by: its file's name, ":home", ":trash"
    pub key: String,
    pub path: PathBuf,
    pub label: String,
    pub kind: Kind,
    /// an app's own icon (its desktop file's: a name of the theme's, or a path)
    pub icon: String,
    /// its column and row on the grid
    pub cell: (u32, u32),
}

/// Settings → Desktop mode → the icons' rows
#[derive(Clone, Debug, PartialEq)]
pub struct Opts { pub on: bool, pub size: u32, pub home: bool, pub trash: bool, pub screen: String }

pub fn opts(v: &Value) -> Opts {
    let i = &v["desktop"]["icons"];
    Opts {
        on: crate::prefs::desk_on(v) && i["enabled"].as_bool() != Some(false),
        size: match i["size"].as_str() { Some("small") => 36, Some("large") => 64, _ => 48 },
        home: i["home"].as_bool() != Some(false),
        trash: i["trash"].as_bool() != Some(false),
        screen: i["screen"].as_str().unwrap_or("").to_string(),
    }
}

/// a cell of the grid for icons `size` across: the icon, two lines of its name under it
pub fn cell(size: u32) -> (u32, u32) { (size + 44, size + 46) }

fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()) }

/// your Desktop folder: what ~/.config/user-dirs.dirs says, else ~/Desktop
pub fn folder() -> PathBuf {
    let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    std::fs::read_to_string(conf.join("user-dirs.dirs")).ok().and_then(|t| folder_from(&t, &home().to_string_lossy())).unwrap_or_else(|| home().join("Desktop"))
}
fn folder_from(dirs: &str, home: &str) -> Option<PathBuf> { dir_from(dirs, "DESKTOP", home) }
/// one of your own folders as this system names it ("Imágenes", "Vídeos"): `which` is PICTURES,
/// VIDEOS…, `english` its name where nothing says (monolith #123: screenshots made a "Pictures"
/// beside the Spanish "Imágenes")
pub fn user_dir(which: &str, english: &str) -> PathBuf {
    let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    std::fs::read_to_string(conf.join("user-dirs.dirs")).ok().and_then(|t| dir_from(&t, which, &home().to_string_lossy())).unwrap_or_else(|| home().join(english))
}
/// Monolith's own folder `sub` in one of those. What was kept under the English name before (Clips
/// with its favourites, Wallpapers) stays where it is while there's none under this system's own
pub fn own_dir(which: &str, english: &str, sub: &str) -> PathBuf { own_of(user_dir(which, english).join(sub), home().join(english).join(sub)) }
fn own_of(now: PathBuf, before: PathBuf) -> PathBuf { if now != before && !now.exists() && before.is_dir() { before } else { now } }
/// "~/Pictures/Screenshots" as it is here: "~/Imágenes/Screenshots" (what a setting's empty field shows)
pub fn tilde_here(text: &str) -> String {
    let h = home();
    for (which, english, sub) in [("PICTURES", "Pictures", "Wallpapers"), ("VIDEOS", "Videos", "Clips")] {
        if text != format!("~/{english}/{sub}") { continue; }
        let d = own_dir(which, english, sub);
        return match d.strip_prefix(&h) { Ok(r) => format!("~/{}", r.to_string_lossy()), Err(_) => d.to_string_lossy().to_string() };
    }
    for (which, english) in [("PICTURES", "Pictures"), ("VIDEOS", "Videos")] {
        let Some(rest) = text.strip_prefix("~/").and_then(|r| r.strip_prefix(english)).filter(|r| r.is_empty() || r.starts_with('/')) else { continue };
        let d = user_dir(which, english);
        return match d.strip_prefix(&h) { Ok(r) => format!("~/{}{rest}", r.to_string_lossy()), Err(_) => format!("{}{rest}", d.to_string_lossy()) };
    }
    text.to_string()
}
fn dir_from(dirs: &str, which: &str, home: &str) -> Option<PathBuf> {
    let key = format!("XDG_{which}_DIR=");
    let l = dirs.lines().map(str::trim).find(|l| l.starts_with(&key))?;
    let v = l[key.len()..].trim().trim_matches('"');
    let p = if let Some(rest) = v.strip_prefix("$HOME") { format!("{home}{rest}") } else { v.to_string() };
    // (set to the home folder itself: "no Desktop folder", as xdg-user-dirs writes it)
    (p.starts_with('/') && p.trim_end_matches('/') != home.trim_end_matches('/')).then(|| PathBuf::from(p))
}

pub fn trash_dir() -> PathBuf {
    std::env::var("XDG_DATA_HOME").ok().filter(|x| !x.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("Trash/files")
}
/// what's in the Trash: the home one's and each drive's own (.Trash-<uid>, .Trash/<uid>), as
/// "Empty the Trash" (gio) empties them all. Only the home one was counted: a drive's trashed files
/// left the Trash looking empty, with no Empty in its menu (#284)
/// (counted on a thread, the last answer given meanwhile: a drive of another computer that stopped answering
/// held the whole shell)
pub fn trash_count() -> usize {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static LAST: AtomicUsize = AtomicUsize::new(0);
    static BUSY: AtomicBool = AtomicBool::new(false);
    if !BUSY.swap(true, Ordering::Relaxed) {
        std::thread::spawn(|| {
            let n = trash_now();
            let was = LAST.swap(n, Ordering::Relaxed);
            BUSY.store(false, Ordering::Relaxed);
            if was != n { tell(Msg::Changed); }
        });
    }
    LAST.load(Ordering::Relaxed)
}
fn trash_now() -> usize {
    let uid = unsafe { libc::getuid() };
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let drives = mounts.lines().filter_map(|l| l.split_whitespace().nth(1)).map(|m| m.replace("\\040", " ")).filter(|m| m != "/" && !m.starts_with("/proc") && !m.starts_with("/sys") && !m.starts_with("/dev") && !m.starts_with("/run/user"))
        .flat_map(|m| [PathBuf::from(&m).join(format!(".Trash-{uid}/files")), PathBuf::from(&m).join(format!(".Trash/{uid}/files"))]);
    let mut seen = HashSet::new();
    std::iter::once(trash_dir()).chain(drives).filter(|d| seen.insert(d.clone())).map(|d| std::fs::read_dir(d).map(|d| d.count()).unwrap_or(0)).sum()
}

/// A shortcut is run only when it's yours to run: marked executable (as KDE and GNOME ask), or
/// one of the system's own app files (a link to it, or the file itself). A .desktop file that
/// only arrived (a download, an archive) is a plain file: a double click doesn't run what it says
fn trusted(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o100 != 0) { return true; }
    let Ok(real) = std::fs::canonicalize(path) else { return false };
    if !path.is_symlink() { return false; }
    let data = std::env::var("XDG_DATA_DIRS").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    data.split(':').map(PathBuf::from).chain([home().join(".local/share"), PathBuf::from("/var/lib/flatpak/exports/share"), home().join(".local/share/flatpak/exports/share")])
        .any(|d| real.starts_with(d.join("applications")))
}

/// a desktop file's link (Type=Link): where it goes
fn link_of(text: &str) -> Option<(String, String, String)> {
    let mut in_entry = false;
    let (mut name, mut url, mut icon, mut is_link) = (None, None, String::new(), false);
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') { in_entry = l == "[Desktop Entry]"; continue; }
        if !in_entry { continue; }
        let Some((k, v)) = l.split_once('=') else { continue };
        match k.trim() { "Type" => is_link = v.trim() == "Link", "Name" => name = Some(v.trim().to_string()), "URL" => url = Some(v.trim().to_string()), "Icon" => icon = v.trim().to_string(), _ => {} }
    }
    let url = url.filter(|u| is_link && (u.starts_with("https://") || u.starts_with("http://") || u.starts_with("file:///")))?;
    Some((name?, url, icon))
}

/// what's on the desktop: Home and the Trash (when wanted), then the folder's own, folders
/// first, each kind by name. Hidden files are left out. No cells yet (`place`). And whether the
/// folder was read: one that couldn't be (for a moment) isn't an empty desktop to keep (#293)
pub fn scan(dir: &Path, o: &Opts) -> (Vec<Item>, bool) {
    let read = std::fs::read_dir(dir);
    let whole = match &read { Ok(_) => true, Err(e) => e.kind() == std::io::ErrorKind::NotFound };
    let mut out = Vec::new();
    if o.home { out.push(Item { key: ":home".into(), path: home(), label: "Home".into(), kind: Kind::Home, icon: String::new(), cell: (0, 0) }); }
    if o.trash { out.push(Item { key: ":trash".into(), path: trash_dir(), label: "Trash".into(), kind: Kind::Trash, icon: String::new(), cell: (0, 0) }); }
    let mut own = Vec::new();
    for f in read.into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.ends_with('~') || name.ends_with(".part") { continue; }
        let path = f.path();
        let is_dir = path.is_dir();
        let mut it = Item { key: name.clone(), path: path.clone(), label: name.clone(), kind: if is_dir { Kind::Folder } else { Kind::File }, icon: String::new(), cell: (0, 0) };
        if !is_dir && name.ends_with(".desktop") && trusted(&path) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if let Some(e) = crate::launcher::parse_entry(&text) {
                if let crate::launcher::Do::Run { exec, terminal, dir } = e.act { it.kind = Kind::App { exec, terminal, dir }; it.label = e.name; it.icon = e.icon; }
            } else if let Some((n, url, icon)) = link_of(&text) { it.kind = Kind::Link(url); it.label = n; it.icon = icon; }
        }
        own.push(it);
    }
    own.sort_by_key(|i| (i.kind != Kind::Folder, i.label.to_lowercase(), i.key.clone()));
    out.extend(own);
    (out, whole)
}

/// Each item its cell: the one kept for it when that's on the grid and free, else the first
/// free one, down each column from the left (Windows' order). More items than cells: the ones
/// with no cell are given back (shown as one "N more" icon: they were stacked in the last cell,
/// one hiding the next (#294)). `blocked`: cells a widget or the carpet covers, where a new icon
/// goes only when there's no room left anywhere else. `shut`: the widgets' cells alone: an icon
/// kept there moves to the nearest free cell beside it (under a widget it took no clicks, so it
/// could never be moved out again)
pub fn place(items: &mut [Item], saved: &HashMap<String, (u32, u32)>, cols: u32, rows: u32, blocked: &HashSet<(u32, u32)>, shut: &HashSet<(u32, u32)>) -> Vec<usize> {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let mut taken: HashSet<(u32, u32)> = HashSet::new();
    let (mut loose, mut moved) = (Vec::new(), Vec::new());
    for (i, it) in items.iter_mut().enumerate() {
        match saved.get(&it.key) {
            // (its place is under a widget now: it can't be clicked there. It moves beside it)
            Some(&c) if c.0 < cols && c.1 < rows && shut.contains(&c) => moved.push((i, c)),
            Some(&c) if c.0 < cols && c.1 < rows && taken.insert(c) => it.cell = c,
            _ => loose.push(i),
        }
    }
    for (i, was) in moved {
        let both: HashSet<(u32, u32)> = taken.union(blocked).copied().collect();
        match free_near(&both, was, cols, rows) { Some(c) => { taken.insert(c); items[i].cell = c; } None => loose.push(i) }
    }
    let mut over = Vec::new();
    for i in loose {
        let both: HashSet<(u32, u32)> = taken.union(blocked).copied().collect();
        let Some(c) = first_free(&both, cols, rows).or_else(|| first_free(&taken, cols, rows)) else { items[i].cell = (cols - 1, rows - 1); over.push(i); continue };
        taken.insert(c);
        items[i].cell = c;
    }
    over
}
fn first_free(taken: &HashSet<(u32, u32)>, cols: u32, rows: u32) -> Option<(u32, u32)> {
    (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))).find(|c| !taken.contains(c))
}
/// the free cell nearest `want` (an icon let go over a taken one lands beside it)
pub fn free_near(taken: &HashSet<(u32, u32)>, want: (u32, u32), cols: u32, rows: u32) -> Option<(u32, u32)> {
    let want = (want.0.min(cols.saturating_sub(1)), want.1.min(rows.saturating_sub(1)));
    (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))).filter(|c| !taken.contains(c))
        .min_by_key(|c| { let (dx, dy) = (c.0 as i64 - want.0 as i64, c.1 as i64 - want.1 as i64); (dx * dx + dy * dy, c.0, c.1) })
}

fn cells_file() -> PathBuf {
    std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".local/state")).join("monolith/desktop-icons.json")
}
/// where each icon was last put
pub fn load_cells() -> HashMap<String, (u32, u32)> {
    let v: Value = std::fs::read_to_string(cells_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    v["cells"].as_object().map(|m| m.iter().filter_map(|(k, c)| Some((k.clone(), (c[0].as_u64()? as u32, c[1].as_u64()? as u32)))).collect()).unwrap_or_default()
}
pub fn save_cells(items: &[Item]) { write_cells(items.iter().map(|i| (i.key.clone(), i.cell)).collect()); }
/// only these moved (`was`: the name one had before): the others keep the places they were given,
/// on a larger screen too, or folded away in "N more"
pub fn save_moved(items: &[Item], moved: &[(String, (u32, u32))], was: Option<&str>) {
    let kept = load_cells();
    write_cells(with_moved(if kept.is_empty() { items.iter().map(|i| (i.key.clone(), i.cell)).collect() } else { kept }, moved, was));
}
fn with_moved(mut all: HashMap<String, (u32, u32)>, moved: &[(String, (u32, u32))], was: Option<&str>) -> HashMap<String, (u32, u32)> {
    let had = was.and_then(|w| all.remove(w));
    for (k, c) in moved { all.insert(k.clone(), had.unwrap_or(*c)); }
    all.remove(":more");
    all
}
fn write_cells(cells: HashMap<String, (u32, u32)>) {
    let cells: serde_json::Map<String, Value> = cells.into_iter().map(|(k, c)| (k, serde_json::json!([c.0, c.1]))).collect();
    let f = cells_file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = f.with_extension("json.new");
    if std::fs::write(&tmp, serde_json::json!({ "cells": cells }).to_string()).is_ok() { let _ = std::fs::rename(&tmp, &f); }
}

// ── a file's icon: its type's, as the system's own type list has it ──

struct Mime { by_ext: HashMap<String, String>, generic: HashMap<String, String> }
fn mime() -> &'static Mime {
    static M: OnceLock<Mime> = OnceLock::new();
    M.get_or_init(|| {
        let (mut by_ext, mut generic) = (HashMap::new(), HashMap::new());
        // (weight:type:pattern, the heaviest first; only plain "*.ext" patterns)
        for l in std::fs::read_to_string(crate::helper::data_file("mime/globs2")).unwrap_or_default().lines() {
            let mut p = l.splitn(3, ':');
            let (Some(_), Some(ty), Some(glob)) = (p.next(), p.next(), p.next()) else { continue };
            let Some(ext) = glob.strip_prefix("*.") else { continue };
            if ext.contains(['*', '?', '[']) { continue; }
            by_ext.entry(ext.to_lowercase()).or_insert_with(|| ty.to_string());
        }
        for l in std::fs::read_to_string(crate::helper::data_file("mime/generic-icons")).unwrap_or_default().lines() {
            if let Some((ty, icon)) = l.split_once(':') { generic.insert(ty.to_string(), icon.to_string()); }
        }
        Mime { by_ext, generic }
    })
}
/// a file's type by its name's ending (the longest one known: "tar.gz" before "gz")
fn type_of<'a>(by_ext: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    let low = name.to_lowercase();
    let mut rest = low.as_str();
    while let Some((_, after)) = rest.split_once('.') {
        if let Some(t) = by_ext.get(after) { return Some(t.as_str()); }
        rest = after;
    }
    None
}
/// a few every system has, for one without the type list
fn plain_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" => "image/x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video/x-generic",
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" => "audio/x-generic",
        "zip" | "gz" | "xz" | "zst" | "7z" | "rar" | "tar" => "package/x-generic",
        _ => "text/x-generic",
    }
}
/// a picture this shell can show small in place of its type's icon
pub fn is_picture(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref(), Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"))
}

/// the theme's names to try for an item's icon, the likeliest first; and the shell's own sign
/// for it when the theme has none of them
pub fn icon_names(it: &Item, trash_full: bool) -> (Vec<String>, &'static str) {
    let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match &it.kind {
        Kind::Home => (v(&["user-home", "folder-home", "folder"]), "folder"),
        Kind::Trash => (if trash_full { v(&["user-trash-full", "user-trash"]) } else { v(&["user-trash"]) }, "delete"),
        Kind::Folder => (v(&["folder", "inode-directory"]), "folder"),
        Kind::App { .. } => (vec![crate::appicons::of(&it.key).unwrap_or_default(), it.icon.clone(), "application-x-executable".into()].into_iter().filter(|x| !x.is_empty()).collect(), "apps"),
        Kind::Link(_) => (vec![it.icon.clone(), "text-html".into(), "applications-internet".into()].into_iter().filter(|x| !x.is_empty()).collect(), "open_in_new"),
        Kind::File => {
            let m = mime();
            let ty = type_of(&m.by_ext, &it.key).unwrap_or_else(|| plain_type(&it.key)).to_string();
            let mut names = vec![ty.replace('/', "-")];
            if let Some(g) = m.generic.get(&ty) { names.push(g.clone()); }
            let media = ty.split('/').next().unwrap_or("text");
            names.push(format!("{media}-x-generic"));
            names.push("text-x-generic".into());
            names.push("unknown".into());
            (names, match media { "image" => "image", "video" => "movie", "audio" => "music_note", _ => "draft" })
        }
    }
}

thread_local! { static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) }; }
/// the theme read again at the next icon drawn (it or the colours changed)
pub fn forget_theme() { ICONS.with(|i| i.borrow_mut().take()); }

/// a name on at most two lines of `max` px, the second cut with … where it's longer
pub fn wrap(mut width: impl FnMut(&str) -> f32, text: &str, max: f32) -> Vec<String> {
    if width(text) <= max { return vec![text.to_string()]; }
    let chars: Vec<char> = text.chars().collect();
    // (the first line: broken at a space or a sign when one is in reach, else where it's full)
    let mut fit = 0;
    for n in 1..=chars.len() { if width(&chars[..n].iter().collect::<String>()) <= max { fit = n; } else { break; } }
    let fit = fit.max(1);
    // (at a space wherever there's one; else at a dash or a dot in its second half, but not at
    // the dot before a short ending, which left "txt" on a line of its own)
    let cut = (1..fit).rev().find(|i| chars[*i] == ' ')
        .or_else(|| (fit / 2..fit).rev().find(|i| matches!(chars[*i], '-' | '_') || (chars[*i] == '.' && chars.len() - i - 1 > 4))).map_or(fit, |i| i + 1);
    let first: String = chars[..cut].iter().collect();
    let mut second: String = chars[cut..].iter().collect::<String>().trim_start().to_string();
    if width(&second) > max {
        let mut c: Vec<char> = second.chars().collect();
        while c.len() > 1 && width(&format!("{}…", c.iter().collect::<String>())) > max { c.pop(); }
        second = format!("{}…", c.iter().collect::<String>().trim_end());
    }
    vec![first.trim_end().to_string(), second]
}

/// how an icon stands now
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look { pub hover: bool, pub selected: bool, pub faint: bool }

/// One icon in its cell (`canvas`: w × h, the cell at scale `s`): its picture (`thumb`: a
/// picture file's own, small), its name under it in white with a shade so it reads on any
/// wallpaper; lit when the pointer is on it, tinted in the accent when selected
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, it: &Item, size: u32, look: Look, trash_full: bool, thumb: Option<&Pixmap>) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let accent = p.colors.accent;
    let tint = |c: Color, a: f32| { let mut x = c; x.set_alpha(a); x };
    if look.selected {
        Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 10.0 * s, tint(accent, 0.55));
        Painter::pill(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 9.0 * s, tint(accent, if look.hover { 0.36 } else { 0.28 }));
    } else if look.hover {
        Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 10.0 * s, Color::from_rgba(1.0, 1.0, 1.0, 0.13).unwrap_or(accent));
    }
    let px = (size as f32 * s).round() as u32;
    let (ix, iy) = (((wf * s - px as f32) / 2.0).round() as i32, (TOP * s).round() as i32);
    let mut drawn = false;
    if let Some(t) = thumb.filter(|t| t.width() == px) {
        // (a picture's own, its corners rounded)
        crate::pages::blit_round(&mut pm, t, ix as f32, iy as f32, 6.0 * s);
        drawn = true;
    }
    if !drawn {
        let (names, sign) = icon_names(it, trash_full);
        let hex = p.colors.text_hex.clone();
        ICONS.with(|ic| {
            let mut ic = ic.borrow_mut();
            let icons = ic.get_or_insert_with(|| crate::icons::Icons::new(&hex));
            for n in &names {
                if let Some(pic) = icons.get(n, px) { crate::draw::blit_over(&mut pm, pic, ix, iy, None); drawn = true; break; }
            }
        });
        if !drawn {
            // (the theme has none for it: the shell's own sign on a tile)
            Painter::pill(&mut pm, ix as f32, iy as f32, px as f32, px as f32, size as f32 * 0.24 * s, p.colors.m("surface_container_high", (38, 38, 38), 0.92));
            crate::cc::glyph_f(p, &mut pm, sign, wf / 2.0, TOP + size as f32 / 2.0, size as f32 * 0.56, accent, s, true);
        }
    }
    let shade = Color::from_rgba8(0, 0, 0, 190);
    let mut name = |p: &mut Painter| for (k, l) in wrap(|t| p.width_k(t, LABEL_PX * s, 5), &it.label, (wf - 8.0) * s).iter().enumerate() {
        let tw = p.width_k(l, LABEL_PX * s, 5);
        let (x, y) = (((wf * s - tw) / 2.0).round(), ((TOP + size as f32 + 13.0 + k as f32 * 15.0) * s).round());
        if !look.selected {
            p.text_k(&mut pm, l, x + s, y + s, LABEL_PX * s, shade, 5);
            p.text_k(&mut pm, l, x, y + s, LABEL_PX * s, shade, 5);
        }
        p.text_k(&mut pm, l, x, y, LABEL_PX * s, Color::WHITE, 5);
    };
    // (Home and the Trash are Monolith's words; a folder of yours called "Music" keeps its name)
    if matches!(it.kind, Kind::Home | Kind::Trash) { name(p) } else { crate::i18n::as_it_is(|| name(p)) }
    if look.faint { for b in pm.data_mut().iter_mut() { *b = (*b as u32 * 110 / 255) as u8; } }
}

// ── what's done with them ──

fn quiet(c: &mut std::process::Command) {
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Ok(mut ch) = c.spawn() { std::thread::spawn(move || { let _ = ch.wait(); }); }
}
fn xdg_open(what: &std::ffi::OsStr) { let mut c = std::process::Command::new("xdg-open"); c.arg(what); quiet(&mut c); }

/// an item opened: an app run, anything else handed to whatever opens its kind
pub fn open(it: &Item) {
    match &it.kind {
        Kind::App { exec, terminal, dir } => crate::launcher::run_entry(exec, *terminal, dir),
        Kind::Link(url) => xdg_open(url.as_ref()),
        Kind::Trash => {
            let mut c = std::process::Command::new("gio");
            c.args(["open", "trash:///"]);
            quiet(&mut c);
        }
        _ => xdg_open(it.path.as_os_str()),
    }
}
pub fn open_folder(dir: &Path) { let _ = std::fs::create_dir_all(dir); xdg_open(dir.as_os_str()); }

/// files to the trash (never deleted outright: with nothing here that can trash them, they stay)
pub fn to_trash(paths: &[PathBuf]) -> bool {
    if paths.is_empty() { return true; }
    let mut c = std::process::Command::new("gio");
    c.arg("trash").arg("--").args(paths);
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    c.status().is_ok_and(|s| s.success())
}
/// files to the Trash off the shell's thread; what couldn't go is said, and given back to be
/// selected again. It was all let go of unsaid (#285)
pub fn trash_files(paths: Vec<PathBuf>) {
    std::thread::spawn(move || {
        if to_trash(&paths) { return; }
        let left: Vec<PathBuf> = paths.into_iter().filter(|p| p.exists() || p.is_symlink()).collect();
        if left.is_empty() { return; }
        let names: Vec<String> = left.iter().take(3).map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
        let more = if left.len() > 3 { format!(" (+{})", left.len() - 3) } else { String::new() };
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("Couldn't move to the Trash"), &format!("{}{more}", names.join(", "))]).spawn());
        tell(Msg::Left(left));
    });
}
pub fn empty_trash() {
    let mut c = std::process::Command::new("gio");
    c.args(["trash", "--empty"]);
    quiet(&mut c);
}

/// files put on the clipboard as files: pasted in a file manager they're copied there
pub fn copy(paths: &[PathBuf]) {
    use std::io::Write;
    let list: String = paths.iter().map(|p| format!("file://{}\r\n", uri_path(&p.to_string_lossy()))).collect();
    let mut c = std::process::Command::new("wl-copy");
    c.args(["--type", "text/uri-list"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Ok(mut ch) = c.spawn() {
        if let Some(mut i) = ch.stdin.take() { let _ = i.write_all(list.as_bytes()); }
        std::thread::spawn(move || { let _ = ch.wait(); });
    }
}
/// a path as a file:// address writes it
fn uri_path(p: &str) -> String {
    p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// a name not yet in the folder: "New folder", "New folder 2"…
pub fn free_name(dir: &Path, base: &str) -> String {
    // (a link to nothing has the name too: exists() said it was free, and New folder failed on it
    // each time (#288))
    (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| !dir.join(n).exists() && !dir.join(n).is_symlink()).unwrap_or_else(|| base.to_string())
}
pub fn new_folder(dir: &Path) -> Option<String> {
    let _ = std::fs::create_dir_all(dir);
    // (taken meanwhile: the next free name tried)
    for _ in 0..8 {
        let name = free_name(dir, "New folder");
        match std::fs::create_dir(dir.join(&name)) {
            Ok(()) => return Some(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// A new name for a file, when it's one a file can have here: not empty, no / in it, not . or
/// .., nothing already called that. What the file is called after
pub fn rename(path: &Path, to: &str) -> Option<String> {
    let to = to.trim();
    if to.is_empty() || to.contains('/') || to.contains('\0') || to == "." || to == ".." || to.len() > 255 { return None; }
    let new = path.parent()?.join(to);
    if new == path { return Some(to.to_string()); }
    if new.exists() || new.is_symlink() { return None; }
    std::fs::rename(path, &new).ok().map(|_| to.to_string())
}

/// what the watcher and the picture reader tell the shell
pub enum Msg { Changed, Thumb(String, String, u32, Vec<u8>), Left(Vec<PathBuf>) }
pub static FEED: OnceLock<Mutex<calloop::channel::Sender<Msg>>> = OnceLock::new();
fn tell(m: Msg) -> bool { FEED.get().and_then(|f| f.lock().ok().map(|f| f.send(m).is_ok())).unwrap_or(false) }

/// a picture file read small, off the shell's own thread (a photo takes a moment)
/// (`stamp`: the file's change time it was asked for, said back: an older reading that comes in
/// late isn't put over a newer one (#290))
pub fn thumb(key: String, stamp: String, path: PathBuf, px: u32) {
    std::thread::spawn(move || {
        // (nothing huge: a picture of the sky from a telescope isn't read for an icon)
        // (none made (too big, unreadable): said, so the old file's picture isn't left on it (#291))
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX) > 64 * 1024 * 1024 { tell(Msg::Thumb(key, stamp, 0, Vec::new())); return; }
        match crate::wall::render(&path, px, px) { Some(v) => { tell(Msg::Thumb(key, stamp, px, v)); } None => { tell(Msg::Thumb(key, stamp, 0, Vec::new())); } }
    });
}

/// The Desktop folder and the Trash watched (inotify), once: a word to the shell a moment after
/// something changes in either (a file copied in changes many times: one word for the lot)
#[cfg(target_os = "linux")]
pub fn watch() {
    static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ON.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 { return; }
        let mask = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB;
        let mut buf = [0u8; 4096];
        let mut had = [-2i32; 2];
        loop {
            // (added again each round: a folder made after the shell started is caught, one
            // taken away and made anew too. Adding one already watched changes nothing)
            let mut any = false;
            let mut fresh = false;
            for (k, d) in [folder(), trash_dir()].into_iter().enumerate() {
                use std::os::unix::ffi::OsStrExt;
                let Ok(c) = std::ffi::CString::new(d.as_os_str().as_bytes()) else { continue };
                let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) };
                if wd >= 0 { any = true; }
                // (a folder watched now that wasn't (made since, or made anew): looked at at once,
                // what was put in it before the watch is shown (#295))
                if wd >= 0 && wd != had[k] && had[k] != -2 { fresh = true; }
                had[k] = if wd >= 0 { wd } else { -1 };
            }
            if fresh && !tell(Msg::Changed) { break; }
            if !any { std::thread::sleep(std::time::Duration::from_secs(5)); if !tell(Msg::Changed) { break; } continue; }
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // (woken all the same for a folder that isn't there yet: every 5 s then, else 30)
            let n = unsafe { libc::poll(&mut p, 1, if had.contains(&-1) { 5_000 } else { 30_000 }) };
            if n <= 0 { continue; }
            std::thread::sleep(std::time::Duration::from_millis(150));
            while unsafe { libc::poll(&mut p, 1, 0) } > 0 { if unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } <= 0 { break; } }
            if !tell(Msg::Changed) { break; }
        }
        unsafe { libc::close(fd); }
    });
}

/// (no inotify: the BSDs. The two folders' listings looked at every 2 s, a word when either changed)
#[cfg(not(target_os = "linux"))]
pub fn watch() {
    static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ON.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let look = || -> Vec<(std::ffi::OsString, Option<std::time::SystemTime>, u64)> {
            let mut v: Vec<_> = [folder(), trash_dir()].iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
                .map(|e| { let m = e.metadata().ok(); (e.file_name(), m.as_ref().and_then(|m| m.modified().ok()), m.map_or(0, |m| m.len())) }).collect();
            v.sort();
            v
        };
        let mut seen = look();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let now = look();
            if now != seen { seen = now; if !tell(Msg::Changed) { break; } }
        }
    });
}

#[cfg(test)]
mod tests {
    /// one moved, renamed or made on a small screen: the others keep their places on the large one
    #[test]
    fn one_moved_leaves_the_others_where_they_were() {
        let all: std::collections::HashMap<String, (u32, u32)> = [("a", (20, 3)), ("b", (21, 9)), ("c", (1, 1))].map(|(k, c)| (k.to_string(), c)).into();
        let m = super::with_moved(all.clone(), &[("c".into(), (2, 2))], None);
        assert_eq!((m["a"], m["b"], m["c"], m.len()), ((20, 3), (21, 9), (2, 2), 3));
        // (a new name: the place stays the one it was given, not the one it's squeezed into now)
        let m = super::with_moved(all, &[("z".into(), (5, 5))], Some("b"));
        assert_eq!((m["z"], m.contains_key("b"), m.len()), ((21, 9), false, 3));
    }
    /// Clips and Wallpapers kept under the English name stay in use till there are some under this system's
    #[test]
    fn folders_from_before_are_found() {
        let d = std::env::temp_dir().join(format!("monolith-owndir-{}", std::process::id()));
        let (now, before) = (d.join("Vídeos/Clips"), d.join("Videos/Clips"));
        assert_eq!(super::own_of(now.clone(), before.clone()), now);
        std::fs::create_dir_all(&before).unwrap();
        assert_eq!(super::own_of(now.clone(), before.clone()), before);
        std::fs::create_dir_all(&now).unwrap();
        assert_eq!(super::own_of(now.clone(), before), now);
        std::fs::remove_dir_all(&d).unwrap();
    }
    use super::*;

    fn item(key: &str, kind: Kind) -> Item { Item { key: key.into(), path: PathBuf::from(key), label: key.into(), kind, icon: String::new(), cell: (0, 0) } }

    /// icons fill the grid down each column from the left; one that was put somewhere stays
    /// there; one whose place is off the grid now (a smaller screen) or taken gets a free cell
    #[test]
    fn icons_go_down_the_left_and_stay_where_put() {
        let mut items: Vec<Item> = ["a", "b", "c", "d", "e"].iter().map(|k| item(k, Kind::File)).collect();
        place(&mut items, &HashMap::new(), 3, 2, &HashSet::new(), &HashSet::new());
        assert_eq!(items.iter().map(|i| i.cell).collect::<Vec<_>>(), vec![(0, 0), (0, 1), (1, 0), (1, 1), (2, 0)]);
        let saved: HashMap<String, (u32, u32)> = [("c".to_string(), (0, 0)), ("d".to_string(), (9, 9)), ("e".to_string(), (0, 0))].into();
        place(&mut items, &saved, 3, 2, &HashSet::new(), &HashSet::new());
        let at = |k: &str| items.iter().find(|i| i.key == k).unwrap().cell;
        assert_eq!(at("c"), (0, 0));
        assert_eq!((at("a"), at("b"), at("d"), at("e")), ((0, 1), (1, 0), (1, 1), (2, 0)));
        // (no two in one cell while there's room)
        let cells: HashSet<(u32, u32)> = items.iter().map(|i| i.cell).collect();
        assert_eq!(cells.len(), 5);
        // (more icons than cells: none off the grid)
        let over = place(&mut items, &HashMap::new(), 2, 2, &HashSet::new(), &HashSet::new());
        assert!(items.iter().all(|i| i.cell.0 < 2 && i.cell.1 < 2));
        // (the one with no cell is given back, for the "N more" icon (#294))
        assert_eq!(over.len(), 1);
    }

    /// let go over a taken cell, an icon lands in the nearest free one
    #[test]
    fn icons_go_round_a_widget() {
        let mut items = vec![item("a", Kind::File), item("b", Kind::File), item("c", Kind::File)];
        let blocked: HashSet<(u32, u32)> = [(0, 0), (0, 1)].into_iter().collect();
        place(&mut items, &HashMap::new(), 2, 3, &blocked, &HashSet::new());
        assert_eq!(items.iter().map(|i| i.cell).collect::<Vec<_>>(), vec![(0, 2), (1, 0), (1, 1)]);
        // (kept under the carpet: it stays)
        let saved: HashMap<String, (u32, u32)> = [("a".to_string(), (0, 0))].into_iter().collect();
        place(&mut items, &saved, 2, 3, &blocked, &HashSet::new());
        assert_eq!(items[0].cell, (0, 0));
    }

    /// an icon whose place a widget covers now moves to the free cell nearest it, and the others stay
    #[test]
    fn an_icon_under_a_widget_moves_out() {
        let mut items = vec![item("a", Kind::File), item("b", Kind::File), item("c", Kind::File)];
        let saved: HashMap<String, (u32, u32)> = [("a".to_string(), (1, 1)), ("b".to_string(), (1, 2)), ("c".to_string(), (0, 0))].into_iter().collect();
        let shut: HashSet<(u32, u32)> = [(1, 0), (1, 1)].into_iter().collect();
        place(&mut items, &saved, 3, 3, &shut, &shut);
        assert_eq!(items[1].cell, (1, 2));
        assert_eq!(items[2].cell, (0, 0));
        assert_eq!(items[0].cell, (0, 1));
        // (no room beside it at all: it stays on the desktop all the same)
        let all: HashSet<(u32, u32)> = (0..3).flat_map(|c| (0..3).map(move |r| (c, r))).collect();
        place(&mut items, &saved, 3, 3, &all, &all);
        let cells: HashSet<(u32, u32)> = items.iter().map(|i| i.cell).collect();
        assert_eq!(cells.len(), 3);
    }

    #[test]
    fn an_icon_lands_beside_a_taken_cell() {
        let taken: HashSet<(u32, u32)> = [(1, 1), (1, 2)].into();
        assert_eq!(free_near(&taken, (1, 1), 4, 4), Some((0, 1)));
        assert_eq!(free_near(&taken, (3, 3), 4, 4), Some((3, 3)));
        assert_eq!(free_near(&taken, (9, 9), 4, 4), Some((3, 3)));
        let full: HashSet<(u32, u32)> = [(0, 0)].into();
        assert_eq!(free_near(&full, (0, 0), 1, 1), None);
    }

    /// a long name is two lines, broken at a space, the second cut with …
    #[test]
    fn a_long_name_is_two_lines() {
        let w = |t: &str| t.chars().count() as f32 * 10.0;
        assert_eq!(wrap(w, "notes.txt", 100.0), vec!["notes.txt"]);
        assert_eq!(wrap(w, "holiday pictures", 100.0), vec!["holiday", "pictures"]);
        let l = wrap(w, "a very long name of a file that never ends.pdf", 100.0);
        assert_eq!(l.len(), 2);
        assert!(l[1].ends_with('…') && w(&l[1]) <= 100.0 && w(&l[0]) <= 100.0, "{l:?}");
        // (no space to break at: where the line is full)
        assert_eq!(wrap(w, "abcdefghijklmno", 100.0), vec!["abcdefghij", "klmno"]);
        assert_eq!(wrap(w, "todo list.txt", 100.0), vec!["todo", "list.txt"]);
        assert_eq!(wrap(w, "my-report_2.txt", 100.0), vec!["my-report_", "2.txt"]);
        assert_eq!(wrap(w, "arrived.desktop", 100.0), vec!["arrived.", "desktop"]);
    }

    /// the Desktop folder as user-dirs.dirs names it
    #[test]
    fn the_desktop_folder_is_the_one_set() {
        assert_eq!(folder_from("XDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\nXDG_MUSIC_DIR=\"$HOME/Music\"", "/home/x"), Some(PathBuf::from("/home/x/Schreibtisch")));
        assert_eq!(folder_from("XDG_DESKTOP_DIR=\"/data/desk\"", "/home/x"), Some(PathBuf::from("/data/desk")));
        // (set to the home folder: no Desktop folder wanted; ours stays ~/Desktop, not all of home)
        assert_eq!(folder_from("XDG_DESKTOP_DIR=\"$HOME/\"", "/home/x"), None);
        assert_eq!(folder_from("XDG_MUSIC_DIR=\"$HOME/Music\"", "/home/x"), None);
        // (the other folders, #123)
        let es = "XDG_DESKTOP_DIR=\"$HOME/Escritorio\"\nXDG_PICTURES_DIR=\"$HOME/Imágenes\"\nXDG_VIDEOS_DIR=\"$HOME/\"";
        assert_eq!(dir_from(es, "PICTURES", "/home/x"), Some(PathBuf::from("/home/x/Imágenes")));
        assert_eq!(dir_from(es, "VIDEOS", "/home/x"), None);
        assert_eq!(dir_from(es, "MUSIC", "/home/x"), None);
    }

    /// a file's type from its name: the longest ending known wins; its icon's names in order
    #[test]
    fn a_files_icon_is_its_types() {
        let by: HashMap<String, String> = [("gz", "application/gzip"), ("tar.gz", "application/x-compressed-tar"), ("pdf", "application/pdf")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(type_of(&by, "backup.tar.gz"), Some("application/x-compressed-tar"));
        assert_eq!(type_of(&by, "notes.GZ"), Some("application/gzip"));
        assert_eq!(type_of(&by, "Report.final.PDF"), Some("application/pdf"));
        assert_eq!(type_of(&by, "README"), None);
        assert_eq!(plain_type("song.FLAC"), "audio/x-generic");
        let (names, _) = icon_names(&item("x", Kind::Folder), false);
        assert_eq!(names[0], "folder");
        assert_eq!(icon_names(&item(":trash", Kind::Trash), true).0[0], "user-trash-full");
    }

    /// a new name is taken only when a file can have it and nothing has it already; a .desktop
    /// file that isn't marked to run is a plain file
    #[test]
    fn files_are_renamed_and_shortcuts_trusted_with_care() {
        let dir = std::env::temp_dir().join(format!("monolith-deskicons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        assert_eq!(rename(&dir.join("a.txt"), "b.txt"), None);
        assert_eq!(rename(&dir.join("a.txt"), "../up.txt"), None);
        assert_eq!(rename(&dir.join("a.txt"), "  "), None);
        assert_eq!(rename(&dir.join("a.txt"), " c.txt ").as_deref(), Some("c.txt"));
        assert!(dir.join("c.txt").exists() && !dir.join("a.txt").exists());
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "b");
        assert_eq!(free_name(&dir, "b.txt"), "b.txt 2");
        assert_eq!(new_folder(&dir).as_deref(), Some("New folder"));
        assert_eq!(new_folder(&dir).as_deref(), Some("New folder 2"));
        // a shortcut that only arrived: a file; marked to run: an app
        let entry = "[Desktop Entry]\nType=Application\nName=Paint\nExec=paint %f\nIcon=paint\n";
        std::fs::write(dir.join("paint.desktop"), entry).unwrap();
        let o = Opts { on: true, size: 48, home: true, trash: false, screen: String::new() };
        let (found, _) = scan(&dir, &o);
        assert_eq!(found[0].kind, Kind::Home);
        let paint = found.iter().find(|i| i.key == "paint.desktop").unwrap();
        assert_eq!((paint.kind.clone(), paint.label.as_str()), (Kind::File, "paint.desktop"));
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("paint.desktop"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let (found, _) = scan(&dir, &o);
        let paint = found.iter().find(|i| i.key == "paint.desktop").unwrap();
        assert_eq!((paint.kind.clone(), paint.label.as_str(), paint.icon.as_str()), (Kind::App { exec: "paint %f".into(), terminal: false, dir: String::new() }, "Paint", "paint"));
        // (folders first, then by name)
        let keys: Vec<&str> = found.iter().skip(1).map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["New folder", "New folder 2", "b.txt", "c.txt", "paint.desktop"]);
        assert_eq!(uri_path("/home/x/My file (1).txt"), "/home/x/My%20file%20%281%29.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
