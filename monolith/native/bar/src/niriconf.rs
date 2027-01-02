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

/// niri's config (your own, kept at install) names no Qt theme: Monolith's file does then, so Qt
/// apps take qt6ct's look, the shell's colours. Monolith's own niri config says it in env.kdl.
/// Only in niri's config, for this session: never for other desktops' logins (KDE Plasma's)
fn qt_theme_unset() -> bool {
    let dir = niri_dir();
    let mut files = vec![format!("{dir}/config.kdl")];
    for e in std::fs::read_dir(format!("{dir}/config")).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "kdl") && p.file_name().is_some_and(|n| n != "monolith-shell.kdl") { files.push(p.to_string_lossy().into_owned()); }
    }
    !files.iter().any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.lines().any(|l| { let l = l.trim_start(); !l.starts_with("//") && l.contains("QT_QPA_PLATFORMTHEME") })))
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
    // (one block: niri takes a single `environment` a file, and joins the files' ones)
    let mut env: Vec<&str> = Vec::new();
    if on && v["desktop"]["titlebars"].as_bool() != Some(false) && qt_adwaita() { env.push("    QT_WAYLAND_DECORATION \"adwaita\"\n"); }
    // (Qt apps take qt6ct's look, Monolith's colours, in this session)
    if qt_theme_unset() { env.push("    QT_QPA_PLATFORMTHEME \"qt6ct\"\n"); }
    // (Strata as the window apps open files in: GTK 3 apps ask for it only with this)
    if crate::launcher::picker_env().is_some() { env.push("    GTK_USE_PORTAL \"1\"\n"); }
    if !env.is_empty() { t += &format!("\nenvironment {{\n{}}}\n", env.concat()); }
    // (No animations: over your own `animations`, which stay as they are for when it's off)
    if crate::settings::is_still(v) { t += "\n// Animations → No animations\nanimations {\n    off\n}\n"; }
    t
}

/// Monolith's own file written again when it says something else
pub fn write_shell(v: &Value) {
    let dir = niri_dir();
    let file = format!("{dir}/config/monolith-shell.kdl");
    let want = text(v);
    let reads = std::fs::read_to_string(format!("{dir}/config.kdl")).is_ok_and(|t| t.lines().any(|l| l.trim_start().starts_with("include") && l.contains("config/monolith-shell.kdl")));
    if reads && std::fs::read_to_string(&file).ok().as_deref() == Some(want.as_str()) { return; }
    // (the script asks niri: an older one that doesn't know `blur` or `include` refused the whole
    // config for it, and the next login had none of its keys and no Monolith)
    let Some(scripts) = crate::makepal::shell_dir() else { return };
    let Ok(mut c) = Command::new("python3").arg(scripts.join("scripts/niri_conf.py")).args(["shell", &dir]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return };
    if let Some(mut i) = c.stdin.take() { let _ = std::io::Write::write_all(&mut i, want.as_bytes()); }
    let _ = c.wait();
}

/// written when it says something else, and the include line added once (niri only)
pub fn sync(v: &Value, accent: &str, danger: &str, corner: i64, scripts: &std::path::Path) {
    if std::env::var_os("NIRI_SOCKET").is_none() || crate::hypr::here() { return; }
    let dir = niri_dir();
    write_shell(v);
    // Alt+Tab's highlight: the accent, the danger colour, the corners (unless switched off)
    if v["alttab"]["theme"].as_bool() == Some(false) { return; }
    // (a niri without `recent-windows`: not asked again at each new palette)
    static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if REFUSED.load(std::sync::atomic::Ordering::Relaxed) { return; }
    let conf = scripts.join("niri_conf.py");
    let q = |s: &str| format!("\"{s}ff\"");
    let keys = ["recent-windows/highlight|active-color", "recent-windows/highlight|urgent-color", "recent-windows/highlight|corner-radius"];
    let have = Command::new("python3").arg(&conf).arg("json").arg(&dir).args(keys).stderr(Stdio::null()).output().ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or_default();
    let un = |k: &str| have[k].as_str().unwrap_or("").trim_matches('"').to_string();
    if un(keys[0]) != format!("{accent}ff") && !Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "active-color", &q(accent)]).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
        REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    if un(keys[1]) != format!("{danger}ff") { let _ = Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "urgent-color", &q(danger)]).status(); }
    let cur = have[keys[2]].as_f64().or_else(|| have[keys[2]].as_str().and_then(|s| s.parse().ok()));
    if cur != Some(corner as f64) { let _ = Command::new("python3").arg(&conf).args(["set", &dir, "recent-windows/highlight", "corner-radius", &corner.to_string()]).status(); }
}

/// mango's part of the same (the shell's own settings asked of mango, scripts/mango_conf.py shell):
/// the blur behind Monolith's panels (mango's layer blur: only those of its surfaces that ask for
/// blur on niri, no window blurred), and Desktop mode's windows (floating, each app at its size,
/// apps drawing their own title bars). Sent when it says something else than last time, on a thread
pub fn mango_sync(v: &Value, blur: bool, open: &[String]) {
    use std::sync::Mutex;
    static LAST: Mutex<String> = Mutex::new(String::new());
    if !crate::mango::here() { return; }
    let passes = v["theme"]["blurStrength"].as_f64().unwrap_or(3.0).clamp(1.0, 8.0).round();
    let on = |b: bool| Value::String((if b { "1" } else { "0" }).into());
    let mut options = serde_json::Map::new();
    options.insert("blur".into(), on(blur));
    options.insert("blur_layer".into(), on(blur));
    options.insert("blur_params_num_passes".into(), if blur { Value::String(format!("{passes}")) } else { Value::Null });
    options.insert("blur_params_radius".into(), if blur { Value::String(format!("{}", passes + 2.0)) } else { Value::Null });
    let mut lines: Vec<String> = Vec::new();
    if blur {
        // (windows never: blur is for Monolith's panels, as on niri)
        lines.push("window_rule=no_blur:1,app_id:.*".into());
        // (its surfaces that aren't panels (the wallpaper, edges, shadows, the switch effect,
        // screenshots) not blurred behind either: one rule, as mango's rules only add)
        lines.push("layer_rule=no_blur:1,layer_name:^(?!monolith-(native-(bar|dock|taskbar|mini|menu|hub|settings|launcher|appimages|clips|notifications|notifications-list|osd|sidebar|window-menu|system|sound|wallpapers|morph|polkit|rename|welcome|about|widgets)|quick|alttab)$).*$".into());
    }
    let desk = crate::prefs::desk_on(v);
    if desk && v["desktop"]["floating"].as_bool() != Some(false) {
        lines.push("window_rule=is_floating:1,app_id:.*".into());
        for (id, s) in v["desktop"]["sizes"].as_object().into_iter().flatten() {
            let (Some(w), Some(h)) = (s.get(0).and_then(|x| x.as_f64()), s.get(1).and_then(|x| x.as_f64())) else { continue };
            if id.is_empty() || id.contains(',') || id.contains('\n') || w < 50.0 || h < 50.0 { continue; }
            lines.push(format!("window_rule=width:{},height:{},app_id:^{}$", w.round(), h.round(), regex_escape(id)));
        }
    }
    // (title bars: the apps' own, as mango draws none)
    if desk && v["desktop"]["titlebars"].as_bool() != Some(false) { lines.push("window_rule=allow_csd:1,app_id:.*".into()); }
    // (Settings → Windows: the apps with an opacity of their own (#97))
    for r in crate::winalpha::rules_of(v, open) { lines.push(format!("window_rule=focused_opacity:{0:.2},unfocused_opacity:{0:.2},app_id:{1}", r.k, crate::winalpha::pattern(&r.names, true))); }
    lines.extend(crate::apprules::mango_lines(v, open));
    // (No animations: over what Settings set for them, which is kept (mango_conf.py))
    if crate::settings::is_still(v) { lines.extend(["animations=0".to_string(), "layer_animations=0".to_string()]); }
    let want = serde_json::json!({ "options": options, "lines": lines }).to_string();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last == want { return; }
        *last = want.clone();
    }
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("mango shell rules: {want}"); }
    std::thread::spawn(move || {
        let Some(d) = crate::makepal::shell_dir() else { return };
        let _ = Command::new("python3").arg(d.join("scripts/mango_conf.py")).arg("shell").arg(&want).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}
