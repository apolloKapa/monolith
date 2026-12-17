//! The keys: every command a key does, its keys at first, and the ones set in Settings
//! (settings.json "keys": a command's name, then its keys as "Ctrl+Shift+Z", several with ", ").

use std::collections::BTreeMap;

use egui::{Key, Modifiers};

/// (name, what it does, its keys at first)
pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("open", "Open", "Enter"),
    ("look", "Quick look", "Space"),
    ("properties", "Properties", "Alt+Enter"),
    ("rename", "Rename", "F2"),
    ("trash", "Move to the trash", "Delete"),
    ("delete", "Delete for good", "Shift+Delete"),
    ("copy", "Copy", "Ctrl+C"),
    ("cut", "Cut", "Ctrl+X"),
    ("paste", "Paste", "Ctrl+V"),
    ("duplicate", "Duplicate", "Ctrl+D"),
    ("link", "Make a link", "Ctrl+M"),
    ("copy_path", "Copy the path", "Ctrl+Shift+C"),
    ("collect", "Put in the collection, or take out", "Ctrl+G"),
    ("undo", "Undo", "Ctrl+Z"),
    ("redo", "Redo", "Ctrl+Shift+Z, Ctrl+Y"),
    ("select_all", "Select everything", "Ctrl+A"),
    ("select_pattern", "Select by pattern", "Ctrl+S"),
    ("invert", "Invert the selection", "Ctrl+Shift+I"),
    ("new_folder", "New folder", "Ctrl+Shift+N"),
    ("new_window", "New window", "Ctrl+N"),
    ("new_tab", "New tab", "Ctrl+T"),
    ("close_tab", "Close the tab", "Ctrl+W"),
    ("reopen_tab", "Open the closed tab again", "Ctrl+Shift+T"),
    ("find_tab", "Find a tab", "Ctrl+Shift+A"),
    ("next_tab", "Next tab", "Ctrl+Tab, Ctrl+PageDown"),
    ("prev_tab", "Tab before", "Ctrl+Shift+Tab, Ctrl+PageUp"),
    ("other_pane", "The other folder (side by side)", "Tab"),
    ("split", "Two folders side by side", "F3"),
    ("copy_over", "Copy to the other side (side by side)", "Shift+F5"),
    ("move_over", "Move to the other side (side by side)", "Shift+F6"),
    ("terminal", "Terminal here", "F4"),
    ("reload", "Read again", "F5, Ctrl+R"),
    ("sidebar", "Side bar on or off", "F9"),
    ("details", "Details panel on or off", "F11"),
    ("settings", "Settings", "Ctrl+Comma"),
    ("hidden", "Hidden files on or off", "Ctrl+H"),
    ("location", "Type a path", "Ctrl+L"),
    ("find", "Search", "Ctrl+F, Slash"),
    ("icons", "Show as icons", "Ctrl+1"),
    ("list", "Show as a list", "Ctrl+2"),
    ("compact", "Show compact", "Ctrl+3"),
    ("zoom_in", "Bigger", "Ctrl+Plus, Ctrl+Equals"),
    ("zoom_out", "Smaller", "Ctrl+Minus"),
    ("back", "Back", "Alt+ArrowLeft"),
    ("forward", "Forward", "Alt+ArrowRight"),
    ("up", "Up a folder", "Alt+ArrowUp, Backspace"),
    ("home", "Home", "Alt+Home"),
    ("quit", "Close the window", "Ctrl+Q"),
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
    combos(set, name).first().map(text_of).unwrap_or_default()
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
