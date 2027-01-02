//! The launcher, and the lists that work the same way: your apps (their .desktop files), the
//! clipboard's history (cliphist), emojis (the shell's list), the power menu. Found as you type,
//! picked with Enter or a click. A list is read when it opens and let go when it closes.

use std::collections::HashSet;
use std::process::Command;

use tiny_skia::PixmapMut;

use crate::draw::{c, Painter};

pub const W: u32 = 560;
pub const ROWS: usize = 8;
pub const ROW: f32 = 50.0;
pub const FIELD: f32 = 50.0;
/// the menu's margin: 12, more as Roundness makes its window's corners cut in
pub fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
/// the menu's height (as tall as its margin needs)
pub fn h() -> u32 { (pad() * 2.0 + FIELD + 8.0 + ROW * ROWS as f32) as u32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Apps, Clipboard, Emoji, Power, Keys, Windows }

#[derive(Clone, Debug)]
pub enum Do { Run { exec: String, terminal: bool, dir: String }, Clip(String), Pinned(u64), Copy(String), Cmd(Vec<String>), Power(&'static str), Lock, Nothing }

#[derive(Clone, Debug)]
pub struct Entry {
    /// its desktop file's name ("org.gnome.Nautilus"; apps only)
    pub id: String,
    pub name: String,
    pub sub: String,
    pub keywords: String,
    /// an app's icon (a theme name or a path)
    pub icon: String,
    /// or a glyph: (text, 1 = Monolith's icon font, 2 = the emoji font)
    pub glyph: Option<(String, u8)>,
    pub act: Do,
    /// its desktop file's Categories ("Network;WebBrowser;"; apps only)
    pub cats: String,
}

pub fn dirs() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut v = vec![std::env::var("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share"))];
    v.extend(std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into()).split(':').map(String::from));
    v.push(format!("{home}/.local/share/flatpak/exports/share"));
    v.push("/var/lib/flatpak/exports/share".into());
    v
}

/// a list's entries
pub fn load(kind: Kind) -> Vec<Entry> {
    match kind { Kind::Apps => apps(), Kind::Clipboard => clipboard(), Kind::Emoji => emoji(), Kind::Power => power(), Kind::Keys => crate::keygrid::load(), Kind::Windows => windows() }
}

/// your open windows (the focused one first), their app's icon; picking one goes to it
fn windows() -> Vec<Entry> {
    let mut out = Vec::new();
    // (each with its window's id in `id`: its picture, its workspace (wingrid.rs); the app by its
    // name, "Firefox", its id to search by)
    let mut seen: std::collections::HashMap<String, (String, String)> = Default::default();
    let mut mk = |id: u64, title: String, app: String, act: Do| {
        let (name, icon) = seen.entry(app.clone()).or_insert_with(|| {
            let text = desktop_file(&app).and_then(|f| std::fs::read_to_string(f.1).ok()).unwrap_or_default();
            (entry_value(&text, "Name").filter(|n| !n.is_empty()).unwrap_or_else(|| app.clone()), crate::appicons::of_window(&app).or_else(|| entry_value(&text, "Icon")).unwrap_or_else(|| app.to_lowercase()))
        }).clone();
        Entry { cats: String::new(), id: id.to_string(), name: if title.is_empty() { name.clone() } else { crate::i18n::theirs(&title) }, sub: name, keywords: app, icon, glyph: None, act }
    };
    if crate::hypr::here() {
        if let Ok(o) = Command::new("hyprctl").args(["clients", "-j"]).output() {
            let mut list: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
            list.retain(|c| c["workspace"]["id"].as_i64().is_some_and(|i| i > 0));
            list.sort_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(99));
            for c in list {
                // (an address is hex, nothing else: it goes into a command)
                let addr = c["address"].as_str().unwrap_or("").to_string();
                let Some(id) = addr.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()) else { continue };
                out.push(mk(id, c["title"].as_str().unwrap_or("").into(), c["class"].as_str().unwrap_or("").into(),
                    Do::Cmd(vec!["sh".into(), "-c".into(), "hyprctl dispatch \"hl.dsp.focus({ window = 'address:$1' })\" | grep -q ok || hyprctl dispatch focuswindow \"address:$1\"".into(), "_".into(), format!("0x{id:x}")])));
            }
        }
        return out;
    }
    // (DriftWM: its windows from its socket, picked through `driftwm msg`; its ids one less)
    if crate::drift::here() {
        let mut list = crate::drift::windows();
        list.sort_by_key(|w| !w.3);
        for (id, app, title, _) in list {
            if crate::niri::helper_window(&app) { continue; }
            out.push(mk(id, title, app, Do::Cmd(vec!["driftwm".into(), "msg".into(), "focus".into(), "--id".into(), id.saturating_sub(1).to_string()])));
        }
        return out;
    }
    // (Umbriel: its windows from its socket, picked through `umbriel msg`)
    if crate::umbriel::here() {
        let mut list = crate::umbriel::windows();
        list.sort_by_key(|w| !w.3);
        for (id, app, title, _) in list {
            if crate::niri::helper_window(&app) { continue; }
            let Some(name) = crate::umbriel::window_name(id) else { continue };
            // (Bedrock answers Umbriel's actions on its own socket, through its own command)
            let prog = if crate::umbriel::bedrock() { "bedrock" } else { "umbriel" };
            out.push(mk(id, title, app, Do::Cmd(vec![prog.into(), "msg".into(), "window-focus".into(), name])));
        }
        return out;
    }
    // (sway: its windows from its tree, picked through swaymsg)
    if crate::sway::here() {
        let mut list = crate::sway::windows();
        list.sort_by_key(|w| !w.3);
        for (id, app, title, _) in list {
            if crate::niri::helper_window(&app) { continue; }
            out.push(mk(id, title, app, Do::Cmd(vec!["swaymsg".into(), format!("[con_id={id}] focus")])));
        }
        return out;
    }
    // (mango: its windows from its socket, picked through mmsg)
    if crate::mango::here() {
        let mut list = crate::mango::windows();
        list.sort_by_key(|w| !w.3);
        for (id, app, title, _) in list {
            if crate::niri::helper_window(&app) { continue; }
            out.push(mk(id, title, app, Do::Cmd(vec!["mmsg".into(), "dispatch".into(), "focusid".into(), format!("client,{id}")])));
        }
        return out;
    }
    if let Ok(o) = Command::new("niri").args(["msg", "-j", "windows"]).output() {
        let mut list: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
        list.sort_by_key(|w| !w["is_focused"].as_bool().unwrap_or(false));
        for w in list {
            if crate::niri::helper_window(w["app_id"].as_str().unwrap_or("")) { continue; }
            let id = w["id"].as_u64().unwrap_or(0);
            out.push(mk(id, w["title"].as_str().unwrap_or("").into(), w["app_id"].as_str().unwrap_or("").into(),
                Do::Cmd(vec!["niri".into(), "msg".into(), "action".into(), "focus-window".into(), "--id".into(), id.to_string()])));
        }
    }
    out
}

/// one of Monolith's own commands (what follows `monolith`), in words
fn monolith_says(args: &[&str]) -> String {
    let rest: Vec<&str> = args.iter().copied().filter(|w| *w != "msg" && *w != "toggle").collect();
    if rest == ["sidebar"] { return "Side panel: notifications, calendar, weather, music".into(); }
    let t = format!("{} (Monolith)", rest.join(" "));
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// what a keybind does, in words: its own title, else its action made readable
fn says(action: &str) -> String {
    let words: Vec<String> = action.split('"').enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, w)| w.to_string()).collect();
    let first = action.split_whitespace().next().unwrap_or("");
    let cap = |t: &str| { let mut c = t.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    if first == "spawn" || first == "spawn-sh" {
        // (Monolith's own: "Open <menu>"; another program: "Run <it>")
        if words.first().is_some_and(|w| w.ends_with("/monolith") || w == "monolith") {
            let rest: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
            return monolith_says(&rest);
        }
        return crate::i18n::trf("Run {}", &[&(words.first().map(|w| w.rsplit('/').next().unwrap_or(w).to_string()).unwrap_or_default())]);
    }
    cap(&first.replace('-', " "))
}

/// the keybinds: niri's config (keybinds.kdl and config.kdl), Hyprland's from hyprctl
/// the keys sway, DriftWM or Umbriel has now: (its keys, what it does), for Settings' list
pub fn wm_keys() -> Vec<(String, String)> {
    if !crate::sway::here() && !crate::drift::here() && !crate::umbriel::here() { return Vec::new(); }
    keys().into_iter().map(|e| (e.sub, e.name)).collect()
}

pub(crate) fn keys() -> Vec<Entry> {
    let mut out = Vec::new();
    let mk = |keys: String, what: String| Entry { cats: String::new(), id: String::new(), name: what, sub: keys, keywords: String::new(), icon: String::new(), glyph: Some(("\u{e312}".into(), 1)), act: Do::Nothing };
    if crate::hypr::here() {
        if let Ok(o) = Command::new("hyprctl").args(["binds", "-j"]).output() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                for b in v.as_array().into_iter().flatten() {
                    let m = b["modmask"].as_u64().unwrap_or(0);
                    let mut k = Vec::new();
                    for (bit, name) in [(64, "Super"), (4, "Ctrl"), (8, "Alt"), (1, "Shift")] { if m & bit != 0 { k.push(name.to_string()); } }
                    k.push(b["key"].as_str().unwrap_or("").to_string());
                    let arg = b["arg"].as_str().unwrap_or("");
                    let mono = arg.split_whitespace().next().is_some_and(|w| w == "monolith" || w.ends_with("/monolith"));
                    let desc = b["description"].as_str().filter(|d| !d.is_empty()).map(String::from)
                        .or_else(|| mono.then(|| monolith_says(&arg.split_whitespace().skip(1).collect::<Vec<_>>())))
                        .unwrap_or_else(|| format!("{} {}", b["dispatcher"].as_str().unwrap_or(""), b["arg"].as_str().unwrap_or("")).trim().to_string());
                    out.push(mk(k.join("+"), desc));
                }
            }
        }
        return out;
    }
    // (sway: the keys in its config as it read it, $variables filled in)
    if crate::sway::here() {
        for (keys, cmd) in crate::sway::bindings() {
            let k: Vec<String> = keys.split('+').map(|p| match p.to_lowercase().as_str() {
                "mod4" | "super" | "logo" => "Super".into(), "mod1" | "alt" => "Alt".into(), "ctrl" | "control" => "Ctrl".into(), "shift" => "Shift".into(),
                _ => { let mut c = p.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }
            }).collect();
            let words: Vec<&str> = cmd.split_whitespace().collect();
            let run = words.first().is_some_and(|w| *w == "exec");
            let mono = run && words.get(1).is_some_and(|w| *w == "monolith" || w.ends_with("/monolith"));
            let desc = if mono { monolith_says(&words[2..]) } else if run { words[1..].join(" ") } else { cmd.clone() };
            out.push(mk(k.join("+"), desc));
        }
        return out;
    }
    // (DriftWM: its keys as it has them now, its own and the config's, from its socket)
    if crate::drift::here() {
        if let Ok(o) = Command::new("driftwm").args(["msg", "--json", "bindings"]).output() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                let b = &v["Ok"]["Bindings"];
                let modk = match b["mod_key"].as_str().unwrap_or("super") { "alt" => "Alt", "mod3" => "Mod3", _ => "Super" };
                for k in b["keys"].as_array().into_iter().flatten() {
                    let (Some(t), Some(a)) = (k["trigger"].as_str(), k["action"].as_str()) else { continue };
                    let keys: Vec<String> = t.split('+').map(|p| match p.to_lowercase().as_str() {
                        "mod" => modk.to_string(), "super" | "logo" => "Super".into(), "ctrl" | "control" => "Ctrl".into(), "alt" => "Alt".into(), "shift" => "Shift".into(),
                        _ => { let mut c = p.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }
                    }).collect();
                    let words: Vec<&str> = a.split_whitespace().collect();
                    // (a command of Monolith's said as Monolith says it; DriftWM's actions as they're named)
                    let run = words.first().is_some_and(|w| *w == "spawn" || *w == "exec");
                    let mono = run && words.get(1).is_some_and(|w| *w == "monolith" || w.ends_with("/monolith"));
                    let desc = if mono { monolith_says(&words[2..]) } else if run { words[1..].join(" ") } else { a.replace('-', " ") };
                    out.push(mk(keys.join("+"), desc));
                }
            }
        }
        return out;
    }
    // (Umbriel: its keys as it has them now, from the config it runs (`umbriel config get`):
    // "Mod+Shift+Q" = "window-close", or a table with its action)
    // (Bedrock: the keys it has in force (its own defaults, Monolith's keymap and yours over them),
    // not niri's list: that named keys Bedrock doesn't have, and missed ones it does (#29). An older
    // Bedrock without the request: Monolith's keymap, read below as on niri)
    if let Some(binds) = crate::umbriel::bedrock().then(crate::umbriel::bedrock_binds).flatten() {
        for (k, a, tap) in binds {
            let words: Vec<&str> = a.split_whitespace().collect();
            let run = words.first().is_some_and(|w| *w == "spawn");
            let mono = run && words.get(1).is_some_and(|w| *w == "monolith" || w.ends_with("/monolith"));
            let said = a.replace('-', " ");
            let mut c = said.chars();
            let desc = if mono { monolith_says(&words[2..]) } else if run { words[1..].join(" ") } else { c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
            out.push(mk(k, if tap { crate::i18n::trf("{} (pressed and let go on its own)", &[&desc]) } else { desc }));
        }
        return out;
    }
    if crate::umbriel::real() {
        let get = |k: &str| Command::new("umbriel").args(["config", "get", k, "--json"]).output().ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()).map(|v| v["value"].clone()).unwrap_or_default();
        let modk = match get("general.mod_key").as_str().unwrap_or("Super").to_lowercase().as_str() { "alt" => "Alt", "ctrl" | "control" => "Ctrl", "shift" => "Shift", _ => "Super" };
        // (the mouse's own, always there in Umbriel, unless a key of yours took the button (#64))
        let binds = get("keybinds");
        let taken = |b: &str| binds.as_object().is_some_and(|m| m.keys().any(|k| { let k = k.to_lowercase(); k == format!("mod+{b}") || k == format!("{}+{b}", modk.to_lowercase()) }));
        for (b, name, what) in [("mouseleft", "MouseLeft", "Drag the window with the mouse"), ("mouseright", "MouseRight", "Resize the window with the mouse")] {
            if !taken(b) { out.push(mk(format!("{modk}+{name}"), crate::i18n::tr(what).to_string())); }
        }
        if let Some(binds) = binds.as_object() {
            for (t, v) in binds {
                let Some(a) = v.as_str().or_else(|| v["action"].as_str()) else { continue };
                let keys: Vec<String> = t.split('+').map(|p| match p.to_lowercase().as_str() {
                    "mod" => modk.to_string(), "super" | "logo" => "Super".into(), "ctrl" | "control" => "Ctrl".into(), "alt" => "Alt".into(), "shift" => "Shift".into(),
                    _ => { let mut c = p.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }
                }).collect();
                let words: Vec<&str> = a.split_whitespace().collect();
                // (a command of Monolith's said as Monolith says it; Umbriel's actions as they're named)
                let run = words.first().is_some_and(|w| *w == "spawn" || *w == "spawn-floating");
                let mono = run && words.get(1).is_some_and(|w| *w == "monolith" || w.ends_with("/monolith"));
                let desc = if mono { monolith_says(&words[2..]) } else if run { words[1..].join(" ") } else { a.replace('-', " ") };
                out.push(mk(keys.join("+"), desc));
            }
        }
        return out;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    // (mango: its keys are made from its own copy of the niri keymap, the one Settings changes;
    // before that copy is made, from niri's, or the keymap Monolith installs)
    let mut files = vec![format!("{home}/.config/niri/config/keybinds.kdl"), format!("{home}/.config/niri/config.kdl")];
    // (a keybinds.kdl that niri's config doesn't include (a config of your own, or one put in a
    // single file for an older niri): not niri's keys, the shortcuts in it were listed all the same)
    if std::fs::read_to_string(&files[1]).is_ok_and(|t| !t.lines().any(|l| { let l = l.trim(); l.starts_with("include") && l.contains("config/keybinds.kdl") })) { files.remove(0); }
    let mango = crate::mango::here();
    if mango {
        let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| format!("{home}/.config"));
        let mine = format!("{home}/.config/mango/monolith/keymap.kdl");
        files = if std::path::Path::new(&mine).is_file() { vec![mine] } else {
            let mut f = vec![format!("{conf}/niri/config/keybinds.kdl")];
            if let Some(d) = crate::makepal::shell_dir() {
                for k in ["../install/niri-keybinds.kdl", "../../config/niri/config/keybinds.kdl"] { f.push(d.join(k).to_string_lossy().to_string()); }
            }
            f.push(format!("{home}/.local/share/monolith/install/niri-keybinds.kdl"));
            f
        };
    }
    for f in files {
        if mango && !out.is_empty() { break; }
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
            let action = l.get(open + 1..close).unwrap_or("").trim().trim_end_matches(';');
            out.push(mk(keys.to_string(), title.unwrap_or_else(|| says(action))));
        }
    }
    out
}

/// every app to show (the first file of each name wins: yours over the system's)
pub fn apps() -> Vec<Entry> {
    let locs = locales();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for d in dirs() {
        // (folders inside too, as the desktop-entry rules have it: applications/vendor/editor.desktop
        // is "vendor-editor". Only the top folder was read, and such apps were missing (#634))
        let root = std::path::PathBuf::from(format!("{d}/applications"));
        let mut todo = vec![(root, String::new(), 0)];
        while let Some((dir, pre, depth)) = todo.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for f in rd.flatten() {
                let path = f.path();
                let name = f.file_name().to_string_lossy().to_string();
                if f.file_type().is_ok_and(|t| t.is_dir()) { if depth < 4 { todo.push((path, format!("{pre}{name}-"), depth + 1)); } continue; }
                let id = format!("{pre}{name}");
                if !id.ends_with(".desktop") || !seen.insert(id.clone()) { continue; }
                // (the menu entry of the Chisel that was a part of the shell, up to 8.2.7: nothing behind it now)
                if id == "monolith-clicker.desktop" { continue; }
                if let Some(mut e) = parse_in(&std::fs::read_to_string(&path).unwrap_or_default(), &locs) { e.id = id.trim_end_matches(".desktop").to_string(); out.push(e); }
            }
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// a desktop file's entry (an app's: its name, icon and command), for the desktop's shortcuts too
pub(crate) fn parse_entry(text: &str) -> Option<Entry> { parse_in(text, &locales()) }

/// the shell's language as desktop files name theirs, the closest first ("pt_BR", "pt"); none for English
fn locales() -> Vec<String> {
    let l = crate::i18n::lang();
    if l == "en" || l.is_empty() { return Vec::new(); }
    let full = l.replace('-', "_");
    let two = full.split('_').next().unwrap_or("").to_string();
    if full == two { vec![two] } else { vec![full, two] }
}

/// `locs`: its names in the shell's language when it has them (Name[el]=…), the English ones
/// kept to search by. Only the plain ones were read, and an app found by its Greek name wasn't (#474)
fn parse_in(text: &str, locs: &[String]) -> Option<Entry> {
    let mut in_entry = false;
    let (mut name, mut generic, mut comment, mut exec, mut keywords, mut icon) = (None, None, None, None, String::new(), String::new());
    // (each field's translation: how close its language is (0 the closest), and it)
    let mut own: [Option<(usize, String)>; 4] = Default::default();
    let (mut hidden, mut terminal, mut app) = (false, false, false);
    let (mut cats, mut dir) = (String::new(), String::new());
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') { in_entry = line == "[Desktop Entry]"; continue; }
        if !in_entry { continue; }
        let Some((k, v)) = line.split_once('=') else { continue };
        if let Some((base, loc)) = k.trim().strip_suffix(']').and_then(|k| k.split_once('[')) {
            let slot = match base { "Name" => 0, "GenericName" => 1, "Comment" => 2, "Keywords" => 3, _ => continue };
            if let Some(rank) = locs.iter().position(|l| l == loc) {
                if own[slot].as_ref().is_none_or(|(r, _)| rank < *r) { own[slot] = Some((rank, v.to_string())); }
            }
            continue;
        }
        match k.trim() {
            "Name" => name = Some(v.to_string()),
            "GenericName" => generic = Some(v.to_string()),
            "Comment" => comment = Some(v.to_string()),
            "Exec" => exec = Some(v.to_string()),
            "Keywords" => keywords = v.replace(';', " "),
            "Icon" => icon = v.trim().to_string(),
            "Categories" => cats = v.trim().to_string(),
            "NoDisplay" | "Hidden" => hidden |= v == "true",
            "Terminal" => terminal = v == "true",
            "Path" => dir = unescaped(v.trim()),
            "Type" => app = v == "Application",
            _ => {}
        }
    }
    if hidden || !app { return None; }
    let [own_name, own_generic, own_comment, own_keys] = own.map(|o| o.map(|(_, v)| v));
    if let Some(k) = own_keys { keywords = format!("{} {keywords}", k.replace(';', " ")); }
    if let (Some(n), Some(orig)) = (&own_name, &name) { if n != orig { keywords = format!("{keywords} {orig}"); } }
    let name = own_name.or(name);
    let (generic, comment) = (own_generic.or(generic), own_comment.or(comment));
    Some(Entry { id: String::new(), name: name?, sub: generic.or(comment).unwrap_or_default(), keywords, icon, glyph: None, act: Do::Run { exec: unescaped(&exec?), terminal, dir }, cats })
}

/// the clipboard's history, newest first (cliphist's). Each says what it is: a picture (its size,
/// shown small once it's read), a colour (its swatch), a link (its site), a command, a file's
/// place, or words (how many)
fn clipboard() -> Vec<Entry> {
    let Ok(o) = Command::new("cliphist").arg("list").output() else { return Vec::new() };
    let text = String::from_utf8_lossy(&o.stdout);
    let pins = crate::clipkeep::pins();
    // (the pinned ones on top, `id` the history's line for each; then the history without them)
    let entry = |line: &str, pic: Option<u64>, act: Do| {
        let (id, text) = line.split_once('\t')?;
        let (name, sub, glyph, icon) = clip_kind(&pic.map_or(id.to_string(), |p| format!("pin{p}")), text);
        Some(Entry { cats: String::new(), id: line.to_string(), name, sub, keywords: String::new(), icon, glyph: Some((crate::glyphs::icon(glyph).to_string(), 1)), act })
    };
    let mut out: Vec<Entry> = pins.iter().filter_map(|p| entry(&p.line, Some(p.id), Do::Pinned(p.id))).collect();
    out.extend(crate::clipkeep::rest(text.lines(), &pins).into_iter().take(300).filter_map(|l| entry(l, None, Do::Clip(l.to_string()))));
    crate::clipkeep::look(&crate::clipkeep::pictures(&out), false);
    out
}

/// one of the clipboard's entries as Overview shows it: what it is in a word, its colour if it's one
#[derive(Clone, Default, Debug)]
pub struct Clip { pub name: String, pub sub: String, pub kind: &'static str, pub icon: &'static str, pub colour: Option<(u8, u8, u8)>, pub line: String, pub pin: Option<u64> }
fn clip_of(line: &str, pin: Option<u64>) -> Option<Clip> {
    let (id, text) = line.split_once('\t')?;
    let (name, sub, icon, pic) = clip_kind(id, text);
    let kind = match icon { "image" => "Picture", "palette" => "Colour", "link" => "Link", "mail" => "Email address", "folder" => "File", "terminal" => "Command", _ => "Text" };
    let colour = pic.strip_prefix("swatch:#").and_then(|h| u32::from_str_radix(h, 16).ok()).map(|n| ((n >> 16) as u8, (n >> 8) as u8, n as u8));
    Some(Clip { name, sub, kind, icon, colour, line: line.to_string(), pin })
}
/// the first `n`: the pinned ones, then the newest
pub fn clip_top(n: usize) -> Vec<Clip> {
    let Ok(o) = Command::new("cliphist").arg("list").output() else { return Vec::new() };
    let text = String::from_utf8_lossy(&o.stdout);
    let pins = crate::clipkeep::pins();
    let mut out: Vec<Clip> = pins.iter().filter_map(|p| clip_of(&p.line, Some(p.id))).collect();
    out.extend(crate::clipkeep::rest(text.lines(), &pins).into_iter().take(n).filter_map(|l| clip_of(l, None)));
    out.truncate(n);
    out
}
/// the pictures among these, big enough for the control center's tiles; read on a thread, only
/// these kept
static SHOTS: std::sync::Mutex<Vec<(String, Option<tiny_skia::Pixmap>)>> = std::sync::Mutex::new(Vec::new());
const SHOT: u32 = 560;
pub fn clip_shots(l: &[Clip]) {
    let key = |c: &Clip| c.line.split('\t').next().unwrap_or("").to_string();
    let want: Vec<&Clip> = l.iter().filter(|c| c.icon == "image").collect();
    if let Ok(mut s) = SHOTS.lock() { s.retain(|t| want.iter().any(|c| key(c) == t.0)); }
    let dir = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("monolith-clip");
    for c in want {
        let id = key(c);
        if SHOTS.lock().is_ok_and(|s| s.iter().any(|t| t.0 == id)) { continue; }
        let got = if let Some(p) = c.pin { crate::wall::render(&crate::clipkeep::file(p), SHOT, SHOT) } else {
            // (its number only: it goes into a file's name)
            if id.is_empty() || !id.chars().all(|x| x.is_ascii_digit()) { continue; }
            let _ = std::fs::create_dir_all(&dir);
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)); }
            let f = dir.join(format!("{id}.shot"));
            let got = std::fs::File::create(&f).ok().and_then(|out| Command::new("cliphist").arg("decode").arg(&id).stdout(out).stderr(std::process::Stdio::null()).status().ok())
                .filter(|s| s.success()).and_then(|_| crate::wall::render(&f, SHOT, SHOT));
            let _ = std::fs::remove_file(&f);
            got
        };
        let pic = got.and_then(|v| tiny_skia::Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(SHOT, SHOT)?));
        if let Ok(mut s) = SHOTS.lock() { s.push((id, pic)); }
    }
}
/// one of them, if it's been read
pub fn with_shot<R>(c: &Clip, f: impl FnOnce(Option<&tiny_skia::Pixmap>) -> R) -> R {
    let id = c.line.split('\t').next().unwrap_or("");
    match SHOTS.lock() { Ok(s) => f(s.iter().find(|t| t.0 == id).and_then(|t| t.1.as_ref())), Err(_) => f(None) }
}
/// the control center gone: they go too
pub fn drop_shots() { if let Ok(mut s) = SHOTS.lock() { *s = Vec::new(); } }

/// back to the clipboard
pub fn clip_copy(c: &Clip) { launch(&Entry { cats: String::new(), id: String::new(), name: String::new(), sub: String::new(), keywords: String::new(), icon: String::new(), glyph: None, act: match c.pin { Some(id) => Do::Pinned(id), None => Do::Clip(c.line.clone()) } }); }

/// what a clipboard entry is: its name, its second line, its icon, and a picture or a swatch to
/// show in the icon's place ("clip:<id>", "swatch:#rrggbb")
fn clip_kind(id: &str, text: &str) -> (String, String, &'static str, String) {
    // (a picture: "[[ binary data 666 B png 320x200 ]]")
    if let Some(what) = text.strip_prefix("[[ binary data ").and_then(|t| t.strip_suffix(" ]]")) {
        let w: Vec<&str> = what.split_whitespace().collect();
        let size = w.get(..2).map(|x| x.join(" ")).unwrap_or_default();
        let kind = w.get(2).map(|k| k.to_uppercase()).unwrap_or_default();
        let dims = w.get(3).map(|d| d.replace('x', " × ")).unwrap_or_default();
        let picture = matches!(kind.as_str(), "PNG" | "JPEG" | "JPG" | "WEBP" | "BMP" | "GIF");
        let sub = [kind.as_str(), size.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        return (if dims.is_empty() { crate::i18n::tr("Picture").to_string() } else { crate::i18n::trf("Picture · {}", &[&dims]) }, sub, "image", if picture { format!("clip:{id}") } else { String::new() });
    }
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = text.trim();
    let words = t.split_whitespace().count();
    // (a colour code)
    let hex = t.strip_prefix('#').filter(|h| (h.len() == 6 || h.len() == 3) && h.chars().all(|c| c.is_ascii_hexdigit()));
    if let Some(h) = hex {
        let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
        return (one, crate::i18n::tr("Colour").to_string(), "palette", format!("swatch:#{}", h.to_lowercase()));
    }
    // (a link: its site under it)
    if !t.contains(char::is_whitespace) && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("www.")) {
        let host = t.split("://").last().unwrap_or(t).split(['/', '?', '#']).next().unwrap_or("").trim_start_matches("www.").to_string();
        return (one, crate::i18n::trf("Link · {}", &[&host]), "link", String::new());
    }
    if !t.contains(char::is_whitespace) && t.contains('@') && t.contains('.') && !t.starts_with('@') { return (one, crate::i18n::tr("Email address").to_string(), "mail", String::new()); }
    // (a place on the disk)
    if (t.starts_with('/') || t.starts_with("~/") || t.starts_with("file://")) && !t.contains('\n') && words <= 2 { return (one, crate::i18n::tr("File or folder").to_string(), "folder", String::new()); }
    // (a command: a prompt's "$ ", a pipe, or the start of one most terminals know)
    const CMDS: &[&str] = &["sudo", "doas", "cd", "ls", "git", "cargo", "npm", "pnpm", "yarn", "python", "python3", "pip", "make", "cmake", "docker", "podman", "systemctl", "rc-service", "emerge", "pacman", "paru", "yay", "apt", "dnf", "zypper", "xbps-install", "apk", "flatpak", "curl", "wget", "ssh", "rm", "cp", "mv", "mkdir", "chmod", "chown", "grep", "find", "cat", "echo", "export", "nix", "kill", "pkill", "monolith"];
    let first = t.trim_start_matches("$ ").split_whitespace().next().unwrap_or("");
    if words >= 2 && (t.starts_with("$ ") || t.contains("$ ") || t.contains(" | ") || t.contains(" && ") || CMDS.contains(&first)) && !t.contains(". ") {
        return (one, crate::i18n::tr("Command").to_string(), "terminal", String::new());
    }
    let chars = t.chars().count();
    let sub = if words > 1 { crate::i18n::trf("Text · {} words", &[&words]) } else { crate::i18n::trf("Text · {} characters", &[&chars]) };
    (one, sub, "content_paste", String::new())
}

/// the shell's emoji list (core/emoji.js), each with its group in `cats` (emojigrid.rs's lists)
fn emoji() -> Vec<Entry> {
    let Some(dir) = crate::makepal::shell_dir() else { return Vec::new() };
    let Ok(js) = std::fs::read_to_string(dir.join("core/emoji.js")) else { return Vec::new() };
    crate::emojigrid::parse(&js).into_iter().map(|(ch, name, group, short, tags)| Entry { cats: group.to_string(), id: String::new(), name, sub: String::new(), icon: String::new(),
        keywords: format!("{short} {tags}"), glyph: Some((ch.clone(), 2)), act: Do::Copy(ch) }).collect()
}

/// Hyprland's own exit: as a Lua config takes it, else as the classic one does (there Log out did nothing)
const HYPR_QUIT: &str = "hyprctl dispatch 'hl.dsp.exit()' 2>/dev/null | grep -qx ok || hyprctl dispatch exit";

fn power() -> Vec<Entry> {
    let e = |name: &str, sub: &str, g: &str, act: Do| Entry { cats: String::new(), id: String::new(), name: name.into(), sub: sub.into(), keywords: String::new(), icon: String::new(), glyph: Some((g.into(), 1)), act };
    let quit = if crate::mango::here() { vec!["mmsg".into(), "dispatch".into(), "quit".into()] }
        else if crate::drift::here() { vec!["driftwm".into(), "msg".into(), "action".into(), "quit".into()] }
        else if crate::sway::here() { vec!["swaymsg".into(), "exit".into()] }
        else if crate::umbriel::bedrock() { vec!["bedrock".into(), "msg".into(), "quit".into()] }
        else if crate::umbriel::here() { vec!["umbriel".into(), "msg".into(), "session-quit".into(), "skip-confirmation".into()] }
        else if crate::hypr::here() { vec!["sh".into(), "-c".into(), HYPR_QUIT.into()] } else { vec!["niri".into(), "msg".into(), "action".into(), "quit".into(), "--skip-confirmation".into()] };
    vec![
        e("Lock", "Your session stays as it is", "\u{e897}", Do::Lock),
        e("Log out", "Back to the login screen", "\u{e9ba}", Do::Cmd(quit)),
        e("Suspend", "Sleep: back where you were", "\u{ef44}", Do::Power("suspend")),
        e("Restart", "", "\u{f053}", Do::Power("reboot")),
        e("Shut down", "", "\u{e8ac}", Do::Power("poweroff")),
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
            // (a copied picture: the words on it)
            else if e.icon.starts_with("clip:") && crate::clipkeep::words(&e.id).is_some_and(|t| t.contains(&q)) { 3 }
            else { return None };
        Some((score, i))
    }).collect();
    // (the clipboard keeps its newest-first order, whatever matched better: an older entry starting
    // with what's typed came before a newer one with it inside (#475); the rest, best first and
    // then shortest names first)
    if apps.first().is_some_and(|e| matches!(e.act, Do::Clip(_) | Do::Pinned(_))) { return scored.into_iter().map(|(_, i)| i).collect(); }
    scored.sort_by_key(|&(s, i)| (s, apps[i].name.len()));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// what an entry does (Lock is the shell's own: false for the rest)
/// an emoji picked goes where you were typing (Settings → Menus & launcher → Launcher)
pub fn puts_emojis() -> bool { crate::settings::current()["search"]["emojiPaste"].as_bool() != Some(false) }
pub fn enter_says() -> &'static str { if puts_emojis() { "Enter puts it in" } else { "Enter copies" } }

pub fn launch(e: &Entry) -> bool {
    if matches!(e.act, Do::Run { .. }) { crate::sounds::play("launch"); }
    let quiet = |c: &mut Command| { c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()); };
    match &e.act {
        Do::Run { exec, terminal, dir } => { run(exec, *terminal, dir); false }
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
        Do::Pinned(id) => { crate::clipkeep::copy(*id); false }
        Do::Copy(t) => { let mut c = Command::new("wl-copy"); c.arg("--").arg(t); quiet(&mut c); crate::reap::bg(c.spawn()); false }
        Do::Cmd(argv) => { let mut c = Command::new(&argv[0]); c.args(&argv[1..]); quiet(&mut c); crate::reap::bg(c.spawn()); false }
        Do::Power(what) => { crate::power::act(what); false }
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
            '\\' => { if let Some(n) = chars.next() { cur.push(n); } }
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
    // (a terminal named alone: the word it needs before the program, else "alacritty sh -c …"
    // fails with "unrecognized subcommand")
    if v.len() == 1 {
        let name = std::path::Path::new(&v[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        v.extend(run_flag(&name).iter().map(|x| x.to_string()));
    }
    // (that terminal isn't installed, kitty when none was chosen: the first one that is. A button
    // that opens a terminal did nothing at all without it)
    if v.first().is_none_or(|c| !on_path(c)) {
        const KNOWN: &[&[&str]] = &[&["kitty", "-e"], &["foot"], &["alacritty", "-e"], &["ghostty", "-e"], &["wezterm", "start", "--"], &["konsole", "-e"],
            &["gnome-terminal", "--"], &["ptyxis", "--"], &["kgx", "-e"], &["xfce4-terminal", "-x"], &["xterm", "-e"]];
        if let Some(k) = KNOWN.iter().find(|k| on_path(k[0])) { v = k.iter().map(|x| x.to_string()).collect(); }
    }
    v
}

/// said when a button that opens a terminal found none to open: it did nothing at all
pub fn no_terminal() {
    crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "No terminal", "No terminal could be started. Pick yours in Settings → Menus & launcher → Search → Terminal"]).spawn());
}

/// what a terminal wants between its name and the program it runs (foot: nothing)
pub fn run_flag(terminal: &str) -> &'static [&'static str] {
    match terminal {
        "kitty" | "alacritty" | "ghostty" | "konsole" | "kgx" | "xterm" | "uxterm" | "urxvt" | "st" | "tilix" | "lxterminal" | "qterminal" | "sakura" | "rio" | "cosmic-term" | "deepin-terminal" | "terminology" => &["-e"],
        "wezterm" => &["start", "--"],
        "gnome-terminal" | "ptyxis" | "mate-terminal" => &["--"],
        "xfce4-terminal" | "terminator" => &["-x"],
        _ => &[],
    }
}

/// a program by that name can be run: a path to a file, or a name found on PATH
pub fn on_path(cmd: &str) -> bool {
    if cmd.contains('/') { return std::path::Path::new(cmd).is_file(); }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// a desktop file's text as it's meant: a backslash with s, n, t or r is a space, a line, a tab, a
/// return, and two are one (Wine's own entries are full of them, and started with the wrong words)
fn unescaped(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' { out.push(c); continue; }
        match chars.next() {
            Some('s') => out.push(' '), Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(x) => { out.push('\\'); out.push(x); }
        }
    }
    out
}

/// an app started on its own (not a child of the bar), in the folder its entry names (Path=): a game
/// that looks for its files there was started in the shell's own folder and didn't find them
fn run(exec: &str, terminal: bool, dir: &str) {
    let mut argv = exec_argv(exec);
    if argv.is_empty() { return; }
    if terminal { let mut t = terminal_argv(); t.append(&mut argv); argv = t; }
    let mut c = Command::new("setsid");
    let dir = dir.strip_prefix("~/").map_or_else(|| dir.to_string(), |d| format!("{}/{d}", std::env::var("HOME").unwrap_or_default()));
    if !dir.is_empty() && std::path::Path::new(&dir).is_dir() { c.current_dir(&dir); }
    crate::reap::bg(c.arg("-f").args(&argv).envs(crate::winlook::bedrock_cursor_env()).envs(picker_env())
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn());
}

/// Strata is the window apps open files in: GTK 3 apps only ask for it when told to (`monolith
/// start` tells the shell; switched on since, here)
pub fn picker_env() -> Option<(&'static str, &'static str)> {
    let dir = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| x.starts_with('/')).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    let names = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let t = names.split(':').filter(|d| !d.is_empty() && !d.contains('/')).map(|d| format!("{d}-portals.conf")).chain(["portals.conf".to_string()])
        .find_map(|f| std::fs::read_to_string(format!("{dir}/xdg-desktop-portal/{f}")).ok())?;
    let line = t.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| k.trim() == "org.freedesktop.impl.portal.FileChooser").last()?;
    (line.1.split(';').next()?.trim() == "strata").then_some(("GTK_USE_PORTAL", "1"))
}

/// an app's colour: the same for a name every time
pub fn tint(name: &str) -> tiny_skia::Color {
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
    /// the first row as drawn: `top` gliding (a fraction: part of a row scrolled away)
    pub top_f: f32,
    pub hover: Option<usize>,
}

/// a list's window: its panel, `dy` down as it comes in
pub fn sheet(p: &Painter, pm: &mut PixmapMut, dy: f32, s: f32) {
    let (wf, hf) = (pm.width() as f32, pm.height() as f32);
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(pm) {
        Painter::pill(pm, 0.0, dy, wf, hf - dy, 24.0 * s, p.colors.edge);
        Painter::pill(pm, s, dy + s, wf - 2.0 * s, hf - dy - 2.0 * s, 23.0 * s, p.colors.panel);
    }
    let (bx, by, bw, bh) = crate::joined::boxed(s, dy + s, wf - 2.0 * s, hf - dy - 2.0 * s, 23.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 23.0 * s, s, p.colors.accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 23.0 * s);
    crate::finish::lava(pm, bx, by, bw, bh, p.colors.accent, crate::draw::clock_s());
    crate::finish::waves(pm, bx, by, bw, bh, p.colors.accent, crate::draw::clock_s(), 0.8);
}

/// a list's search field at (x, y), `fw` wide (pixels), with how many match at its end
pub fn field(p: &mut Painter, pm: &mut PixmapMut, kind: Kind, query: &str, n: usize, (fx, fy, fw): (f32, f32, f32), s: f32) {
    let (text, dim) = (p.colors.text, p.colors.dim);
    Painter::pill(pm, fx, fy, fw, FIELD * s, 18.0 * s, p.colors.soft);
    let mid = fy + FIELD * s / 2.0;
    p.text(pm, "\u{e8b6}", fx + 14.0 * s, mid, 22.0 * s, dim, true);
    let tx = fx + 48.0 * s;
    // (the cursor before the hint while nothing's typed, after the text once something is)
    let hint = match kind { Kind::Apps => "Search your apps", Kind::Clipboard => "Search what you copied", Kind::Emoji => "Search emojis", Kind::Power => "Lock, log out, restart…", Kind::Keys => "Search your keybinds", Kind::Windows => "Go to a window" };
    // (what's typed arrives letter by letter and the cursor glides after it: typed.rs)
    let tid = crate::draw::mid("typed-list", kind as usize);
    let end = p.typed_in(pm, tid, query, tx, mid, 15.0 * s, fx + fw - 20.0 * s - tx, text, 0, false);
    let ha = crate::typed::hint(tid, query.is_empty());
    if ha > 0.01 { p.text(pm, hint, tx + 6.0 * s, mid, 15.0 * s, crate::typed::faded(dim, ha), false); }
    Painter::pill(pm, end + 2.0 * s * (1.0 - ha), mid - 10.0 * s, 2.0 * s, 20.0 * s, 1.0 * s, p.colors.accent);
    let count = format!("{n}");
    let cw = p.width(&count, 12.0 * s);
    p.text(pm, &count, fx + fw - cw - 16.0 * s, mid, 12.0 * s, dim, false);
}

/// the panel at `progress` (0..1, it fades and grows in); returns each row's box (logical) and index
pub fn paint(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (text, dim) = (p.colors.text, p.colors.dim);
    let ink = c(29, 26, 46, 255);   // (on the letter tiles' own colours)
    let wf = w as f32;
    let dy = (1.0 - progress) * 14.0 * s;
    sheet(p, &mut pm, dy, s);

    // the search field
    let (fx, fy, fw) = (pad() * s, dy + pad() * s, wf - 2.0 * pad() * s);
    field(p, &mut pm, v.kind, v.query, v.results.len(), (fx, fy, fw), s);

    // the results: on a layer cut to the list's room, shifted by the part of a row scrolled away
    // (it glides: a wheel notch moved a whole row at once before)
    let mut rows = Vec::new();
    let y0 = fy + FIELD * s + 8.0 * s;
    let room_h = ROWS as f32 * ROW * s;
    let top_i = v.top_f.max(0.0).floor() as usize;
    let frac = v.top_f.max(0.0) - top_i as f32;
    let Some(mut layer) = tiny_skia::Pixmap::new(w, h) else { return rows };
    let mut items = Vec::new();
    {
    let mut lm = layer.as_mut();
    let pm = &mut lm;
    for (k, &i) in v.results.iter().skip(top_i).take(ROWS + 1).enumerate() {
        let e = &v.apps[i];
        let ry = y0 + (k as f32 - frac) * ROW * s;
        let at = top_i + k;
        items.push(crate::rowsway::Item { key: crate::rowsway::entry("list", e), x: fx, y: ry, w: fw, h: ROW * s });
        if at == v.sel {}
        else if v.hover.is_some_and(|h| h == at) { Painter::pill(pm, fx, ry, fw, (ROW - 4.0) * s, 15.0 * s, p.colors.soft); }
        let rm = ry + (ROW - 4.0) * s / 2.0;
        // its glyph (an emoji, an icon on a tile), its app icon, else a tile with its first letter
        let isz = (34.0 * s).round() as u32;
        if let Some((g, k)) = &e.glyph {
            if *k == 1 { Painter::pill(pm, fx + 10.0 * s, rm - 17.0 * s, 34.0 * s, 34.0 * s, 12.0 * s, p.colors.soft); }
            if *k == 2 { p.emoji_at(pm, g, fx + 27.0 * s, rm, 24.0 * s, text); }
            else { p.text_k(pm, g, fx + 16.0 * s, rm, 20.0 * s, text, *k); }
        } else if let Some(ic) = icon_for(icons, e, isz) {
            crate::draw::blit_over(pm, &ic, (fx + 10.0 * s) as i32, (rm - 17.0 * s) as i32, None);
        } else {
            Painter::pill(pm, fx + 10.0 * s, rm - 17.0 * s, 34.0 * s, 34.0 * s, 12.0 * s, tint(&e.name));
            let letter: String = e.name.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
            let lw = p.width(&letter, 15.0 * s);
            p.text(pm, &letter, fx + 27.0 * s - lw / 2.0, rm, 15.0 * s, ink, false);
        }
        let room = fw - 70.0 * s;
        let (vy0, vy1) = (ry.max(y0), (ry + (ROW - 4.0) * s).min(y0 + room_h));
        let cut = |p: &mut Painter, t: &str, px: f32| { let mut t = t.to_string(); while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); } t };
        if e.sub.is_empty() {
            let n = cut(p, &e.name, 14.0 * s);
            p.text(pm, &n, fx + 56.0 * s, rm, 14.0 * s, text, false);
        } else {
            let n = cut(p, &e.name, 14.0 * s);
            p.text(pm, &n, fx + 56.0 * s, rm - 8.0 * s, 14.0 * s, text, false);
            let sb = cut(p, &e.sub, 12.0 * s);
            p.text(pm, &sb, fx + 56.0 * s, rm + 10.0 * s, 12.0 * s, dim, false);
        }
        // (only what shows can be pressed)
        if vy1 > vy0 + 4.0 * s { rows.push((fx / s, vy0 / s, fw / s, (vy1 - vy0) / s, at)); }
    }
    }
    if !v.results.is_empty() { chosen_in(&mut pm, (fx, y0, fw, room_h), ROW * s, (ROW - 4.0) * s, 15.0 * s, v.sel, v.top_f, p.colors.softer); }
    crate::rowsway::lay(&mut layer, &items, v.results.iter().filter_map(|i| v.apps.get(*i)).map(|e| crate::rowsway::entry("list", e)));
    crate::draw::blit_clip(&mut pm, &layer, 0.0, y0, w as f32, room_h);
    if v.results.is_empty() {
        p.text(&mut pm, "Nothing matches that", fx + 14.0 * s, y0 + 24.0 * s, 13.5 * s, dim, false);
    }

    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

/// an app's desktop file, by the name the dock knows it under: its file's name, or a window's app
/// id (appmatch.rs). Yours before the system's
pub fn desktop_file(id: &str) -> Option<(String, std::path::PathBuf)> { crate::appmatch::file(id).map(|f| (f.id, f.path)) }

/// a value of a desktop file's [Desktop Entry] group
pub fn entry_value(text: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') { inside = line == "[Desktop Entry]"; continue; }
        if !inside { continue; }
        if let Some((k, v)) = line.split_once('=') { if k.trim() == key { return Some(v.trim().to_string()).filter(|v| !v.is_empty()); } }
    }
    None
}

/// the icon an app's desktop file names, by its file's name or a window's app id ("Code" for
/// code-oss.desktop, a browser's web app, a game). None: no such file, or it names no icon
pub fn desktop_icon(id: &str) -> Option<String> { entry_value(&std::fs::read_to_string(desktop_file(id)?.1).ok()?, "Icon") }

/// an app's own actions, from its desktop file's "Desktop Action" groups (a browser's New Window
/// and New Private Window, a file manager's…): each one's name and its command
pub fn actions(file: &std::path::Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut order: Vec<String> = Vec::new();
    let mut found: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let mut group = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') { group = line.trim_matches(|c| c == '[' || c == ']').to_string(); if let Some(a) = group.strip_prefix("Desktop Action ") { found.push((a.trim().to_string(), None, None)); } continue; }
        let Some((k, v)) = line.split_once('=') else { continue };
        if group == "Desktop Entry" && k.trim() == "Actions" { order = v.split(';').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(); }
        if group.starts_with("Desktop Action ") {
            if let Some(f) = found.last_mut() { match k.trim() { "Name" => f.1 = Some(v.trim().to_string()), "Exec" => f.2 = Some(v.trim().to_string()), _ => {} } }
        }
    }
    // (in the order the file lists them; one it doesn't list isn't offered)
    order.iter().filter_map(|a| found.iter().find(|f| &f.0 == a).and_then(|f| Some((f.1.clone()?, f.2.clone()?)))).take(8).collect()
}

/// a command of a desktop file run (an app's action)
/// an app run from its desktop file's command (in a terminal when it asks for one)
pub fn run_entry(exec: &str, terminal: bool, dir: &str) { crate::sounds::play("launch"); run(exec, terminal, dir); }
pub fn run_exec(exec: &str) { crate::sounds::play("launch"); run(exec, false, ""); }

/// an app's name by its desktop file or window id, and whether there's one to start at all
pub fn app_name(id: &str) -> Option<String> { entry_value(&std::fs::read_to_string(desktop_file(id.trim_end_matches(".desktop"))?.1).ok()?, "Name") }
pub fn known(id: &str) -> bool { desktop_file(id.trim_end_matches(".desktop")).is_some() }
/// an app started by its desktop file's name (a pinned app), or by a window's app id (one pinned
/// from its open window, or not pinned at all); false when there's none
pub fn start(id: &str) -> bool {
    let all = apps();
    let own = id.trim_end_matches(".desktop");
    if let Some(e) = all.iter().find(|e| e.id.eq_ignore_ascii_case(own)) { launch(e); return true; }
    match desktop_file(own).and_then(|(stem, _)| all.iter().find(|e| e.id == stem)) { Some(e) => { launch(e); true } None => false }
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

// ── the app launcher as the shell's search page (hub/SearchPage.qml) ──
// The search field with its hints, the favourites (above, below, or a column beside), and the apps:
// a grid of icons while nothing's typed (Settings → Launcher → Grid), a list of rows once you type.
// `>` runs a command in your terminal, `:` finds emojis, `/` or `~` files, and sums are worked out.

/// a favourite's hit: its app's index plus this
pub const FAV_BASE: usize = 1_000_000;
/// a category tab's hit: CAT_BASE + which
pub const CAT_BASE: usize = 2_000_000;
const CATS_H: f32 = 44.0;
/// the category tabs (Search → Category tabs): a name and the desktop Categories that count
pub const CATS: &[(&str, &[&str])] = &[("All", &[]), ("Internet", &["Network", "WebBrowser", "Email", "Chat", "InstantMessaging"]), ("Games", &["Game"]),
    ("Media", &["AudioVideo", "Audio", "Video", "Graphics", "Photography"]), ("Office", &["Office"]), ("Development", &["Development"]), ("System", &["System", "Settings", "Utility"])];
/// the launcher's margin: 11, more as Roundness makes its window's corners cut in (the field and
/// the grid's corners stayed out on the curve)
fn lpad() -> f32 { crate::draw::pad_in(16.0, 2000.0, 2000.0, 11.0) }
const LFIELD: f32 = 45.0;
const LGAP: f32 = 9.0;
pub const LROW: f32 = 52.0;
pub const GRID_H: f32 = 92.0;
const FAV_CELL: f32 = 88.0;

#[derive(Clone, Debug)]
pub struct Lay {
    pub w: u32, pub h: u32, page_w: f32, page_h: f32,
    pub grid: bool, pub cols: usize, place: String, fav_cols: usize,
    /// the favourites, as indexes into the apps
    pub favs: Vec<usize>,
    /// the category tabs that have apps (their CATS index, the apps in it), and the one picked
    pub cats: Vec<(usize, Vec<usize>)>,
    pub cat: usize,
    /// the Riel look (riel.rs): a column of its own, `rows` of it at most, the ring beside it
    pub riel: bool, pub ring: bool, pub rows: usize,
}

impl Lay {
    pub fn new(apps: &[Entry]) -> Lay { Lay::of(&crate::prefs::load(), apps) }
    /// laid out as these settings say (a preview's aren't the ones saved)
    pub fn of(v: &serde_json::Value, apps: &[Entry]) -> Lay {
        let s = &v["search"];
        let n = |k: &str, d: f64| s[k].as_f64().unwrap_or(d);
        let page_w = n("width", 640.0).clamp(400.0, 1400.0) as f32;
        let rows = n("rows", 7.0).clamp(1.0, 30.0) as usize;
        let grid = s["grid"].as_bool() == Some(true);
        let cols = n("gridColumns", 6.0).clamp(3.0, 12.0) as usize;
        let place = s["favPlace"].as_str().filter(|p| ["top", "bottom", "left", "right"].contains(p)).unwrap_or("top").to_string();
        let side = place == "left" || place == "right";
        let fav_cols = (if side { n("favSideColumns", 2.0) } else { n("favColumns", 6.0) }).clamp(1.0, 12.0) as usize;
        let favs: Vec<usize> = if s["showFavorites"].as_bool() == Some(false) { Vec::new() } else {
            s["favorites"].as_array().into_iter().flatten().filter_map(|x| x.as_str())
                .filter_map(|id| apps.iter().position(|a| a.id == id || a.id == id.trim_end_matches(".desktop"))).collect()
        };
        let mut l = Lay { w: 0, h: 0, page_w, page_h: 0.0, grid, cols, place, fav_cols, favs, cats: if s["categories"].as_bool() == Some(true) && !crate::riel::on(v) { cat_tabs(apps) } else { Vec::new() }, cat: 0, riel: crate::riel::on(v), ring: crate::riel::ring_on(v), rows };
        if l.riel {
            l.grid = false;
            if l.ring { l.rows = rows.max(5); }
            (l.w, l.h) = crate::riel::size(page_w, l.rows, l.ring);
            return l;
        }
        let fav_block = l.fav_block();
        let list_h = if grid { (rows as f32 * GRID_H).min(apps.len().div_ceil(cols).max(1) as f32 * GRID_H) } else { rows.min(apps.len()).max(1) as f32 * LROW };
        let fixed = n("height", 0.0) as f32;
        l.page_h = if fixed > 0.0 { fixed } else if side { list_h.max(fav_block) } else { fav_block + list_h };
        l.w = (page_w + 2.0 * lpad()).round() as u32;
        l.h = (lpad() + LFIELD + LGAP + l.page_h + lpad()).round() as u32;
        l
    }
    /// on a screen `sh` high (in its own measure): as many rows as fit on it (the Riel look; the
    /// field is at its end, off the screen with too many)
    pub fn fit(&mut self, sh: u32) {
        while self.riel && self.rows > 1 && self.h + 48 > sh.max(300) { self.rows -= 1; self.h -= crate::riel::STEP as u32; }
    }
    fn side(&self) -> bool { self.place == "left" || self.place == "right" }
    fn side_w(&self) -> f32 { self.fav_cols as f32 * FAV_CELL }
    fn fav_block(&self) -> f32 { if self.favs.is_empty() { 0.0 } else { self.favs.len().div_ceil(self.fav_cols) as f32 * FAV_CELL - 4.0 + 12.0 } }
    /// the favourites' box and the apps' box, in the page (x, y, w, h)
    fn boxes(&self) -> ((f32, f32, f32, f32), (f32, f32, f32, f32)) {
        let (f, a) = self.boxes_all();
        // (the category tabs over the apps: their room taken from the top of the apps' box)
        if self.cats.len() > 1 { (f, (a.0, a.1 + CATS_H, a.2, (a.3 - CATS_H).max(LROW))) } else { (f, a) }
    }
    /// the category tabs' box (logical, in the page under the field)
    fn tabs_box(&self) -> (f32, f32, f32, f32) { let a = self.boxes_all().1; (a.0, a.1, a.2, CATS_H - 8.0) }
    /// the apps picked by the category tab, of `results` (nothing typed; All: all of them)
    pub fn in_cat(&self, results: &mut Vec<usize>) {
        // (the Riel look: your favourites first, in your order)
        if self.riel {
            let mut first: Vec<usize> = self.favs.iter().copied().filter(|i| results.contains(i)).collect();
            first.extend(results.iter().copied().filter(|i| !self.favs.contains(i)));
            *results = first;
            return;
        }
        if self.cat == 0 { return; }
        if let Some((_, list)) = self.cats.get(self.cat) { results.retain(|i| list.contains(i)); }
    }
    fn boxes_all(&self) -> ((f32, f32, f32, f32), (f32, f32, f32, f32)) {
        let (pw, ph) = (self.page_w, self.page_h);
        if self.favs.is_empty() { return ((0.0, 0.0, 0.0, 0.0), (0.0, 0.0, pw, ph)); }
        let (sw, fb) = (self.side_w(), self.fav_block());
        match self.place.as_str() {
            "left" => ((0.0, 0.0, sw, ph), (sw + 8.0, 0.0, pw - sw - 8.0, ph)),
            "right" => ((pw - sw, 0.0, sw, ph), (0.0, 0.0, pw - sw - 8.0, ph)),
            "bottom" => ((0.0, ph - fb, pw, fb), (0.0, 0.0, pw, ph - fb)),
            _ => ((0.0, 0.0, pw, fb), (0.0, fb, pw, ph - fb)),
        }
    }
    /// the favourites' box in the launcher (logical, as the hits) and how far they can scroll: a
    /// column beside the apps holds more than fits when there are many (they were cut off, and the
    /// wheel over them scrolled the apps)
    pub fn fav_room(&self) -> ((f32, f32, f32, f32), f32) {
        if self.riel { return ((0.0, 0.0, 0.0, 0.0), 0.0); }
        let fb = self.boxes().0;
        let rows = self.favs.len().div_ceil(self.fav_cols.max(1));
        let room = if self.side() { fb.3 } else { fb.3 - 12.0 };
        let more = if self.favs.is_empty() { 0.0 } else { (rows as f32 * FAV_CELL - 4.0 - room).max(0.0) };
        ((fb.0 + lpad(), fb.1 + lpad() + LFIELD + LGAP, fb.2, fb.3), more)
    }
    /// rows of the list that fit, and rows of the grid
    pub fn list_rows(&self) -> usize { if self.riel { return self.rows; } ((self.boxes().1 .3 / LROW).floor() as usize).max(1) }
    /// from one row of the list to the next
    pub fn step(&self) -> f32 { if self.riel { crate::riel::STEP } else { LROW } }
    pub fn grid_rows(&self) -> usize { ((self.boxes().1 .3 / GRID_H).floor() as usize).max(1) }
}

/// the category tabs with apps in them: (CATS index, the apps' indexes), All first
fn cat_tabs(apps: &[Entry]) -> Vec<(usize, Vec<usize>)> {
    let mut out = vec![(0, (0..apps.len()).collect::<Vec<_>>())];
    for (ci, (_, keys)) in CATS.iter().enumerate().skip(1) {
        let list: Vec<usize> = apps.iter().enumerate().filter(|(_, e)| e.cats.split(';').any(|c| keys.contains(&c.trim()))).map(|(i, _)| i).collect();
        if !list.is_empty() { out.push((ci, list)); }
    }
    out
}

/// the apps in their order (the ones you open most first, unless ranking is off), the hidden ones left out
pub fn rank_apps(apps: &mut Vec<Entry>) {
    let v = crate::prefs::load();
    let hidden: HashSet<String> = v["search"]["hidden"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(|s| s.trim_end_matches(".desktop").to_string())).collect();
    apps.retain(|a| !hidden.contains(&a.id));
    if v["search"]["ranking"].as_bool() == Some(false) { return; }
    let uses = |a: &Entry| v["launches"][a.id.replace('.', "_")].as_f64().unwrap_or(0.0) as i64;
    apps.sort_by(|a, b| uses(b).cmp(&uses(a)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// an app opened from the launcher: counted, for its place in the order
pub fn count_launch(e: &Entry) {
    if e.id.is_empty() || !matches!(e.act, Do::Run { .. }) { return; }
    let k = format!("launches.{}", e.id.replace('.', "_"));
    // (a whole number: Start read 5.0 as none at all (#470))
    let n = crate::settings::get(&k).as_f64().unwrap_or(0.0).max(0.0).round() as u64;
    crate::settings::write(&k, (n + 1).into());
}

/// what was typed: the matching apps (indexes into the first `base` of `apps`), or after them the
/// command, emojis, files or the sum's answer, added to `apps` for as long as they're shown
pub fn query_apps(apps: &mut Vec<Entry>, base: usize, emojis: &mut Option<Vec<Entry>>, q: &str) -> Vec<usize> {
    apps.truncate(base);
    let t = q.trim();
    let mk = |name: String, sub: String, g: &str, act: Do| Entry { cats: String::new(), id: String::new(), name, sub, keywords: String::new(), icon: String::new(), glyph: Some((crate::glyphs::icon(g).to_string(), 1)), act };
    if let Some(cmd) = t.strip_prefix('>') {
        let cmd = cmd.trim().to_string();
        let act = if cmd.is_empty() { Do::Nothing } else {
            let mut a = vec!["setsid".to_string(), "-f".into()];
            a.extend(terminal_argv());
            a.extend(["sh".into(), "-c".into(), "eval \"$1\"; exec \"${SHELL:-sh}\"".into(), "_".into(), cmd.clone()]);
            Do::Cmd(a)
        };
        apps.push(mk(if cmd.is_empty() { "Type a command".into() } else { cmd }, "Run in a terminal".into(), "terminal", act));
        return vec![base];
    }
    if let Some(e) = t.strip_prefix(':') {
        let list = emojis.get_or_insert_with(emoji);
        let e = e.trim().trim_end_matches(':');
        let hits: Vec<usize> = search(list, e).into_iter().take(60).collect();
        for i in hits { let mut x = list[i].clone(); x.sub = enter_says().into(); apps.push(x); }
        return (base..apps.len()).collect();
    }
    if t.starts_with('/') || t.starts_with('~') {
        let home = std::env::var("HOME").unwrap_or_default();
        let path = if let Some(r) = t.strip_prefix('~') { format!("{home}{r}") } else { t.to_string() };
        // (looked for on a thread, the list filled in when it's done: it read up to 250 folders a
        // letter right here, and a slow drive held the whole shell up (#472))
        let Some(found) = files_for(&path) else {
            apps.push(mk(crate::i18n::tr("Looking…").into(), path.replacen(&home, "~", 1), "progress_activity", Do::Nothing));
            return vec![base];
        };
        for f in found {
            let name = f.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            let sub = f.replacen(&home, "~", 1);
            let icon = if f.ends_with('/') { "folder" } else { "draft" };
            apps.push(mk(name, sub, icon, Do::Cmd(vec!["xdg-open".into(), f.trim_end_matches('/').to_string()])));
        }
        return (base..apps.len()).collect();
    }
    let mut out = Vec::new();
    if let Some(r) = calc(t) { apps.push(mk(r.clone(), "Copy the result".into(), "calculate", Do::Copy(r))); out.push(base); }
    out.extend(search(&apps[..base], t));
    out
}

/// the launcher's file search (#472): the path last asked for, what was found there (None: still
/// looking) and when; told to the shell by FILES_DONE once it's done
static FILES: std::sync::Mutex<Option<(String, Option<Vec<String>>, std::time::Instant)>> = std::sync::Mutex::new(None);
pub static FILES_DONE: std::sync::OnceLock<calloop::channel::Sender<()>> = std::sync::OnceLock::new();

/// whether what's typed is a file search
pub fn is_path(q: &str) -> bool { let t = q.trim(); t.starts_with('/') || t.starts_with('~') }

/// the files for `path`: found already (and not older than a few seconds), else a search started
/// for it on a thread and None meanwhile. One for a path no longer typed stops at its next folder
fn files_for(path: &str) -> Option<Vec<String>> {
    let mut f = FILES.lock().ok()?;
    if let Some((q, found, at)) = &*f {
        if q == path && (found.is_none() || at.elapsed() < std::time::Duration::from_secs(5)) { return found.clone(); }
    }
    *f = Some((path.to_string(), None, std::time::Instant::now()));
    let p = path.to_string();
    std::thread::spawn(move || {
        let wanted = || FILES.lock().is_ok_and(|f| f.as_ref().is_some_and(|(q, _, _)| *q == p));
        let found = find_files(&p, &wanted);
        let Ok(mut f) = FILES.lock() else { return };
        if f.as_ref().is_some_and(|(q, _, _)| *q == p) {
            *f = Some((p.clone(), Some(found), std::time::Instant::now()));
            drop(f);
            if let Some(tx) = FILES_DONE.get() { let _ = tx.send(()); }
        }
    });
    None
}

/// the files a path typed names: a folder's own (40 at most), else the ones whose names have its
/// last part in them, two folders deep. A file of exactly that path comes first: 40 others of
/// like names found before it left it out (#473)
fn find_files(path: &str, wanted: &dyn Fn() -> bool) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let p = std::path::Path::new(path);
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            // (hidden ones left out: they sorted first, "~/" was 40 dotfiles; "~/.co" finds them)
            let mut names: Vec<(String, bool)> = rd.flatten().map(|f| (f.file_name().to_string_lossy().to_string(), f.path().is_dir())).filter(|n| !n.0.starts_with('.')).collect();
            names.sort_by_key(|n| n.0.to_lowercase());
            for (n, d) in names.into_iter().take(40) { found.push(format!("{}/{n}{}", path.trim_end_matches('/'), if d { "/" } else { "" })); }
        }
    } else if let (Some(dir), Some(b)) = (p.parent(), p.file_name()) {
        if p.exists() { found.push(path.to_string()); }
        let b = b.to_string_lossy().to_lowercase();
        let mut stack = vec![(dir.to_path_buf(), 0)];
        // (looked for as you type: a few hundred folders at most, and not the kernel's own
        // (/proc, /sys, /dev); from / or /usr it read 800 folders a letter, the launcher stuck)
        let mut reads = 0;
        let dots = b.starts_with('.');
        while let Some((d, depth)) = stack.pop() {
            if reads >= 250 || !wanted() { break; }
            if ["/proc", "/sys", "/dev", "/run"].iter().any(|x| d == std::path::Path::new(x)) { continue; }
            reads += 1;
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                // (hidden ones only when that's what's typed: "~/.co" finds .config)
                if name.starts_with('.') && !dots { continue; }
                let is_dir = f.path().is_dir();
                let shown = format!("{}{}", f.path().display(), if is_dir { "/" } else { "" });
                if name.to_lowercase().contains(&b) && f.path() != p { found.push(shown); }
                if is_dir && depth < 2 { stack.push((f.path(), depth + 1)); }
                if found.len() >= 40 { break; }
            }
            if found.len() >= 40 { break; }
        }
    }
    found
}

/// the numbers of a sum with a dot for their decimals and nothing between the thousands: "1,234.5",
/// "1.234,5" and "1,234,567" are told by themselves; one comma before three digits is thousands in
/// English ("1,500": it was 1.5) and decimals anywhere else
fn plain_numbers(q: &str, english: bool) -> String {
    let mut out = String::new();
    let mut it = q.chars().peekable();
    while let Some(c) = it.next() {
        if !(c.is_ascii_digit() || c == '.' || c == ',') { out.push(c); continue; }
        let mut n = String::from(c);
        while let Some(d) = it.next_if(|d| d.is_ascii_digit() || *d == '.' || *d == ',') { n.push(d); }
        let (dots, commas) = (n.matches('.').count(), n.matches(',').count());
        let grouped = |sep: char| { let g: Vec<&str> = n.split(sep).collect(); (1..=3).contains(&g[0].len()) && !g[0].starts_with('0') && g[1..].iter().all(|x| x.len() == 3) };
        out.push_str(&match (dots, commas) {
            (0, 0) => n,
            (0, 1) if english && grouped(',') => n.replace(',', ""),
            (_, 1) if dots >= 1 && n.rfind(',') > n.rfind('.') => n.replace('.', "").replace(',', "."),
            (1, _) if commas >= 1 && n.rfind('.') > n.rfind(',') => n.replace(',', ""),
            (0, _) if commas > 1 && grouped(',') => n.replace(',', ""),
            (_, 0) if dots > 1 && grouped('.') => n.replace('.', ""),
            _ => n.replace(',', "."),
        });
    }
    out
}

/// a sum typed in the launcher ("12*4+2", "2^10", "15%4"), worked out; None when it isn't one
fn calc(q: &str) -> Option<String> {
    if q.is_empty() || !q.chars().all(|c| c.is_ascii_digit() || " +-*/().,%^".contains(c)) || !q.chars().any(|c| "+-*/%^".contains(c)) { return None; }
    let s: Vec<char> = plain_numbers(q, crate::i18n::lang() == "en").chars().filter(|c| !c.is_whitespace()).collect();
    fn expr(s: &[char], i: &mut usize) -> Option<f64> {
        let mut v = term(s, i)?;
        while *i < s.len() && (s[*i] == '+' || s[*i] == '-') { let o = s[*i]; *i += 1; let r = term(s, i)?; v = if o == '+' { v + r } else { v - r }; }
        Some(v)
    }
    fn term(s: &[char], i: &mut usize) -> Option<f64> {
        let mut v = power(s, i)?;
        while *i < s.len() && "*/%".contains(s[*i]) { let o = s[*i]; *i += 1; let r = power(s, i)?; v = match o { '*' => v * r, '/' => v / r, _ => v % r }; }
        Some(v)
    }
    fn power(s: &[char], i: &mut usize) -> Option<f64> {
        let b = unary(s, i)?;
        if *i < s.len() && s[*i] == '^' { *i += 1; let e = power(s, i)?; return Some(b.powf(e)); }
        Some(b)
    }
    fn unary(s: &[char], i: &mut usize) -> Option<f64> {
        // (a sign covers the power after it: -2^2 is -4, not 4)
        if *i < s.len() && s[*i] == '-' { *i += 1; return Some(-power(s, i)?); }
        if *i < s.len() && s[*i] == '+' { *i += 1; return power(s, i); }
        if *i < s.len() && s[*i] == '(' { *i += 1; let v = expr(s, i)?; if *i < s.len() && s[*i] == ')' { *i += 1; } return Some(v); }
        let st = *i;
        while *i < s.len() && (s[*i].is_ascii_digit() || s[*i] == '.') { *i += 1; }
        s[st..*i].iter().collect::<String>().parse().ok()
    }
    let mut i = 0;
    let v = expr(&s, &mut i)?;
    if i != s.len() || !v.is_finite() { return None; }
    // (to 12 significant digits, very small and very big ones as powers of ten: rounded to 10
    // places, 1/100000000000 came out 0 (#476). 0.1+0.2 is still 0.3)
    let r: f64 = format!("{v:.11e}").parse().unwrap_or(v);
    Some(if r == 0.0 { "0".into() } else if r.fract() == 0.0 && r.abs() < 1e15 { format!("{}", r as i64) } else if r.abs() < 1e-6 || r.abs() >= 1e15 { format!("{r:e}") } else { format!("{r}") })
}

pub struct AppsView<'a> {
    pub apps: &'a [Entry],
    pub results: &'a [usize],
    pub query: &'a str,
    pub sel: usize,
    /// the selection shown in the grid (once the arrows moved it)
    pub keyed: bool,
    pub top: usize,
    /// the first row as drawn: `top` gliding (a fraction: part of a row scrolled away)
    pub top_f: f32,
    pub hover: Option<usize>,
    pub lay: &'a Lay,
    /// the favourites scrolled down this far (logical px, gliding): a column beside the apps with
    /// more than fit
    pub fav_y: f32,
}

pub(crate) fn cut_to(p: &mut Painter, t: &str, px: f32, room: f32) -> String {
    let mut t = t.to_string();
    if p.width(&t, px) <= room { return t; }
    while t.chars().count() > 1 && p.width(&format!("{t}…"), px) > room { t.pop(); }
    format!("{}…", t.trim_end())
}

/// an entry's icon: the one you gave its app (appicons.rs), else its own
fn icon_for(icons: &mut crate::icons::Icons, e: &Entry, px: u32) -> Option<tiny_skia::Pixmap> {
    crate::appicons::of(&e.id).and_then(|n| icons.get(&n, px).cloned()).or_else(|| (!e.icon.is_empty()).then(|| icons.get(&e.icon, px).cloned()).flatten())
}

/// an app's icon, centred at (cx, cy), `px` across; a letter tile without one
pub fn app_icon(p: &mut Painter, icons: &mut crate::icons::Icons, pm: &mut PixmapMut, e: &Entry, cx: f32, cy: f32, px: f32, s: f32) {
    let isz = px.round() as u32;
    if let Some((g, 2)) = &e.glyph {
        let col = p.colors.text;
        p.emoji_at(pm, g, cx, cy, px * 0.9, col);
    } else if let Some((g, k)) = &e.glyph {
        let size = px * 0.8;
        let w = p.width_k(g, size, *k);
        let col = if *k == 1 { p.colors.accent } else { p.colors.text };
        p.text_k(pm, g, cx - w / 2.0, cy, size, col, *k);
    } else if let Some(ic) = icon_for(icons, e, isz) {
        crate::draw::blit_over(pm, &ic, (cx - px / 2.0).round() as i32, (cy - px / 2.0).round() as i32, None);
    } else {
        Painter::pill(pm, cx - px / 2.0, cy - px / 2.0, px, px, px * 0.3, tint(&e.name));
        let letter: String = e.name.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
        let lw = p.width(&letter, px * 0.45);
        p.text(pm, &letter, cx - lw / 2.0, cy, px * 0.45, c(29, 26, 46, 255), false);
    }
    let _ = s;
}

/// the light under the chosen row of a list in the box (x, y, w, h): its rows `step` apart, itself
/// `row` high; gliding from one to the next, cut to the list's room
#[allow(clippy::too_many_arguments)]
pub fn chosen_in(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), step: f32, row: f32, r: f32, sel: usize, top_f: f32, col: tiny_skia::Color) {
    let (at, a) = crate::rowsway::light(sel as f32 * step);
    let ry = at - top_f.max(0.0) * step;
    let col = { let mut c = col; c.set_alpha(c.alpha() * a.clamp(0.0, 1.0)); c };
    if ry + row <= 0.0 || ry >= h { return; }
    if ry >= 0.0 && ry + row <= h { Painter::pill(pm, x, y + ry, w, row, r, col); return; }
    let Some(mut l) = tiny_skia::Pixmap::new(w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32) else { return };
    Painter::pill(&mut l.as_mut(), 0.0, ry, w, row, r, col);
    crate::draw::blit_over(pm, &l, x.round() as i32, y.round() as i32, None);
}

/// the launcher; returns each thing's box (logical) and what it is (a result's place, or a favourite: FAV_BASE + its app)
pub fn paint_apps(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &AppsView) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (text, dim) = (p.colors.text, p.colors.dim);
    // (the shell's colours: the card with its outline, the field and a pointed-at tile in the
    // high container, the chosen row in the selected colour, icon boxes in the control colour)
    let hi = p.colors.m("surface_container_high", (40, 40, 46), 1.0);
    let sel_col = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let (wf, hf) = (w as f32, h as f32);
    let dy = (1.0 - progress) * 14.0 * s;
    let edge = { let (ow, oc) = crate::draw::outline(text, p.colors.accent); if ow > 0.0 { oc } else { p.colors.hair } };
    if !crate::joined::lay(&mut pm) { crate::cc::edged(&mut pm, 0.0, dy / s, wf / s, (hf - dy) / s, 16.0, s, p.colors.card(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, dy + s, wf - 2.0 * s, hf - dy - 2.0 * s, 15.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 15.0 * s, s, p.colors.accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 15.0 * s);
    crate::finish::lava(&mut pm, bx, by, bw, bh, p.colors.accent, crate::draw::clock_s());
    crate::finish::waves(&mut pm, bx, by, bw, bh, p.colors.accent, crate::draw::clock_s(), 0.8);
    let mut hits = Vec::new();

    // the search field, its hints while it's empty
    let (fx, fy, fw) = (lpad() * s, dy + lpad() * s, wf - 2.0 * lpad() * s);
    Painter::pill(&mut pm, fx, fy, fw, LFIELD * s, 12.0 * s, hi);
    let mid = fy + LFIELD * s / 2.0;
    // (in the menu's own measure: given in pixels it was scaled twice, and on a screen at 200 % it
    // lay past the field)
    crate::cc::glyph_f(p, &mut pm, "search", fx / s + 26.0, mid / s, 20.0, p.colors.accent, s, false);
    let tx = fx + 46.0 * s;
    let tid = crate::draw::mid("typed-launcher", 0);
    // (longer than the field: its end, after "…", so what's typed and the caret stay in it; it ran
    // out past the field and the launcher's edge)
    let end = p.typed_in(&mut pm, tid, v.query, tx, mid, 16.0 * s, fx + fw - 20.0 * s - tx, text, 0, false);
    let ha = crate::typed::hint(tid, v.query.is_empty());
    if ha > 0.01 { p.text(&mut pm, "Search apps   ·   > run   ·   : emoji   ·   / files", tx, mid, 16.0 * s, crate::typed::faded(dim, ha), false); }
    Painter::pill(&mut pm, end + 1.0 * s - 3.0 * s * ha, mid - 10.0 * s, 2.0 * s, 20.0 * s, 1.0 * s, p.colors.accent);

    let (px0, py0) = (lpad() * s, dy + (lpad() + LFIELD + LGAP) * s);
    let (fb, ab) = v.lay.boxes();
    let fav_ids: HashSet<usize> = v.lay.favs.iter().copied().collect();

    // the favourites, and the line between them and the apps
    if !v.lay.favs.is_empty() {
        let cw = fb.2 / v.lay.fav_cols as f32;
        // (on a layer cut to their room, moved up by how far they're scrolled)
        let room = if v.lay.side() { fb.3 } else { fb.3 - 12.0 };
        let (bx, by, bh) = (px0 + fb.0 * s, py0 + fb.1 * s, (room * s).max(1.0));
        let fy = v.fav_y.clamp(0.0, v.lay.fav_room().1);
        if let Some(mut layer) = tiny_skia::Pixmap::new((fb.2 * s).ceil().max(1.0) as u32, bh.ceil() as u32) {
            let mut lm = layer.as_mut();
            for (k, &ai) in v.lay.favs.iter().enumerate() {
                let (col, row) = (k % v.lay.fav_cols, k / v.lay.fav_cols);
                let (tx, ty) = (col as f32 * cw, row as f32 * FAV_CELL - fy);
                if ty * s > bh { break; }
                if (ty + 84.0) < 0.0 { continue; }
                let (x, y, tw) = (tx * s, ty * s, (cw - 4.0) * s);
                if v.hover == Some(FAV_BASE + ai) { Painter::pill(&mut lm, x, y, tw, 84.0 * s, 12.0 * s, hi); }
                let e = &v.apps[ai];
                app_icon(p, icons, &mut lm, e, x + tw / 2.0, y + 31.5 * s, 40.0 * s, s);
                let name = cut_to(p, &e.name, 11.5 * s, tw - 8.0 * s);
                let nw = p.width(&name, 11.5 * s);
                p.text(&mut lm, &name, x + (tw - nw) / 2.0, y + 66.0 * s, 11.5 * s, text, false);
                // (only what shows can be pressed)
                let (v0, v1) = (ty.max(0.0), (ty + 84.0).min(room));
                if v1 > v0 + 4.0 { hits.push((fb.0 + tx + lpad(), fb.1 + v0 + lpad() + LFIELD + LGAP, cw - 4.0, v1 - v0, FAV_BASE + ai)); }
            }
            crate::draw::blit_over(&mut pm, &layer, bx.round() as i32, by.round() as i32, None);
        }
        let line = p.colors.hair;
        let (lx, ly, lw, lh) = match v.lay.place.as_str() {
            "left" => (fb.0 + fb.2 - 4.0, fb.1, 1.0, fb.3),
            "right" => (fb.0 + 3.0, fb.1, 1.0, fb.3),
            "bottom" => (fb.0, fb.1 + 5.0, fb.2, 1.0),
            _ => (fb.0, fb.1 + fb.3 - 6.0, fb.2, 1.0),
        };
        // (wavy lines on: a gentle wave, as the sliders and progress lines)
        if crate::draw::look().wavy { crate::cc::wavy_divider(&mut pm, px0 + lx * s, py0 + ly * s, (if lh > lw { lh } else { lw }) * s, lh > lw, s, line); }
        else { Painter::pill(&mut pm, px0 + lx * s, py0 + ly * s, (lw * s).max(1.0), (lh * s).max(1.0), 0.0, line); }
    }

    // the category tabs (Search → Category tabs), over the apps
    if v.lay.cats.len() > 1 {
        let (tx, ty, tw, th) = v.lay.tabs_box();
        let n = v.lay.cats.len() as f32;
        let seg = tw / n;
        let typing = !v.query.trim().is_empty();
        Painter::pill(&mut pm, px0 + tx * s, py0 + ty * s, tw * s, th * s, 10.0 * s, hi);
        for (k, (ci, _)) in v.lay.cats.iter().enumerate() {
            let (x, on) = (tx + k as f32 * seg, k == v.lay.cat && !typing);
            if on { Painter::pill(&mut pm, px0 + (x + 3.0) * s, py0 + (ty + 3.0) * s, (seg - 6.0) * s, (th - 6.0) * s, 8.0 * s, sel_col); }
            else if v.hover == Some(CAT_BASE + k) { Painter::pill(&mut pm, px0 + (x + 3.0) * s, py0 + (ty + 3.0) * s, (seg - 6.0) * s, (th - 6.0) * s, 8.0 * s, control); }
            let name = cut_to(p, CATS[*ci].0, 12.0 * s, (seg - 10.0) * s);
            let nw = p.width(&name, 12.0 * s);
            p.text(&mut pm, &name, px0 + (x + seg / 2.0) * s - nw / 2.0, py0 + (ty + th / 2.0) * s, 12.0 * s, if typing { dim } else { text }, false);
            hits.push((x + lpad(), ty + lpad() + LFIELD + LGAP, seg, th, CAT_BASE + k));
        }
    }

    // the apps: a grid while nothing's typed (when it's on), else the list
    let (ax, ay, aw, ah) = (px0 + ab.0 * s, py0 + ab.1 * s, ab.2 * s, ab.3 * s);
    // (on a layer cut to the apps' room, shifted by the part of a row scrolled away: it glides)
    let top_i = v.top_f.max(0.0).floor() as usize;
    let frac = v.top_f.max(0.0) - top_i as f32;
    let Some(mut layer) = tiny_skia::Pixmap::new(aw.ceil().max(1.0) as u32, ah.ceil().max(1.0) as u32) else { return hits };
    let mut lm = layer.as_mut();
    // (what's in it, row by row: they go their ways when you type, rowsway.rs)
    let mut items: Vec<crate::rowsway::Item> = Vec::new();
    let as_grid = v.lay.grid && v.query.trim().is_empty();
    let kind = if as_grid { "tile" } else { "row" };
    if as_grid {
        let cols = v.lay.cols;
        let cw = aw / cols as f32;
        for (k, &i) in v.results.iter().enumerate().skip(top_i * cols) {
            let rk = k / cols - top_i;
            let (x, y) = ((k % cols) as f32 * cw, (rk as f32 - frac) * GRID_H * s);
            if y > ah { break; }
            if y + 88.0 * s < 0.0 { continue; }
            let tw = cw - 4.0 * s;
            items.push(crate::rowsway::Item { key: crate::rowsway::entry(kind, &v.apps[i]), x, y, w: tw, h: 88.0 * s });
            if v.hover == Some(k) { Painter::pill(&mut lm, x, y, tw, 88.0 * s, 12.0 * s, hi); }
            else if v.keyed && v.sel == k { Painter::pill(&mut lm, x, y, tw, 88.0 * s, 12.0 * s, sel_col); }
            let e = &v.apps[i];
            app_icon(p, icons, &mut lm, e, x + tw / 2.0, y + 33.5 * s, 40.0 * s, s);
            let name = cut_to(p, &e.name, 11.5 * s, tw - 8.0 * s);
            let nw = p.width(&name, 11.5 * s);
            p.text(&mut lm, &name, x + (tw - nw) / 2.0, y + 68.0 * s, 11.5 * s, text, false);
            // (only what shows can be pressed)
            let (vy0, vy1) = (y.max(0.0), (y + 88.0 * s).min(ah));
            if vy1 > vy0 + 4.0 * s { hits.push(((ax + x) / s, (ay + vy0 - dy) / s, tw / s, (vy1 - vy0) / s, k)); }
        }
    } else {
        let rows = v.lay.list_rows() + 1;
        for (k, &i) in v.results.iter().enumerate().skip(top_i).take(rows) {
            let e = &v.apps[i];
            let ry = (k as f32 - top_i as f32 - frac) * LROW * s;
            if ry > ah { break; }
            items.push(crate::rowsway::Item { key: crate::rowsway::entry(kind, e), x: 0.0, y: ry, w: aw, h: LROW * s });
            if v.hover == Some(k) && k != v.sel { Painter::pill(&mut lm, 0.0, ry, aw, LROW * s, 14.0 * s, hi); }
            let rm = ry + LROW * s / 2.0;
            Painter::pill(&mut lm, 8.0 * s, rm - 18.0 * s, 36.0 * s, 36.0 * s, 10.0 * s, control);
            app_icon(p, icons, &mut lm, e, 26.0 * s, rm, if e.glyph.is_some() { 26.0 * s } else { 24.0 * s }, s);
            let tx = 56.0 * s;
            let room = aw - 56.0 * s - 38.0 * s;
            let name = cut_to(p, &e.name, 14.0 * s, room);
            if e.sub.is_empty() { p.text(&mut lm, &name, tx, rm, 14.0 * s, text, false); }
            else {
                p.text(&mut lm, &name, tx, rm - 8.0 * s, 14.0 * s, text, false);
                let sb = cut_to(p, &e.sub, 12.0 * s, room + 24.0 * s);
                p.text(&mut lm, &sb, tx, rm + 10.0 * s, 12.0 * s, dim, false);
            }
            if i < v.apps.len() && fav_ids.contains(&i) { crate::cc::glyph_f(p, &mut lm, "star", (aw - 22.0 * s) / s, rm / s, 16.0, p.colors.accent, s, true); }
            let (vy0, vy1) = (ry.max(0.0), (ry + LROW * s).min(ah));
            if vy1 > vy0 + 4.0 * s { hits.push((ax / s, (ay + vy0 - dy) / s, aw / s, (vy1 - vy0) / s, k)); }
        }
        if v.results.is_empty() {
            items.push(crate::rowsway::Item { key: 1, x: 0.0, y: 0.0, w: aw, h: LROW * s });
            p.text(&mut lm, "Nothing matches that", 14.0 * s, 26.0 * s, 13.5 * s, dim, false);
        }
    }
    if !as_grid && !v.results.is_empty() { chosen_in(&mut pm, (ax, ay, aw, ah), LROW * s, LROW * s, 14.0 * s, v.sel, v.top_f, sel_col); }
    crate::rowsway::lay(&mut layer, &items, v.results.iter().filter_map(|i| v.apps.get(*i)).map(|e| crate::rowsway::entry(kind, e)));
    crate::draw::blit_over(&mut pm, &layer, ax.round() as i32, ay.round() as i32, None);

    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

#[cfg(test)]
mod calc_test {
    use super::calc;
    #[test]
    fn sums_come_out_right() {
        assert_eq!(calc("2+2*3").as_deref(), Some("8"));
        assert_eq!(calc("2^10").as_deref(), Some("1024"));
        assert_eq!(calc("-2^2").as_deref(), Some("-4"));
        assert_eq!(calc("2^-1").as_deref(), Some("0.5"));
        assert_eq!(calc("(1+2)*-3").as_deref(), Some("-9"));
        // (12 significant digits; tiny and huge ones as powers of ten)
        assert_eq!(calc("1/3").as_deref(), Some("0.333333333333"));
        assert_eq!(calc("0.000001/4").as_deref(), Some("2.5e-7"));
        assert_eq!(calc("1,5*2").as_deref(), Some("3"));
        for (q, en, is) in [("1,500*2", true, "1500*2"), ("1,500*2", false, "1.500*2"), ("0,500", true, "0.500"), ("1,234,567+1", false, "1234567+1"), ("1.234.567", true, "1234567"),
            ("1,234.5", false, "1234.5"), ("1.234,5", true, "1234.5"), ("12,34", true, "12.34"), ("1500", true, "1500"), ("1.500", true, "1.500"), ("2.5*(1,000-3)", true, "2.5*(1000-3)")] {
            assert_eq!(super::plain_numbers(q, en), is, "{q}");
        }
        assert_eq!(calc("10^300").as_deref(), Some("1e300"));
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("5-"), None);
        assert_eq!(calc("hello"), None);
        assert_eq!(calc("42"), None);
    }
}

#[cfg(test)]
mod terminal_tests {
    /// an entry's folder, and its backslashes, as the format has them
    #[test]
    fn a_folder_and_backslashes() {
        let e = super::parse_in("[Desktop Entry]\nType=Application\nName=G\nPath=/opt/my\\sgame\nExec=env WINEPREFIX=\"/h/a b\" wine C:\\\\\\\\Start\\\\ Menu\\\\\\\\G.lnk %U\n", &[]).unwrap();
        let super::Do::Run { exec, dir, .. } = e.act else { panic!() };
        assert_eq!(dir, "/opt/my game");
        assert_eq!(super::exec_argv(&exec), ["env", "WINEPREFIX=/h/a b", "wine", "C:\\Start Menu\\G.lnk"]);
        let e = super::parse_in("[Desktop Entry]\nType=Application\nName=G\nExec=sh -c \"echo \\\\\"a b\\\\\" \\$X\"\n", &[]).unwrap();
        let super::Do::Run { exec, .. } = e.act else { panic!() };
        assert_eq!(super::exec_argv(&exec), ["sh", "-c", "echo \"a b\" $X"]);
    }
    #[test]
    fn a_terminal_named_alone_gets_its_flag() {
        assert_eq!(super::run_flag("alacritty"), ["-e"]);
        assert_eq!(super::run_flag("wezterm"), ["start", "--"]);
        assert!(super::run_flag("foot").is_empty());
    }
}
