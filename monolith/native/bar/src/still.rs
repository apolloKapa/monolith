//! Settings → Animations → Animations off (theme.still; till 8.1.3 a switch of its own, "No
//! animations"): everything goes straight to where it ends,
//! and only that: colours, blur, glass, shadows and what a style draws stay, standing still.
//!
//! The shell itself: settings::current() has theme.animations off while it's on, which is what every
//! easing asks (draw::anim_speed, animations_on, Tween…), and draw::still() is for what goes on by
//! itself (a style's bubbles, a turning record). Strata and Vessel read the same setting. Windows and
//! workspaces: here, in Monolith's own part of each compositor's config, over what you set for them,
//! which is kept (niri: niriconf::text, mango: niriconf::mango_sync, Hyprland: hypr_still.py, DriftWM
//! and Umbriel: their made config; Bedrock reads the setting itself; sway has none).
use serde_json::Value;
use std::sync::Mutex;

/// rows that wait while it's on: they say so in place of their own words
const WAITS: &[&str] = &["theme.animSpeed", "theme.animIntensity", "theme.smoothSailing", "theme.goodbyeStyle", "theme.a11y.motion",
    "niri-off:animations", "niri-speed:animations", "anim:preset", "theme.menuInSpeed", "theme.menuOutSpeed", "theme.fxSpeed", "menu:anim", "menus.turn", "menus.edgeMotion",
    "moves:set", "animations.workspaceSwitch.style", "animations.workspaceSwitch.speed", "animations.workspaceSwitch.feel", "lock.animIn", "lock.animOut", "lock.animLength",
    "theme.aero.effects", "theme.aero.fps", "bar.ws.anim", "quick.speed", "login.animated"];

/// what a row says while No animations is on (None: its own words)
pub fn says(page: &str, key: &str, title: &str, v: &Value) -> Option<String> {
    if !crate::settings::is_still(v) { return None; }
    if key == "theme.animations" { return Some(crate::i18n::tr("Off: menus, windows, workspaces and the lock screen go straight to where they end. Your choices below are kept for when it's on").to_string()); }
    (WAITS.contains(&key) || (key.is_empty() && title == "Try the lock animation"))
        .then(|| crate::i18n::tr(if matches!(page, "Animations" | "MenuOpening" | "WorkspaceSwitch" | "WindowAnims") { "Kept, but waiting: Animations is off" } else { "Kept, but waiting: Animations is off (Settings → Animations)" }).to_string())
}

/// the line DriftWM's and Umbriel's made configs have while it's on (drift_conf.py, umbriel_conf.py)
const MARK: &str = "\n# No animations (Settings -> Animations) is on\n";

static LAST: Mutex<Option<bool>> = Mutex::new(None);

/// windows and workspaces told, when the switch changed (and at the shell's start, if their config
/// isn't as it is). Cheap when nothing did: asked every second. True: it was just switched (the login
/// screen's background is told with the colours, makepal)
pub fn sync(v: &Value) -> bool {
    let on = crate::settings::is_still(v);
    let first = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last == Some(on) { return false; }
        last.replace(on).is_none()
    };
    let v = v.clone();
    // (one after another: switched on and off fast, the last one counts)
    static ONE: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if *LAST.lock().unwrap_or_else(|e| e.into_inner()) != Some(on) { return; }
        tell(on, first, &v);
    });
    !first
}

fn tell(on: bool, first: bool, v: &Value) {
    let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    if crate::hypr::here() {
        let there = ["lua", "conf"].iter().any(|e| std::path::Path::new(&format!("{conf}/hypr/monolith/still.{e}")).exists());
        if there != on { script("hypr_still.py", if on { "on" } else { "off" }); }
    } else if crate::drift::here() {
        if marked(&format!("{conf}/driftwm/config.toml")).is_some_and(|m| m != on) { script("drift_conf.py", "build"); }
    } else if crate::umbriel::bedrock() {
        // (it read the setting itself when it started)
        if !first { crate::umbriel::act("reload-config", serde_json::json!({})); }
    } else if crate::umbriel::here() {
        if marked(&format!("{conf}/umbriel/config.toml")).is_some_and(|m| m != on) { script("umbriel_conf.py", "build"); }
    } else if std::env::var_os("NIRI_SOCKET").is_some() && !crate::mango::here() && !crate::sway::here() {
        crate::niriconf::write_shell(v);
    }
}

/// does a config Monolith made have the line? None: it isn't Monolith's, or isn't there: left alone
fn marked(file: &str) -> Option<bool> {
    let t = std::fs::read_to_string(file).ok()?;
    t.starts_with("# Made by Monolith").then(|| t.contains(MARK))
}

fn script(name: &str, what: &str) {
    let Some(d) = crate::makepal::shell_dir() else { return };
    let ok = std::process::Command::new("python3").arg(d.join("scripts").join(name)).arg(what).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok { eprintln!("no animations: {name} {what} failed"); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// the rows that wait say so only while it's on, each of them is a real row, and the switch is
    /// the first thing on its page
    #[test]
    fn the_rows_under_it_say_they_wait() {
        let (on, off) = (json!({ "theme": { "still": true } }), json!({ "theme": { "still": false } }));
        for k in WAITS {
            assert!(says("Idle", k, "", &on).is_some() && says("Idle", k, "", &off).is_none(), "{k}");
        }
        assert!(says("Animations", "theme.animations", "Animations", &on).is_some() && says("Animations", "theme.animations", "Animations", &off).is_none());
        assert!(says("Effects", "theme.blur", "Blur behind panels", &on).is_none(), "looks stay");
        assert!(says("LockScreen", "", "Try the lock animation", &on).is_some());
        let page = crate::prefs_order::ORDER.iter().find(|p| p.0 == "Animations").unwrap().1;
        assert_eq!(page.iter().find(|t| !t.starts_with(['#', '~', '@', '-'])), Some(&"Animations"));
    }

    /// niri: its animations off in Monolith's own file, and nothing about them there otherwise
    #[test]
    fn niri_is_told_in_monoliths_own_file() {
        assert!(crate::niriconf::text(&json!({ "theme": { "still": true } })).contains("\nanimations {\n    off\n}\n"));
        assert!(!crate::niriconf::text(&json!({ "theme": { "animations": false } })).contains("animations {"));
    }

    /// the goodbye with no animation: whole from its first picture, black at once at the end
    #[test]
    fn the_goodbye_is_there_at_once() {
        let at = crate::goodbye::At::new(0.0, None, 0.0);
        assert!((at.bg, at.card, at.black, at.moving) == (1.0, 1.0, 0.0, false));
        assert_eq!(crate::goodbye::At::new(500.0, Some(0.0), 0.0).black, 1.0);
        let at = crate::goodbye::At::new(0.0, None, 1.0);
        assert!(at.bg < 0.01 && at.card == 0.0 && at.moving);
    }

    /// only a config Monolith made is made again, and only when it isn't as the switch is
    #[test]
    fn a_config_that_is_not_ours_is_left_alone() {
        let d = std::env::temp_dir().join(format!("monolith-still-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("config.toml");
        let at = f.to_str().unwrap();
        assert_eq!(marked(at), None);
        std::fs::write(&f, "[effects]\n").unwrap();
        assert_eq!(marked(at), None);
        std::fs::write(&f, "# Made by Monolith: …\n\n[effects]\n").unwrap();
        assert_eq!(marked(at), Some(false));
        std::fs::write(&f, format!("# Made by Monolith: …{MARK}\n[effects]\n")).unwrap();
        assert_eq!(marked(at), Some(true));
        let _ = std::fs::remove_dir_all(&d);
    }
}
