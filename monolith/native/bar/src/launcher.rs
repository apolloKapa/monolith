//! The launcher, and the lists that work the same way: your apps (their .desktop files), the
//! clipboard's history (cliphist), emojis (the shell's list), the power menu. Found as you type,
//! picked with Enter or a click. A list is read when it opens and let go when it closes.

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

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Apps, Clipboard, Emoji, Power, Keys, Windows }

#[derive(Clone, Debug)]
pub enum Do { Run { exec: String, terminal: bool }, Clip(String), Copy(String), Cmd(Vec<String>), Lock, Nothing }

#[derive(Clone, Debug)]
pub struct Entry {
    /// its desktop file's name ("org.gnome.Nautilus"; apps only)
    pub id: String,
    pub name: String,
    pub sub: String,
    keywords: String,
    /// an app's icon (a theme name or a path)
    pub icon: String,
    /// or a glyph: (text, 1 = Monolith's icon font, 2 = the emoji font)
    pub glyph: Option<(String, u8)>,
    pub act: Do,
}

fn dirs() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut v = vec![std::env::var("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share"))];
    v.extend(std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into()).split(':').map(String::from));
    v.push(format!("{home}/.local/share/flatpak/exports/share"));
    v.push("/var/lib/flatpak/exports/share".into());
    v
}

/// a list's entries
pub fn load(kind: Kind) -> Vec<Entry> {
    match kind { Kind::Apps => apps(), Kind::Clipboard => clipboard(), Kind::Emoji => emoji(), Kind::Power => power(), Kind::Keys => keys(), Kind::Windows => windows() }
}

/// your open windows (the focused one first), their app's icon; picking one goes to it
fn windows() -> Vec<Entry> {
    let mut out = Vec::new();
    let mk = |title: String, app: String, act: Do| Entry { id: String::new(), name: if title.is_empty() { app.clone() } else { title }, sub: app.clone(), keywords: String::new(), icon: app.to_lowercase(), glyph: None, act };
    if crate::hypr::here() {
        if let Ok(o) = Command::new("hyprctl").args(["clients", "-j"]).output() {
            let mut list: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
            list.retain(|c| c["workspace"]["id"].as_i64().is_some_and(|i| i > 0));
            list.sort_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(99));
            for c in list {
                // (an address is hex, nothing else: it goes into a command)
                let addr = c["address"].as_str().unwrap_or("").to_string();
                let Some(id) = addr.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()) else { continue };
                out.push(mk(c["title"].as_str().unwrap_or("").into(), c["class"].as_str().unwrap_or("").into(),
                    Do::Cmd(vec!["sh".into(), "-c".into(), "hyprctl dispatch \"hl.dsp.focus({ window = 'address:$1' })\" | grep -q ok || hyprctl dispatch focuswindow \"address:$1\"".into(), "_".into(), format!("0x{id:x}")])));
            }
        }
        return out;
    }
    if let Ok(o) = Command::new("niri").args(["msg", "-j", "windows"]).output() {
        let mut list: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
        list.sort_by_key(|w| !w["is_focused"].as_bool().unwrap_or(false));
        for w in list {
            let id = w["id"].as_u64().unwrap_or(0);
            out.push(mk(w["title"].as_str().unwrap_or("").into(), w["app_id"].as_str().unwrap_or("").into(),
                Do::Cmd(vec!["niri".into(), "msg".into(), "action".into(), "focus-window".into(), "--id".into(), id.to_string()])));
        }
    }
    out
}

/// what a keybind does, in words: its own title, else its action made readable
fn says(action: &str) -> String {
    let words: Vec<String> = action.split('"').enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, w)| w.to_string()).collect();
    let first = action.split_whitespace().next().unwrap_or("");
    let cap = |t: &str| { let mut c = t.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    if first == "spawn" || first == "spawn-sh" {
        // (Monolith's own: "Open <menu>"; another program: "Run <it>")
        if words.first().is_some_and(|w| w.ends_with("/monolith") || w == "monolith") {
            let rest: Vec<&str> = words.iter().skip(1).map(String::as_str).filter(|w| *w != "msg" && *w != "toggle").collect();
            return cap(&format!("{} (Monolith)", rest.join(" ")));
        }
        return format!("Run {}", words.first().map(|w| w.rsplit('/').next().unwrap_or(w).to_string()).unwrap_or_default());
    }
    cap(&first.replace('-', " "))
}

/// the keybinds: niri's config (keybinds.kdl and config.kdl), Hyprland's from hyprctl
fn keys() -> Vec<Entry> {
    let mut out = Vec::new();
    let mk = |keys: String, what: String| Entry { id: String::new(), name: what, sub: keys, keywords: String::new(), icon: String::new(), glyph: Some(("\u{e312}".into(), 1)), act: Do::Nothing };
    if crate::hypr::here() {
        if let Ok(o) = Command::new("hyprctl").args(["binds", "-j"]).output() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                for b in v.as_array().into_iter().flatten() {
                    let m = b["modmask"].as_u64().unwrap_or(0);
                    let mut k = Vec::new();
                    for (bit, name) in [(64, "Super"), (4, "Ctrl"), (8, "Alt"), (1, "Shift")] { if m & bit != 0 { k.push(name.to_string()); } }
                    k.push(b["key"].as_str().unwrap_or("").to_string());
                    let desc = b["description"].as_str().filter(|d| !d.is_empty()).map(String::from)
                        .unwrap_or_else(|| format!("{} {}", b["dispatcher"].as_str().unwrap_or(""), b["arg"].as_str().unwrap_or("")).trim().to_string());
                    out.push(mk(k.join("+"), desc));
                }
            }
        }
        return out;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    for f in [format!("{home}/.config/niri/config/keybinds.kdl"), format!("{home}/.config/niri/config.kdl")] {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with("//") { continue; }
            // "Mod+T hotkey-overlay-title=\"…\" allow-when-locked=true { action …; }"
            let (Some(open), Some(close)) = (l.find('{'), l.rfind('}')) else { continue };
            let head = &l[..open];
            let keys = head.split_whitespace().next().unwrap_or("");
            if !keys.contains('+') && !keys.starts_with("XF86") && !keys.starts_with("Print") { continue; }
            let title = head.split("hotkey-overlay-title=\"").nth(1).and_then(|t| t.split('"').next()).map(String::from);
            let action = l[open + 1..close].trim().trim_end_matches(';');
            out.push(mk(keys.to_string(), title.unwrap_or_else(|| says(action))));
        }
    }
    out
}

/// every app to show (the first file of each name wins: yours over the system's)
pub fn apps() -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for d in dirs() {
        let Ok(rd) = std::fs::read_dir(format!("{d}/applications")) else { continue };
        for f in rd.flatten() {
            let path = f.path();
            let id = f.file_name().to_string_lossy().to_string();
            if !id.ends_with(".desktop") || !seen.insert(id) { continue; }
            if let Some(mut e) = parse(&std::fs::read_to_string(&path).unwrap_or_default()) { e.id = f.file_name().to_string_lossy().trim_end_matches(".desktop").to_string(); out.push(e); }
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
    Some(Entry { id: String::new(), name: name?, sub: generic.or(comment).unwrap_or_default(), keywords, icon, glyph: None, act: Do::Run { exec: exec?, terminal } })
}

/// the clipboard's history, newest first (cliphist's; a picture says so)
fn clipboard() -> Vec<Entry> {
    let Ok(o) = Command::new("cliphist").arg("list").output() else { return Vec::new() };
    String::from_utf8_lossy(&o.stdout).lines().take(300).filter_map(|line| {
        let (_, text) = line.split_once('\t')?;
        let (name, glyph) = match text.strip_prefix("[[ binary data ").and_then(|t| t.strip_suffix(" ]]")) {
            Some(what) => (format!("Picture · {what}"), "\u{e3f4}"),
            None => (text.split_whitespace().collect::<Vec<_>>().join(" "), "\u{e14f}"),
        };
        Some(Entry { id: String::new(), name, sub: String::new(), keywords: String::new(), icon: String::new(), glyph: Some((glyph.into(), 1)), act: Do::Clip(line.to_string()) })
    }).collect()
}

/// the shell's emoji list (core/emoji.js: [emoji, name, group, short names, tags])
fn emoji() -> Vec<Entry> {
    let home = std::env::var("HOME").unwrap_or_default();
    let Ok(js) = std::fs::read_to_string(format!("{home}/.local/share/monolith/shell/core/emoji.js")) else { return Vec::new() };
    let Some(start) = js.find("var list = ") else { return Vec::new() };
    let rest = &js[start + 11..];
    let Some(end) = rest.find("];") else { return Vec::new() };
    let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&rest[..end + 1]) else { return Vec::new() };
    list.iter().filter_map(|e| {
        let ch = e[0].as_str()?.to_string();
        Some(Entry { id: String::new(), name: e[1].as_str()?.to_string(), sub: String::new(), icon: String::new(),
            keywords: format!("{} {}", e[3].as_str().unwrap_or(""), e[4].as_str().unwrap_or("")),
            glyph: Some((ch.clone(), 2)), act: Do::Copy(ch) })
    }).collect()
}

fn power() -> Vec<Entry> {
    let e = |name: &str, sub: &str, g: &str, act: Do| Entry { id: String::new(), name: name.into(), sub: sub.into(), keywords: String::new(), icon: String::new(), glyph: Some((g.into(), 1)), act };
    let quit = if crate::hypr::here() { vec!["hyprctl".into(), "dispatch".into(), "hl.dsp.exit()".into()] } else { vec!["niri".into(), "msg".into(), "action".into(), "quit".into(), "--skip-confirmation".into()] };
    vec![
        e("Lock", "Your session stays as it is", "\u{e897}", Do::Lock),
        e("Log out", "Back to the login screen", "\u{e9ba}", Do::Cmd(quit)),
        e("Suspend", "Sleep: back where you were", "\u{ef44}", Do::Cmd(vec!["loginctl".into(), "suspend".into()])),
        e("Restart", "", "\u{f053}", Do::Cmd(vec!["loginctl".into(), "reboot".into()])),
        e("Shut down", "", "\u{e8ac}", Do::Cmd(vec!["loginctl".into(), "poweroff".into()])),
    ]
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
    // (the clipboard keeps its newest-first order; the rest, shortest names first)
    scored.sort_by_key(|&(s, i)| (s, if matches!(apps[i].act, Do::Clip(_)) { i } else { apps[i].name.len() }));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// what an entry does (Lock is the shell's own: false for the rest)
pub fn launch(e: &Entry) -> bool {
    if matches!(e.act, Do::Run { .. }) { crate::sounds::play("launch"); }
    let quiet = |c: &mut Command| { c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()); };
    match &e.act {
        Do::Run { exec, terminal } => { run(exec, *terminal); false }
        // (the entry back to the clipboard: cliphist decodes it from its line)
        Do::Clip(line) => {
            let line = line.clone();
            std::thread::spawn(move || {
                use std::io::Write;
                let Ok(mut dec) = Command::new("cliphist").arg("decode").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn() else { return };
                if let Some(mut i) = dec.stdin.take() { let _ = i.write_all(line.as_bytes()); }
                let Some(out) = dec.stdout.take() else { return };
                let _ = Command::new("wl-copy").stdin(out).status();
                let _ = dec.wait();
            });
            false
        }
        Do::Copy(t) => { let mut c = Command::new("wl-copy"); c.arg("--").arg(t); quiet(&mut c); let _ = c.spawn(); false }
        Do::Cmd(argv) => { let mut c = Command::new(&argv[0]); c.args(&argv[1..]); quiet(&mut c); let _ = c.spawn(); false }
        Do::Lock => true,
        Do::Nothing => false,
    }
}

/// an Exec line split as the desktop entry spec says (quoted arguments, \\ escapes inside them),
/// the field codes (%f, %U, %i…) left out and %% made %; never handed to a shell, so a ; or a $
/// in it is only a character
pub fn exec_argv(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut cur, mut quoted, mut any) = (String::new(), false, false);
    let mut chars = exec.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => { quoted = !quoted; any = true; }
            '\\' if quoted => { if let Some(n) = chars.next() { cur.push(n); } }
            c if c.is_whitespace() && !quoted => { if any || !cur.is_empty() { out.push(std::mem::take(&mut cur)); any = false; } }
            '%' => match chars.next() {
                Some('%') => cur.push('%'),
                Some(_) => { any = true; }   // (a field code: nothing for it, the app opens with no file)
                None => cur.push('%'),
            },
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() { out.push(cur); }
    out.retain(|a| !a.is_empty());
    out
}

/// the terminal command (Settings → Search's, else the old launcher's, else kitty), as words
pub fn terminal_argv() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let read = |f: &str| std::fs::read_to_string(format!("{home}/.config/monolith/{f}")).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or_default();
    let t = read("next.json")["search"]["terminal"].as_str().filter(|s| !s.is_empty()).map(String::from)
        .or_else(|| read("settings.json")["launcher"]["terminalCommand"].as_str().filter(|s| !s.is_empty()).map(String::from))
        .unwrap_or_else(|| "kitty -e".into());
    let mut v = exec_argv(&t);
    // ("kitty" alone: it needs -e before the program)
    if v.len() == 1 && v[0] == "kitty" { v.push("-e".into()); }
    v
}

/// an app started on its own (not a child of the bar)
fn run(exec: &str, terminal: bool) {
    let mut argv = exec_argv(exec);
    if argv.is_empty() { return; }
    if terminal { let mut t = terminal_argv(); t.append(&mut argv); argv = t; }
    let _ = Command::new("setsid").arg("-f").args(&argv)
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
    pub kind: Kind,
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
    let hint = match v.kind { Kind::Apps => "Search your apps", Kind::Clipboard => "Search what you copied", Kind::Emoji => "Search emojis", Kind::Power => "Lock, log out, restart…", Kind::Keys => "Search your keybinds", Kind::Windows => "Go to a window" };
    let end = if v.query.is_empty() { p.text(&mut pm, hint, tx + 6.0 * s, mid, 15.0 * s, dim, false); tx - 2.0 * s }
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
        // its glyph (an emoji, an icon on a tile), its app icon, else a tile with its first letter
        let isz = (34.0 * s).round() as u32;
        if let Some((g, k)) = &e.glyph {
            if *k == 1 { Painter::pill(&mut pm, fx + 10.0 * s, rm - 17.0 * s, 34.0 * s, 34.0 * s, 12.0 * s, p.colors.soft); }
            let gx = fx + 27.0 * s - if *k == 2 { 13.0 } else { 11.0 } * s;
            // (an emoji joined from several, "heart on fire": its first, the renderer joins none)
            let g: String = if *k == 2 { g.chars().take(1).collect() } else { g.clone() };
            p.text_k(&mut pm, &g, gx, rm, if *k == 2 { 24.0 } else { 20.0 } * s, text, *k);
        } else if let Some(ic) = (!e.icon.is_empty()).then(|| icons.get(&e.icon, isz)).flatten() {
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
    if v.results.is_empty() {
        let none = if v.apps.is_empty() && v.kind == Kind::Clipboard { "Nothing copied yet" } else { "Nothing matches that" };
        p.text(&mut pm, none, fx + 14.0 * s, y0 + 24.0 * s, 13.5 * s, dim, false);
    }

    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

/// an app started by its desktop file's name (a pinned app); false when there's none
pub fn start(id: &str) -> bool {
    match apps().into_iter().find(|e| e.id.eq_ignore_ascii_case(id)) { Some(e) => { launch(&e); true } None => false }
}

#[cfg(test)]
mod exec_tests {
    use super::exec_argv;
    #[test]
    fn splits_like_the_spec() {
        assert_eq!(exec_argv("firefox %u"), vec!["firefox"]);
        assert_eq!(exec_argv("app --open=%f -x"), vec!["app", "--open=", "-x"]);
        assert_eq!(exec_argv(r#""/opt/My App/run" --name "a \"b\"""#), vec!["/opt/My App/run", "--name", r#"a "b""#]);
        assert_eq!(exec_argv("echo 100%%"), vec!["echo", "100%"]);
        assert_eq!(exec_argv("sh -c 'x'; rm -rf ~"), vec!["sh", "-c", "'x';", "rm", "-rf", "~"]);
        assert_eq!(exec_argv("   "), Vec::<String>::new());
    }
}
