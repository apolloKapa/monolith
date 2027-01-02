//! Bedrock on its own, without Monolith: what Super+Return and Super+D open where nothing was set,
//! and the first start. With Monolith none of this happens: its shell starts, its keys win, and its
//! welcome is the one shown.

use std::path::{Path, PathBuf};

use crate::config::{self, Config};

/// the settings file a first start leaves behind, everything in it explained and commented out
const STARTER: &str = include_str!("../resources/config.toml");

const TERMINALS: &[&str] = &[
    "kitty", "foot", "ghostty", "alacritty", "wezterm", "konsole", "ptyxis", "kgx", "gnome-terminal", "xfce4-terminal", "terminator", "tilix", "st", "weston-terminal", "xterm",
];
/// app launchers, and the words each needs to show the apps
const LAUNCHERS: &[(&str, &str)] =
    &[("fuzzel", ""), ("wofi", " --show drun"), ("rofi", " -show drun"), ("tofi-drun", " --drun-launch=true"), ("walker", ""), ("bemenu-run", ""), ("wmenu-run", "")];

/// is this program installed?
pub fn there(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| there_in(prog, std::env::split_paths(&p)))
}
fn there_in(prog: &str, mut dirs: impl Iterator<Item = PathBuf>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    dirs.any(|d| std::fs::metadata(d.join(prog)).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// the terminal Super+Return opens: the one set, else the first one that's installed (kitty was the
/// only one it knew, and without it the key did nothing)
pub fn terminal(c: &Config) -> String {
    terminal_of(c.general.terminal.as_deref(), there)
}
fn terminal_of(set: Option<&str>, there: impl Fn(&str) -> bool) -> String {
    if let Some(t) = set.map(str::trim).filter(|t| !t.is_empty()) {
        return t.into();
    }
    TERMINALS.iter().find(|t| there(t)).unwrap_or(&"kitty").to_string()
}

/// what Super+D opens, where Monolith (which has a launcher of its own) gave no keys
pub fn launcher(c: &Config) -> Option<String> {
    if !c.monolith_keys.is_empty() {
        return None;
    }
    launcher_of(there)
}
fn launcher_of(there: impl Fn(&str) -> bool) -> Option<String> {
    LAUNCHERS.iter().find(|(p, _)| there(p)).map(|(p, words)| format!("{p}{words}"))
}

/// a command for this terminal to open with `cmd` in it
fn opened_with(terminal: &str, cmd: &str) -> String {
    let name = terminal.split_whitespace().next().unwrap_or(terminal).rsplit('/').next().unwrap_or(terminal);
    match name {
        "gnome-terminal" | "ptyxis" | "kgx" => format!("{terminal} -- {cmd}"),
        "wezterm" => format!("{terminal} start -- {cmd}"),
        "xfce4-terminal" | "terminator" => format!("{terminal} -x {cmd}"),
        "weston-terminal" => format!("{terminal} --shell={cmd}"),
        _ => format!("{terminal} -e {cmd}"),
    }
}

/// the first start without Monolith: the settings file made, and what shows the keys in a terminal.
/// None: there's a settings file already, or it can't be written (then it isn't shown at every login)
pub fn begin(c: &Config) -> Option<String> {
    let made = leave_starter(&config::path())?;
    tracing::info!("the first start: a settings file made, {}", made.display());
    let t = terminal(c);
    // (a script of its own: not every terminal passes words on to what it opens)
    let script = made.with_file_name(".welcome");
    let me = std::env::current_exe().ok()?;
    let text = format!("#!/bin/sh\nrm -f '{}'\nBEDROCK_WELCOME=1 exec '{}' keys\n", quoted(&script), quoted(&me));
    std::fs::write(&script, text).ok()?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).ok()?;
    Some(opened_with(&t, &format!("'{}'", quoted(&script))))
}
fn quoted(p: &Path) -> String {
    p.display().to_string().replace('\'', "'\\''")
}

/// the starter file put there, never over one that's there (or a link to one that's away)
fn leave_starter(f: &Path) -> Option<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(f.parent()?).ok()?;
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(f).ok()?;
    out.write_all(STARTER.as_bytes()).ok()?;
    Some(f.to_path_buf())
}

/// `bedrock keys`: the shortcuts in force, as a page for a terminal
pub fn keys_page(c: &Config) -> String {
    let all = config::binds_text(c);
    let key = |a: &str| all.iter().find(|(_, x)| x.trim() == a).map(|(k, _)| k.clone());
    let open = |p: String| key(&format!("spawn {p}"));
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut row = |k: Option<String>, what: String| {
        if let Some(k) = k {
            rows.push((k, what));
        }
    };
    let t = terminal(c);
    row(open(t.clone()), format!("a terminal ({t})"));
    if let Some(l) = launcher(c) {
        row(open(l), "your apps".into());
    }
    row(key("close"), "close the window".into());
    row(key("mode-next"), "the next layout: scrolling, tiling, canvas".into());
    row(key("focus left").map(|k| format!("{k}, Right, Up, Down")), "go to another window".into());
    row(key("move left").map(|k| format!("{k}, Right...")), "move the window".into());
    row(key("workspace 1").map(|k| format!("{k} to 9")), "another workspace".into());
    row(key("move-to-workspace 1").map(|k| format!("{k} to 9")), "send the window there".into());
    row(key("float"), "float the window, or put it back".into());
    row(key("fullscreen"), "fullscreen".into());
    row(key("width-next"), "the next width".into());
    row(key("quit"), "log out".into());
    let wide = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let mut s = String::from("\n  Bedrock\n\n");
    for (k, what) in rows {
        s += &format!("  {k:wide$}   {what}\n");
    }
    if launcher(c).is_none() && c.monolith_keys.is_empty() {
        s += "\n  No app launcher is installed. With fuzzel, wofi or rofi, Super+D opens it.\n";
    }
    s += &format!("\n  Settings   {}\n  Read again bedrock msg reload-config\n  All of it  https://monolith-shell.apollonkapa.workers.dev/bedrock\n", config::path().display());
    s
}

/// shown, and kept open till Enter when it has a terminal to itself
pub fn keys() {
    use std::io::{IsTerminal, Write};
    let page = keys_page(&config::load());
    let mut out = std::io::stdout();
    let _ = out.write_all(page.as_bytes());
    if out.is_terminal() && std::io::stdin().is_terminal() && std::env::var_os("BEDROCK_WELCOME").is_some() {
        let _ = out.write_all(b"\n  Enter closes this. `bedrock keys` shows it again.\n");
        let _ = out.flush();
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_is_yours_else_one_thats_there() {
        assert_eq!(terminal_of(Some("foot -F"), |_| true), "foot -F");
        assert_eq!(terminal_of(Some("  "), |t| t == "foot"), "foot");
        assert_eq!(terminal_of(None, |t| t == "alacritty" || t == "xterm"), "alacritty");
        assert_eq!(terminal_of(None, |_| false), "kitty");
    }

    #[test]
    fn a_launcher_only_where_there_is_one_and_no_monolith() {
        assert_eq!(launcher_of(|p| p == "wofi").as_deref(), Some("wofi --show drun"));
        assert_eq!(launcher_of(|_| false), None);
        let mut c = Config::default();
        c.monolith_keys.insert("Super+D".into(), "spawn monolith msg toggle launcher".into());
        assert_eq!(launcher(&c), None);
    }

    #[test]
    fn a_program_has_to_be_one() {
        let d = std::env::temp_dir().join(format!("bedrock-first-there-{}", std::process::id()));
        std::fs::create_dir_all(d.join("folder")).unwrap();
        std::fs::write(d.join("text"), "x").unwrap();
        let here = |p: &str| there_in(p, [d.clone()].into_iter());
        assert!(!here("folder") && !here("text") && !here("nothing"));
        assert!(there_in("sh", ["/bin".into(), "/usr/bin".into()].into_iter()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_starter_is_all_defaults_and_never_goes_over_yours() {
        // (commented out, so a later version's defaults are yours too)
        let t: toml::Table = toml::from_str(STARTER).unwrap();
        assert!(t.values().all(|v| v.as_table().is_some_and(|t| t.is_empty())), "{t:?}");
        // and what's in the comments is right as well: every line of it read as if it were on
        let on: String = STARTER.lines().map(|l| l.strip_prefix("#: ").unwrap_or(l)).fold(String::new(), |s, l| s + l + "\n");
        let c: Config = toml::from_str(&on).unwrap();
        assert!(c.general.terminal.is_some() && c.general.autostart.is_some() && !c.keybinds.is_empty());

        let d = std::env::temp_dir().join(format!("bedrock-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("bedrock/config.toml");
        assert_eq!(leave_starter(&f), Some(f.clone()));
        std::fs::write(&f, "mine").unwrap();
        assert_eq!(leave_starter(&f), None);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_page_names_the_keys_in_force() {
        let mut c = Config::default();
        c.general.terminal = Some("foot".into());
        c.keybinds.insert("Super+Q".into(), "none".into());
        c.keybinds.insert("Super+W".into(), "close".into());
        let p = keys_page(&c);
        assert!(p.contains("Super+Return") && p.contains("a terminal (foot)"), "{p}");
        assert!(p.contains("Super+W") && !p.contains("Super+Q "), "{p}");
    }

    #[test]
    fn each_terminal_in_its_own_words() {
        assert_eq!(opened_with("foot", "'/x'"), "foot -e '/x'");
        assert_eq!(opened_with("/usr/bin/gnome-terminal --wait", "'/x'"), "/usr/bin/gnome-terminal --wait -- '/x'");
        assert_eq!(opened_with("weston-terminal", "'/x'"), "weston-terminal --shell='/x'");
    }
}
