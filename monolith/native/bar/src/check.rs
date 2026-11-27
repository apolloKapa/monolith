//! Whether your Monolith settings are ones this shell draws as the Quickshell shell does
//! (`monolith-bar check`): Desktop mode, the styles and widget faces it has, the mini bars where it
//! puts them. What it doesn't have yet is listed, so nobody is moved to a shell that looks wrong.

use serde_json::Value;

/// the widget faces drawn here, per kind ("" is the kind's own face)
fn face_ok(kind: &str, face: &str, lock: bool) -> bool {
    match (kind, face) {
        ("clock", "stretched" | "lumen") => true,
        ("greeting", "" | "text") | ("user", "" | "default") | ("wellbeing", "" | "card") => !lock || kind == "greeting",
        ("media", "round" | "controls" | "simpleLyrics" | "lyrics") => !lock,
        ("usage", "" | "rings") | ("weather", "full") => lock,
        _ => false,
    }
}

/// what this shell doesn't do as your settings ask, in words (empty: all of it)
pub fn issues(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if v["desktop"]["enabled"].as_bool() != Some(true) {
        out.push("it draws Desktop mode's taskbar only: your bar (Settings → Bar) isn't there yet".into());
    } else {
        if v["desktop"]["edge"].as_str().is_some_and(|e| e != "dock" && e != "bottom") { out.push(format!("the taskbar at the {} edge (only at the bottom so far)", v["desktop"]["edge"].as_str().unwrap_or(""))); }
        if v["desktop"]["appsAt"].as_str() == Some("start") { out.push("the taskbar's apps at its start (only in the middle so far)".into()); }
    }
    let style = v["theme"]["style"].as_str().unwrap_or("");
    if !["", "fjord", "material"].contains(&style) { out.push(format!("the {style} style (it restyles the whole shell; not here yet)")); }
    // the mini bars: the workspaces top left, the weather and clock top right, media at the top
    let want: [(&str, &[&str]); 3] = [("top-left", &["workspaces"]), ("top-right", &["weather", "clock"]), ("top", &["media", "visualizer"])];
    for m in v["bar"]["minis"].as_array().into_iter().flatten() {
        let place = m["place"].as_str().unwrap_or("");
        let mods: Vec<&str> = m["modules"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
        match want.iter().find(|(p, _)| *p == place) {
            Some((_, w)) if mods.iter().all(|x| w.contains(x)) => {}
            Some(_) => out.push(format!("the mini bar at the {place} with {} (it has {} there)", mods.join(", "), want.iter().find(|(p, _)| *p == place).map(|x| x.1.join(", ")).unwrap_or_default())),
            None => out.push(format!("a mini bar at the {place} (only top left, top right and top so far)")),
        }
    }
    for (list, lock) in [(&v["widgets"]["items"], false), (&v["lock"]["items"], true)] {
        for i in list.as_array().into_iter().flatten() {
            let (kind, face) = (i["type"].as_str().unwrap_or(""), i["face"].as_str().unwrap_or(""));
            if !face_ok(kind, face, lock) {
                out.push(format!("the {kind} widget{} {}", if face.is_empty() { String::new() } else { format!(" ({face})") }, if lock { "on the lock screen" } else { "on the desktop" }));
            }
        }
    }
    if v["dock"]["enabled"].as_bool() == Some(true) && v["desktop"]["enabled"].as_bool() != Some(true) { out.push("the dock (not here yet)".into()); }
    out
}

/// `monolith-bar check [--json]`: the list, and the exit code (0: all of it, 1: not yet)
pub fn run(json: bool) -> i32 {
    let v: Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let list = issues(&v);
    if json { println!("{}", serde_json::json!({ "ok": list.is_empty(), "issues": list })); }
    else if list.is_empty() { println!("Your Monolith settings all work in the native shell."); }
    else { println!("Not in the native shell yet:"); for l in &list { println!("  - {l}"); } }
    if list.is_empty() { 0 } else { 1 }
}
