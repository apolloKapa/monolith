//! Sleep, restart and power off, on any system: asked of logind over D-Bus (systemd's and elogind's
//! speak the same), and when that isn't there or says no, by the commands a system has.

use std::process::{Command, Stdio};

fn ran(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// logind's Manager.Suspend / Reboot / PowerOff (interactive: polkit may ask, as when someone else
/// is logged in too)
fn logind(what: &str) -> bool {
    let method = match what { "suspend" => "Suspend", "reboot" => "Reboot", _ => "PowerOff" };
    let Ok(conn) = zbus::blocking::Connection::system() else { return false };
    let Ok(proxy) = zbus::blocking::Proxy::new(&conn, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager") else { return false };
    proxy.call::<_, _, ()>(method, &(true,)).is_ok()
}

/// the commands worth trying for `what` here, in order
fn commands(what: &str, systemd: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    let verb: &'static str = match what { "suspend" => "suspend", "reboot" => "reboot", _ => "poweroff" };
    let mut v: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    // (systemd's loginctl has no such verbs; elogind's has, and has no systemctl)
    if systemd { v.push(("systemctl", vec![verb])); v.push(("loginctl", vec![verb])); } else { v.push(("loginctl", vec![verb])); v.push(("systemctl", vec![verb])); }
    match what {
        "suspend" => { v.push(("zzz", vec![])); v.push(("pm-suspend", vec![])); }
        "reboot" => { v.push(("openrc-shutdown", vec!["-r", "now"])); v.push(("reboot", vec![])); v.push(("shutdown", vec!["-r", "now"])); }
        _ => {
            v.push(("openrc-shutdown", vec!["-p", "now"])); v.push(("poweroff", vec![]));
            // (OpenBSD: -p powers off, -h only halts; root's or the operator group's)
            if cfg!(any(target_os = "openbsd", target_os = "freebsd")) { v.push(("shutdown", vec!["-p", "now"])); }
            v.push(("shutdown", vec!["-h", "now"]));
        }
    }
    v
}

/// do it ("suspend", "reboot", "poweroff"), off the shell's thread; said when nothing would
pub fn act(what: &str) {
    let what = what.to_string();
    std::thread::spawn(move || {
        if logind(&what) { return; }
        for (cmd, args) in commands(&what, std::path::Path::new("/run/systemd/system").exists()) { if ran(cmd, &args) { return; } }
        let said = match what.as_str() { "suspend" => "The computer couldn't be put to sleep", "reboot" => "The computer couldn't be restarted", _ => "The computer couldn't be shut down" };
        eprintln!("power: {what}: logind refused and no command worked");
        crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", said, "The system didn't allow it: logind said no and no power command worked"]).spawn());
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_right_tool_first() {
        assert_eq!(super::commands("poweroff", true)[0], ("systemctl", vec!["poweroff"]));
        assert_eq!(super::commands("poweroff", false)[0], ("loginctl", vec!["poweroff"]));
        assert_eq!(super::commands("reboot", true)[0], ("systemctl", vec!["reboot"]));
        assert_eq!(super::commands("suspend", false)[0], ("loginctl", vec!["suspend"]));
    }
}
