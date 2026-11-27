//! The shell's part of niri's config, as the Quickshell shell's core/NiriShell.qml and AltTab.qml
//! keep it: ~/.config/niri/config/monolith-shell.kdl (included from config.kdl, once) with the
//! blur's strength and Desktop mode's rules (windows open floating, each app at its size, Qt apps'
//! Adwaita title bars when that plugin is there); and Alt+Tab's highlight in the shell's colours.

use std::process::{Command, Stdio};

use serde_json::Value;

fn niri_dir() -> String { format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))) }

fn regex_escape(t: &str) -> String { t.chars().map(|c| if ".*+?^${}()|[]\\".contains(c) { format!("\\{c}") } else { c.to_string() }).collect() }

fn qt_adwaita() -> bool {
    Command::new("sh").args(["-c", "ls /usr/lib*/qt6/plugins/wayland-decoration-client/ /usr/lib/*/qt6/plugins/wayland-decoration-client/ 2>/dev/null | grep -qi adwaita"])
        .status().is_ok_and(|s| s.success())
}

/// what monolith-shell.kdl should say
pub fn text(v: &Value) -> String {
    let passes = v["theme"]["blurStrength"].as_f64().unwrap_or(3.0);
    let mut t = format!("// Written by Monolith from its settings (Theme → Effects). Changes here are replaced.\nblur {{\n    passes {}\n    offset {:.1}\n}}\n", passes, 1.0 + passes * 0.6);
    let experimental = v["experimental"]["enabled"].as_bool().unwrap_or(v["desktop"]["enabled"].as_bool() == Some(true));
    let on = experimental && v["desktop"]["enabled"].as_bool() == Some(true);
    if on && v["desktop"]["floating"].as_bool() != Some(false) {
        t += "\n// Desktop mode\nwindow-rule {\n    open-floating true\n}\n";
        for (id, s) in v["desktop"]["sizes"].as_object().into_iter().flatten() {
            let (Some(w), Some(h)) = (s.get(0).and_then(|x| x.as_f64()), s.get(1).and_then(|x| x.as_f64())) else { continue };
            if id.contains('"') || id.contains('#') { continue; }
            t += &format!("window-rule {{\n    match app-id=r#\"(?i)^{}$\"#\n    default-column-width {{ fixed {}; }}\n    default-window-height {{ fixed {}; }}\n}}\n", regex_escape(id), w.round(), h.round());
        }
    }
    if on && v["desktop"]["titlebars"].as_bool() != Some(false) && qt_adwaita() { t += "\nenvironment {\n    QT_WAYLAND_DECORATION \"adwaita\"\n}\n"; }
    t
}

/// written when it says something else, and the include line added once (niri only)
pub fn sync(v: &Value, accent: &str, danger: &str, corner: i64, scripts: &std::path::Path) {
    if std::env::var_os("NIRI_SOCKET").is_none() || crate::hypr::here() { return; }
    let dir = niri_dir();
    let file = format!("{dir}/config/monolith-shell.kdl");
    let want = text(v);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(want.as_str()) {
        let _ = std::fs::create_dir_all(format!("{dir}/config"));
        let _ = std::fs::write(&file, &want);
    }
    let _ = Command::new("sh").args(["-c", "f=\"$1/config.kdl\"; [ -f \"$f\" ] && ! grep -q 'config/monolith-shell.kdl' \"$f\" && printf '\\ninclude \"config/monolith-shell.kdl\"\\n' >> \"$f\"; true", "_", &dir]).status();
    // Alt+Tab's highlight: the accent, the danger colour, the corners (unless switched off)
    if v["alttab"]["theme"].as_bool() == Some(false) { return; }
    let conf = scripts.join("niri_conf.py");
    let q = |s: &str| format!("\"{s}ff\"");
    let keys = ["recent-windows/highlight|active-color", "recent-windows/highlight|urgent-color", "recent-windows/highlight|corner-radius"];
    let have = Command::new("python3").arg(&conf).arg("json").arg(&dir).args(keys).stderr(Stdio::null()).output().ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or_default();
    let un = |k: &str| have[k].as_str().unwrap_or("").trim_matches('"').to_string();
    if un(keys[0]) != format!("{accent}ff") { let _ = Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "active-color", &q(accent)]).status(); }
    if un(keys[1]) != format!("{danger}ff") { let _ = Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "urgent-color", &q(danger)]).status(); }
    let cur = have[keys[2]].as_f64().or_else(|| have[keys[2]].as_str().and_then(|s| s.parse().ok()));
    if cur != Some(corner as f64) { let _ = Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "corner-radius", &corner.to_string()]).status(); }
}
