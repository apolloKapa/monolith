//! The keys: every command a key does, its keys at first, and the ones set in Settings
//! (settings.json "keys": a command's name, then its keys as "Ctrl+Shift+Z", several with ", ").

use std::collections::BTreeMap;

use egui::{Key, Modifiers};

/// (name, what it does, its keys at first)
pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("open", words!("Open"), "Enter"),
    ("look", words!("Quick look"), "Space"),
    ("properties", words!("Properties"), "Alt+Enter"),
    ("rename", words!("Rename"), "F2"),
    ("trash", words!("Move to the trash"), "Delete"),
    ("delete", words!("Delete for good"), "Shift+Delete"),
    ("copy", words!("Copy"), "Ctrl+C"),
    ("cut", words!("Cut"), "Ctrl+X"),
    ("paste", words!("Paste"), "Ctrl+V"),
    ("duplicate", words!("Duplicate"), "Ctrl+D"),
    ("link", words!("Make a link"), "Ctrl+M"),
    ("copy_path", words!("Copy the path"), "Ctrl+Shift+C"),
    ("collect", words!("Put in the collection, or take out"), "Ctrl+G"),
    ("undo", words!("Undo"), "Ctrl+Z"),
    ("redo", words!("Redo"), "Ctrl+Shift+Z, Ctrl+Y"),
    ("select_all", words!("Select everything"), "Ctrl+A"),
    ("select_pattern", words!("Select by pattern"), "Ctrl+S"),
    ("invert", words!("Invert the selection"), "Ctrl+Shift+I"),
    ("new_folder", words!("New folder"), "Ctrl+Shift+N"),
    ("new_window", words!("New window"), "Ctrl+N"),
    ("new_tab", words!("New tab"), "Ctrl+T"),
    ("close_tab", words!("Close the tab"), "Ctrl+W"),
    ("reopen_tab", words!("Open the closed tab again"), "Ctrl+Shift+T"),
    ("find_tab", words!("Find a tab"), "Ctrl+Shift+A"),
    ("next_tab", words!("Next tab"), "Ctrl+Tab, Ctrl+PageDown"),
    ("prev_tab", words!("Tab before"), "Ctrl+Shift+Tab, Ctrl+PageUp"),
    ("other_pane", words!("The other folder (side by side)"), "Tab"),
    ("split", words!("Two folders side by side"), "F3"),
    ("copy_over", words!("Copy to the other side (side by side)"), "Shift+F5"),
    ("move_over", words!("Move to the other side (side by side)"), "Shift+F6"),
    ("terminal", words!("Terminal here"), "F4"),
    ("reload", words!("Read again"), "F5, Ctrl+R"),
    ("sidebar", words!("Side bar on or off"), "F9"),
    ("details", words!("Details panel on or off"), "F11"),
    ("settings", words!("Settings"), "Ctrl+Comma"),
    ("hidden", words!("Hidden files on or off"), "Ctrl+H"),
    ("location", words!("Type a path"), "Ctrl+L"),
    ("find", words!("Search"), "Ctrl+F, Slash"),
    ("icons", words!("Show as icons"), "Ctrl+1"),
    ("list", words!("Show as a list"), "Ctrl+2"),
    ("compact", words!("Show compact"), "Ctrl+3"),
    ("zoom_in", words!("Bigger"), "Ctrl+Plus, Ctrl+Equals"),
    ("zoom_out", words!("Smaller"), "Ctrl+Minus"),
    ("back", words!("Back"), "Alt+ArrowLeft"),
    ("forward", words!("Forward"), "Alt+ArrowRight"),
    ("up", words!("Up a folder"), "Alt+ArrowUp, Backspace"),
    ("home", words!("Home"), "Alt+Home"),
    ("quit", words!("Close the window"), "Ctrl+Q"),
];

pub type Combo = (Modifiers, Key);

/// "Ctrl+Shift+Z" → its modifiers and key
pub fn parse(text: &str) -> Option<Combo> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" | "cmd" => m.command = true,
            "shift" => m.shift = true,
            "alt" => m.alt = true,
            _ => key = Some(Key::from_name(part).or_else(|| Key::from_name(&part.to_uppercase()))?),
        }
    }
    // (Ctrl is egui's "command" here: a key press has both, so asking for "command" alone matches)
    Some((m, key?))
}

pub fn text_of((m, k): &Combo) -> String {
    let mut out = String::new();
    if m.command || m.ctrl {
        out.push_str("Ctrl+");
    }
    if m.shift {
        out.push_str("Shift+");
    }
    if m.alt {
        out.push_str("Alt+");
    }
    out.push_str(k.name());
    out
}

/// the keys with a name of their own on keyboards of other languages ("Supr", "Entf"); the
/// catalogues have them as "key …", so that Home the key isn't Home the folder
const NAMED: &[(&str, &str)] = &[
    ("Shift", words!("key Shift")),
    ("Space", words!("key Space")),
    ("Enter", words!("key Enter")),
    ("Delete", words!("key Delete")),
    ("Insert", words!("key Insert")),
    ("Backspace", words!("key Backspace")),
    ("Escape", words!("key Escape")),
    ("Home", words!("key Home")),
    ("End", words!("key End")),
    ("PageUp", words!("key PageUp")),
    ("PageDown", words!("key PageDown")),
    ("Comma", words!("key Comma")),
    ("Period", words!("key Period")),
];

/// keys as shown: "Shift+Delete" → "Mayús+Supr" where that is what they are called (what is
/// kept in the settings, and read back, stays in English)
pub fn said(text: &str) -> String {
    let name = |k: &str| -> String {
        let Some((_, key)) = NAMED.iter().find(|n| n.0 == k) else { return k.to_string() };
        let t = crate::i18n::tr(key);
        t.strip_prefix("key ").unwrap_or(t).to_string()
    };
    text.split(", ").map(|c| c.split('+').map(name).collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join(", ")
}

/// a command's keys as text: the ones set, else the first ones
pub fn keys_text(set: &BTreeMap<String, String>, name: &str) -> String {
    set.get(name).cloned().unwrap_or_else(|| COMMANDS.iter().find(|c| c.0 == name).map(|c| c.2.to_string()).unwrap_or_default())
}

/// the keys set for a command that can't be read (a mistake in the settings file): they do
/// nothing, and are said (#310)
pub fn unreadable(set: &BTreeMap<String, String>, name: &str) -> Vec<String> {
    keys_text(set, name).split(',').map(str::trim).filter(|t| !t.is_empty() && parse(t).is_none()).map(String::from).collect()
}

pub fn combos(set: &BTreeMap<String, String>, name: &str) -> Vec<Combo> {
    keys_text(set, name).split(',').filter_map(parse).collect()
}

/// the shortcut to show beside a command in a menu (its first keys)
pub fn hint(set: &BTreeMap<String, String>, name: &str) -> String {
    combos(set, name).first().map(|c| said(&text_of(c))).unwrap_or_default()
}

/// every (keys, command), the ones with the most modifiers first: egui lets Ctrl+Z through to a
/// Ctrl+Shift+Z key press, so the fuller one has to be asked first
pub fn table(set: &BTreeMap<String, String>) -> Vec<(Combo, &'static str)> {
    let mut v: Vec<(Combo, &'static str)> = COMMANDS.iter().flat_map(|(name, _, _)| combos(set, name).into_iter().map(move |c| (c, *name))).collect();
    v.sort_by_key(|((m, _), _)| std::cmp::Reverse(m.command as u8 + m.shift as u8 + m.alt as u8));
    v
}

/// the commands that share keys with another (Settings says so)
pub fn clashes(set: &BTreeMap<String, String>) -> Vec<(String, &'static str, &'static str)> {
    let mut seen: Vec<(String, &'static str)> = Vec::new();
    let mut out = Vec::new();
    for (name, _, _) in COMMANDS {
        for c in combos(set, name) {
            let t = text_of(&c);
            if let Some((_, other)) = seen.iter().find(|(s, _)| *s == t) {
                out.push((t.clone(), *other, *name));
            }
            seen.push((t, name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_written() {
        for (name, _, keys) in COMMANDS {
            for k in keys.split(',') {
                let c = parse(k).unwrap_or_else(|| panic!("{name}: {k}"));
                assert_eq!(parse(&text_of(&c)), Some(c), "{k}");
            }
        }
        // (shown with their names here, in English in the tests; an unknown one stays as it is)
        assert_eq!(said("Ctrl+Shift+Z, Shift+Delete, F2"), "Ctrl+Shift+Z, Shift+Delete, F2");
        assert_eq!(said(""), "");
        assert!(clashes(&BTreeMap::new()).is_empty(), "{:?}", clashes(&BTreeMap::new()));
        let mut set = BTreeMap::new();
        set.insert("redo".to_string(), "Ctrl+Z".to_string());
        assert_eq!(clashes(&set).len(), 1);
        let t = table(&BTreeMap::new());
        let at = |n: &str| t.iter().position(|(_, x)| *x == n).unwrap();
        assert!(at("redo") < at("undo"), "Ctrl+Shift+Z is asked before Ctrl+Z");
        // (keys that can't be read are said (#310))
        set.insert("undo".to_string(), "Ctrl+Banana, Ctrl+U".to_string());
        assert_eq!(unreadable(&set, "undo"), ["Ctrl+Banana"]);
        assert!(unreadable(&set, "redo").is_empty());
    }
}
