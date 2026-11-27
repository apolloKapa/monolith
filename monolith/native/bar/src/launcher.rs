//! The launcher: your apps (their .desktop files), found as you type, started with Enter or a
//! click. The list is read when it opens and let go when it closes.

use std::collections::HashSet;
use std::process::Command;

use tiny_skia::PixmapMut;

use crate::draw::{c, Painter};

pub const W: u32 = 560;
pub const ROWS: usize = 8;
const ROW: f32 = 50.0;
const FIELD: f32 = 50.0;
const PAD: f32 = 12.0;
pub const H: u32 = (PAD * 2.0 + FIELD + 8.0 + ROW * ROWS as f32) as u32;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub sub: String,
    keywords: String,
    exec: String,
    pub icon: String,
    terminal: bool,
}

fn dirs() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut v = vec![std::env::var("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share"))];
    v.extend(std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into()).split(':').map(String::from));
    v.push(format!("{home}/.local/share/flatpak/exports/share"));
    v.push("/var/lib/flatpak/exports/share".into());
    v
}

/// every app to show (the first file of each name wins: yours over the system's)
pub fn load() -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for d in dirs() {
        let Ok(rd) = std::fs::read_dir(format!("{d}/applications")) else { continue };
        for f in rd.flatten() {
            let path = f.path();
            let id = f.file_name().to_string_lossy().to_string();
            if !id.ends_with(".desktop") || !seen.insert(id) { continue; }
            if let Some(e) = parse(&std::fs::read_to_string(&path).unwrap_or_default()) { out.push(e); }
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

fn parse(text: &str) -> Option<Entry> {
    let mut in_entry = false;
    let (mut name, mut generic, mut comment, mut exec, mut keywords, mut icon) = (None, None, None, None, String::new(), String::new());
    let (mut hidden, mut terminal, mut app) = (false, false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') { in_entry = line == "[Desktop Entry]"; continue; }
        if !in_entry { continue; }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.to_string()),
            "GenericName" => generic = Some(v.to_string()),
            "Comment" => comment = Some(v.to_string()),
            "Exec" => exec = Some(v.to_string()),
            "Keywords" => keywords = v.replace(';', " "),
            "Icon" => icon = v.trim().to_string(),
            "NoDisplay" | "Hidden" => hidden |= v == "true",
            "Terminal" => terminal = v == "true",
            "Type" => app = v == "Application",
            _ => {}
        }
    }
    if hidden || !app { return None; }
    Some(Entry { name: name?, sub: generic.or(comment).unwrap_or_default(), keywords, exec: exec?, terminal, icon })
}

/// the apps matching `q`, best first (a name starting with it, then a word in it starting with it,
/// then anywhere in the name, then in its description or keywords)
pub fn search(apps: &[Entry], q: &str) -> Vec<usize> {
    let q = q.trim().to_lowercase();
    if q.is_empty() { return (0..apps.len()).collect(); }
    let mut scored: Vec<(u32, usize)> = apps.iter().enumerate().filter_map(|(i, e)| {
        let n = e.name.to_lowercase();
        let score = if n.starts_with(&q) { 0 }
            else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) { 1 }
            else if n.contains(&q) { 2 }
            else if e.sub.to_lowercase().contains(&q) || e.keywords.to_lowercase().contains(&q) { 3 }
            else { return None };
        Some((score, i))
    }).collect();
    scored.sort_by_key(|&(s, i)| (s, apps[i].name.len()));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// started on its own (not a child of the bar): its Exec line without the %f/%u… codes
pub fn launch(e: &Entry) {
    let mut cmd: Vec<String> = Vec::new();
    for part in e.exec.split_whitespace() {
        if part.len() == 2 && part.starts_with('%') { continue; }
        cmd.push(part.replace("%%", "%"));
    }
    let line = cmd.join(" ");
    let line = if e.terminal { format!("kitty -e {line}") } else { line };
    let _ = Command::new("setsid").args(["-f", "sh", "-c", &format!("exec {line}")])
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

/// an app's colour: the same for a name every time
fn tint(name: &str) -> tiny_skia::Color {
    const T: [(u8, u8, u8); 6] = [(198, 191, 255), (255, 180, 171), (166, 218, 149), (240, 198, 116), (138, 206, 255), (244, 172, 220)];
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let (r, g, b) = T[(h % 6) as usize];
    c(r, g, b, 255)
}

pub struct View<'a> {
    pub apps: &'a [Entry],
    pub results: &'a [usize],
    pub query: &'a str,
    pub sel: usize,
    pub top: usize,
    pub hover: Option<usize>,
}

/// the panel at `progress` (0..1, it fades and grows in); returns each row's box (logical) and index
pub fn paint(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (text, dim) = (p.colors.text, p.colors.dim);
    let ink = c(29, 26, 46, 255);   // (on the letter tiles' own colours)
    let (wf, hf) = (w as f32, h as f32);
    let dy = (1.0 - progress) * 14.0 * s;
    Painter::pill(&mut pm, 0.0, dy, wf, hf - dy, 24.0 * s, p.colors.edge);
    Painter::pill(&mut pm, s, dy + s, wf - 2.0 * s, hf - dy - 2.0 * s, 23.0 * s, p.colors.panel);

    // the search field
    let (fx, fy, fw) = (PAD * s, dy + PAD * s, wf - 2.0 * PAD * s);
    Painter::pill(&mut pm, fx, fy, fw, FIELD * s, 18.0 * s, p.colors.soft);
    let mid = fy + FIELD * s / 2.0;
    p.text(&mut pm, "\u{e8b6}", fx + 14.0 * s, mid, 22.0 * s, dim, true);
    let tx = fx + 48.0 * s;
    // (the cursor before the hint while nothing's typed, after the text once something is)
    let end = if v.query.is_empty() { p.text(&mut pm, "Search your apps", tx + 6.0 * s, mid, 15.0 * s, dim, false); tx - 2.0 * s }
              else { p.text(&mut pm, v.query, tx, mid, 15.0 * s, text, false) };
    Painter::pill(&mut pm, end + 2.0 * s, mid - 10.0 * s, 2.0 * s, 20.0 * s, 1.0 * s, p.colors.accent);
    let count = format!("{}", v.results.len());
    let cw = p.width(&count, 12.0 * s);
    p.text(&mut pm, &count, fx + fw - cw - 16.0 * s, mid, 12.0 * s, dim, false);

    // the results
    let mut rows = Vec::new();
    let y0 = fy + FIELD * s + 8.0 * s;
    for (k, &i) in v.results.iter().skip(v.top).take(ROWS).enumerate() {
        let e = &v.apps[i];
        let ry = y0 + k as f32 * ROW * s;
        let at = v.top + k;
        if at == v.sel { Painter::pill(&mut pm, fx, ry, fw, (ROW - 4.0) * s, 15.0 * s, p.colors.softer); }
        else if v.hover == Some(at) { Painter::pill(&mut pm, fx, ry, fw, (ROW - 4.0) * s, 15.0 * s, p.colors.soft); }
        let rm = ry + (ROW - 4.0) * s / 2.0;
        // its icon, else a tile with its first letter
        let isz = (34.0 * s).round() as u32;
        if let Some(ic) = (!e.icon.is_empty()).then(|| icons.get(&e.icon, isz)).flatten() {
            pm.draw_pixmap((fx + 10.0 * s) as i32, (rm - 17.0 * s) as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        } else {
            Painter::pill(&mut pm, fx + 10.0 * s, rm - 17.0 * s, 34.0 * s, 34.0 * s, 12.0 * s, tint(&e.name));
            let letter: String = e.name.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
            let lw = p.width(&letter, 15.0 * s);
            p.text(&mut pm, &letter, fx + 27.0 * s - lw / 2.0, rm, 15.0 * s, ink, false);
        }
        let room = fw - 70.0 * s;
        let cut = |p: &mut Painter, t: &str, px: f32| { let mut t = t.to_string(); while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); } t };
        if e.sub.is_empty() {
            let n = cut(p, &e.name, 14.0 * s);
            p.text(&mut pm, &n, fx + 56.0 * s, rm, 14.0 * s, text, false);
        } else {
            let n = cut(p, &e.name, 14.0 * s);
            p.text(&mut pm, &n, fx + 56.0 * s, rm - 8.0 * s, 14.0 * s, text, false);
            let sb = cut(p, &e.sub, 12.0 * s);
            p.text(&mut pm, &sb, fx + 56.0 * s, rm + 10.0 * s, 12.0 * s, dim, false);
        }
        rows.push((fx / s, ry / s, fw / s, ROW - 4.0, at));
    }
    if v.results.is_empty() { p.text(&mut pm, "No app matches that", fx + 14.0 * s, y0 + 24.0 * s, 13.5 * s, dim, false); }

    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}
