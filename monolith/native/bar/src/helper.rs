//! The Quickshell shell as this shell's helper, for what isn't here yet: Settings (and any hub page),
//! started when asked and gone when it closes; and the colours for a new wallpaper or theme
//! (matugen, the palette file, the apps' colours), made by it in a few seconds. See
//! shell/core/Helper.qml for its side.

use std::path::PathBuf;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

/// the Quickshell shell's entry file (MONOLITH_SHELL, the installed one, a checkout); none: no helper
pub fn shell_qml() -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    [std::env::var("MONOLITH_SHELL").ok().map(PathBuf::from), Some(PathBuf::from(format!("{home}/.local/share/monolith/shell/shell.qml"))),
     std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("../../../../shell/shell.qml"))), Some(PathBuf::from(format!("{home}/dotfiles/monolith/shell/shell.qml")))]
        .into_iter().flatten().find(|p| p.is_file())
}

/// (the Quickshell shell as a helper: never now. Everything it did is this program's own; one
/// still installed isn't started)
fn quickshell() -> bool { false }

#[derive(Default)]
pub struct Helpers { hub: Option<Child>, palette: Option<Child>, palette_again: bool }

impl Helpers {
    /// a hub page in the helper (Settings: its section): one already open goes there instead
    pub fn open(&mut self, page: &str, section: &str) -> bool {
        let Some(qml) = shell_qml() else { return false };
        if !quickshell() { return false; }
        if self.hub_running() {
            let call: Vec<String> = if page == "settings" { vec!["settings".into(), "open".into(), section.into()] } else { vec!["hub".into(), "open".into(), page.into()] };
            // (by its pid: the services helper runs the same shell)
            let pid = self.hub.as_ref().map(|c| c.id().to_string()).unwrap_or_default();
            let _ = &qml;
            let _ = Command::new("quickshell").args(["ipc", "--pid", &pid, "call"]).args(&call).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            return true;
        }
        self.hub = spawn(&qml, "hub", &[("MONOLITH_HELPER_PAGE", page), ("MONOLITH_HELPER_SECTION", section)]);
        self.hub.is_some()
    }

    pub fn hub_running(&mut self) -> bool {
        match &mut self.hub { Some(c) => match c.try_wait() { Ok(None) => true, _ => { self.hub = None; false } }, None => false }
    }

    /// the colours made again (a new wallpaper, mode, palette or style). While Settings is open in
    /// the helper it does that itself; one asked for while another runs: again after it
    pub fn palette(&mut self) {
        if self.hub_running() { return; }
        if self.palette_running() { self.palette_again = true; return; }
        let Some(qml) = shell_qml() else { return };
        if !quickshell() { return; }
        self.palette = spawn(&qml, "palette", &[]);
    }

    fn palette_running(&mut self) -> bool {
        match &mut self.palette { Some(c) => match c.try_wait() { Ok(None) => true, _ => { self.palette = None; false } }, None => false }
    }

    /// looked at every second: finished helpers reaped, a palette asked for meanwhile made
    pub fn tick(&mut self) {
        self.hub_running();
        if !self.palette_running() && self.palette_again { self.palette_again = false; self.palette(); }
    }
}

fn spawn(qml: &PathBuf, mode: &str, extra: &[(&str, &str)]) -> Option<Child> {
    let mut c = Command::new("quickshell");
    c.arg("-p").arg(qml).env("MONOLITH_HELPER", mode)
        .env("QSG_RHI_BACKEND", std::env::var("QSG_RHI_BACKEND").unwrap_or_else(|_| "opengl".into()))
        .env("MALLOC_CONF", std::env::var("MALLOC_CONF").unwrap_or_else(|_| "background_thread:true,dirty_decay_ms:1000,muzzy_decay_ms:0,narenas:2".into()))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if std::env::var_os("QT_QPA_PLATFORMTHEME").is_none() { c.env("QT_QPA_PLATFORMTHEME", "qt6ct"); }
    for (k, v) in extra { c.env(k, v); }
    // (gone with the native shell: one that crashed and came back doesn't end up with two)
    unsafe { c.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
    c.spawn().ok()
}

/// whether the services helper is wanted: Desktop mode's windows, Hyprland's Alt+Tab, the
/// equaliser put back at login (it costs ~120 MB, so not when none of that is)
pub fn services_wanted() -> bool {
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    // (none: the native shell does all of it itself now. niri: deskwin.rs, niriconf.rs, the
    // equaliser; Hyprland: hyprdesk.rs (Desktop mode's windows, title bars, the window menu),
    // alttab.rs, hyprmouse.rs. Left running it would send its own Desktop mode to Hyprland too)
    let _ = &v;
    false
}

/// the services helper (kept running by the native shell): what it has no part of yet
pub fn services() -> Option<Child> {
    let qml = shell_qml()?;
    if !quickshell() { return None; }
    spawn(&qml, "services", &[])
}

/// what the colours depend on, from the settings: a change in it wants the palette made again
pub fn palette_key(v: &serde_json::Value) -> String {
    format!("{}|{}|{}|{}|{}|{}", v["wallpaper"]["path"], v["wallpaper"]["screens"], v["theme"]["mode"], v["theme"]["palette"], v["theme"]["style"], v["apps"])
}
