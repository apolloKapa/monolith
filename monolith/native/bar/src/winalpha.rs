//! Settings → Windows → Window opacity (#29): how see-through app windows are, the focused one
//! and the others, put into the desktop's own config (each draws its windows itself):
//! niri: two window rules of Monolith's (niri_conf.py opacity); Hyprland: decoration's
//! active_opacity and inactive_opacity; mango: focused_opacity and unfocused_opacity; DriftWM:
//! [decorations] opacity_focused and opacity; sway: `opacity` on every window (sway has no
//! unfocused one). Written when the values or the desktop change, never while both were never set.

use serde_json::Value;
use std::sync::Mutex;

/// (focused, unfocused), 0.1..1; None while neither was ever set
pub fn wanted() -> Option<(f64, f64)> {
    let w = &crate::settings::current()["windows"];
    if w["opacity"].is_null() && w["opacityUnfocused"].is_null() { return None; }
    let get = |k: &str| w[k].as_f64().unwrap_or(1.0).clamp(0.1, 1.0);
    Some((get("opacity"), get("opacityUnfocused")))
}

/// the desktop being run (what the values are written for)
pub fn desktop() -> &'static str {
    if crate::hypr::here() { "hyprland" } else if crate::mango::here() { "mango" } else if crate::drift::here() { "driftwm" } else if crate::umbriel::here() { "umbriel" } else if crate::sway::here() { "sway" } else { "niri" }
}

/// Called with every refresh: written (on a thread of its own) when something changed
pub fn sync() {
    static DONE: Mutex<Option<(&'static str, i64, i64)>> = Mutex::new(None);
    let Some((f, u)) = wanted() else { return };
    let now = (desktop(), (f * 100.0).round() as i64, (u * 100.0).round() as i64);
    {
        let mut g = DONE.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref() == Some(&now) { return; }
        *g = Some(now);
    }
    std::thread::spawn(move || apply(now.0, f, u));
}

fn num(x: f64) -> String { let t = format!("{x:.2}"); t.trim_end_matches('0').trim_end_matches('.').to_string() }

fn apply(desk: &str, f: f64, u: f64) {
    match desk {
        "hyprland" => {
            let _ = crate::prefs::hypr_set_opts(&[("decoration:active_opacity", num(f)), ("decoration:inactive_opacity", num(u))]);
        }
        "mango" => { let _ = crate::prefs::mango_set(&[("focused_opacity", num(f)), ("unfocused_opacity", num(u))]); }
        "driftwm" => { let _ = crate::prefs::drift_set(&[("decorations.opacity_focused", Value::from(f)), ("decorations.opacity", Value::from(u))]); }
        "umbriel" => { let _ = crate::prefs::umbriel_set(&[("monolith.opacity.focused", Value::from(f)), ("monolith.opacity.unfocused", Value::from(u))]); }
        "sway" => { let _ = crate::prefs::sway_opacity(f); }
        _ => {
            let Some(dir) = crate::makepal::shell_dir() else { return };
            let _ = std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).args(["opacity", &crate::prefs::niri_dir(), &num(f), &num(u)])
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}
