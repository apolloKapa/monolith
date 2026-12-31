//! The password asked for when an app needs to do something as the system (polkit), as the shell's
//! status/PolkitDialog.qml: this shell is the session's authentication agent (registered with polkit
//! on the system bus; while another agent has the session, it tries again now and then). A request
//! shows the dialog; the password goes to polkit's own helper (polkit-agent-helper-1, which checks
//! it through PAM and tells polkit), never anywhere else; nothing is kept.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use calloop::channel::Sender;
use tiny_skia::PixmapMut;
use zbus::zvariant::{OwnedValue, Value};

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const PATH: &str = "/org/monolith/PolkitAgent";
pub const W: u32 = 460;

/// a request: from polkit (an answer wanted), or polkit taking one back
pub enum Ev {
    Begin { cookie: String, action: String, message: String, user: String, reply: async_channel::Sender<bool> },
    Cancel(String),
    /// the helper's verdict on a password: Ok, or what PAM said
    Done { cookie: String, result: Result<(), String> },
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum PkError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Cancelled(String),
}

struct Agent { tx: Sender<Ev> }

/// a user's name by uid
fn name_of(uid: u32) -> Option<String> {
    unsafe {
        let pw = libc::getpwuid(uid);
        if pw.is_null() { return None; }
        Some(std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy().to_string())
    }
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    async fn begin_authentication(&self, #[zbus(header)] hdr: zbus::message::Header<'_>, #[zbus(connection)] conn: &zbus::Connection, action_id: String, message: String, _icon_name: String, _details: HashMap<String, String>, cookie: String,
                                  identities: Vec<(String, HashMap<String, OwnedValue>)>) -> Result<(), PkError> {
        // (only polkit itself may ask: anyone else on the system bus is turned away)
        if !from_polkit(&hdr, conn).await { return Err(PkError::Cancelled("Not from polkit".into())); }
        // (whose password: yours when you're one of those asked for, else the first user named)
        let me = unsafe { libc::getuid() };
        let uids: Vec<u32> = identities.iter().filter(|(k, _)| k == "unix-user").filter_map(|(_, d)| u32::try_from(d.get("uid")?).ok()).collect();
        let uid = if uids.contains(&me) || uids.is_empty() { me } else { uids[0] };
        let user = name_of(uid).unwrap_or_default();
        let (rtx, rrx) = async_channel::bounded(1);
        let _ = self.tx.send(Ev::Begin { cookie, action: action_id, message, user, reply: rtx });
        match rrx.recv().await { Ok(true) => Ok(()), _ => Err(PkError::Cancelled("Cancelled".into())) }
    }

    async fn cancel_authentication(&self, #[zbus(header)] hdr: zbus::message::Header<'_>, #[zbus(connection)] conn: &zbus::Connection, cookie: String) {
        if from_polkit(&hdr, conn).await { let _ = self.tx.send(Ev::Cancel(cookie)); }
    }
}

/// whether a call came from polkit's daemon (the owner of org.freedesktop.PolicyKit1)
async fn from_polkit(hdr: &zbus::message::Header<'_>, conn: &zbus::Connection) -> bool {
    let Some(sender) = hdr.sender() else { return false };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else { return false };
    let Ok(name) = zbus::names::BusName::try_from("org.freedesktop.PolicyKit1") else { return false };
    dbus.get_name_owner(name).await.is_ok_and(|o| o.as_str() == sender.as_str())
}

/// the agent served on the system bus and registered for this session, tried again every 30 s
/// while another agent has it (the Quickshell shell, when it was running)
pub fn serve(tx: Sender<Ev>) {
    // (MONOLITH_POLKIT=off: not the agent, for a test shell on the real system bus.
    // MONOLITH_POLKIT_DEMO=1: not the agent either; a made-up request after 3 s, whose password
    // never goes anywhere: the dialog tested without polkit or PAM)
    if std::env::var_os("MONOLITH_POLKIT_DEMO").is_some() {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let (rtx, rrx) = async_channel::bounded(1);
            let _ = tx.send(Ev::Begin { cookie: "demo".into(), action: "org.freedesktop.demo.action".into(), message: "Authentication is required to run a demo of this dialog as the super user".into(), user: name_of(unsafe { libc::getuid() }).unwrap_or_default(), reply: rtx });
            eprintln!("polkit demo answered: {:?}", rrx.recv_blocking());
        });
        return;
    }
    if std::env::var("MONOLITH_POLKIT").is_ok_and(|v| v == "off") { return; }
    std::thread::spawn(move || {
        let conn = loop {
            match zbus::blocking::connection::Builder::system().and_then(|b| b.serve_at(PATH, Agent { tx: tx.clone() })).and_then(|b| b.build()) {
                Ok(c) => break c,
                Err(_) => std::thread::sleep(std::time::Duration::from_secs(30)),
            }
        };
        let locale = locale_for(&crate::i18n::lang(), |k| std::env::var(k).ok());
        // (polkit started again, updated say, knows no agent any more: told again then. No password was asked
        // for till the shell was restarted)
        const POLKIT: &str = "org.freedesktop.PolicyKit1";
        let dbus = zbus::blocking::fdo::DBusProxy::new(&conn).ok();
        let mut owners = dbus.as_ref().and_then(|d| d.receive_name_owner_changed_with_args(&[(0, POLKIT)]).ok());
        loop {
        let started = std::time::Instant::now();
        loop {
            let mut d: HashMap<&str, Value> = HashMap::new();
            let subject = match std::env::var("XDG_SESSION_ID") {
                Ok(id) if !id.is_empty() => { d.insert("session-id", Value::from(id)); "unix-session" }
                _ => {
                    // (no session id: this process, as polkit knows processes)
                    let start: u64 = std::fs::read_to_string("/proc/self/stat").ok().and_then(|s| s.rsplit(')').next()?.split_whitespace().nth(19)?.parse().ok()).unwrap_or(0);
                    d.insert("pid", Value::from(std::process::id()));
                    d.insert("start-time", Value::from(start));
                    "unix-process"
                }
            };
            let r = conn.call_method(Some("org.freedesktop.PolicyKit1"), "/org/freedesktop/PolicyKit1/Authority", Some("org.freedesktop.PolicyKit1.Authority"),
                "RegisterAuthenticationAgent", &((subject, d), locale.as_str(), PATH));
            if r.is_ok() { break; }
            // (often at first: the shell switched from lets go of the session a moment later)
            std::thread::sleep(std::time::Duration::from_secs(if started.elapsed().as_secs() < 120 { 5 } else { 30 }));
        }
        // (kept: the connection serves the agent for as long as the shell runs)
        let owner = dbus.as_ref().and_then(|d| d.get_name_owner(zbus::names::BusName::try_from(POLKIT).ok()?).ok()).map(|o| o.to_string());
        let mut again = false;
        if let Some(it) = owners.as_mut() {
            for s in it {
                if s.args().is_ok_and(|a| a.new_owner().as_ref().is_some_and(|o| Some(o.as_str()) != owner.as_deref())) { again = true; break; }
            }
        }
        if !again { loop { std::thread::park(); let _ = &conn; } }
        }
    });
}

/// polkit's helper, where the distribution keeps it (only there: the password goes to it, so no
/// setting or environment variable can name another program)
/// (NixOS: its setuid copy in /run/wrappers, the only one that can check a password there)
fn helper_path() -> Option<String> {
    ["/run/wrappers/bin/polkit-agent-helper-1", "/usr/lib/polkit-1/polkit-agent-helper-1", "/usr/libexec/polkit-agent-helper-1", "/usr/lib64/polkit-1/polkit-agent-helper-1", "/usr/libexec/polkit-1/polkit-agent-helper-1"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).map(String::from)
}

/// the password checked by polkit's helper (on a thread): it says SUCCESS or FAILURE, and tells
/// polkit itself; what PAM says on the way comes back as the failure's words
pub fn check(user: String, cookie: String, password: String, tx: Sender<Ev>) {
    // (wiped from memory when this is done with it, whatever happens)
    let password = crate::secure::Secret(password);
    std::thread::spawn(move || {
        let password = &password.0;
        if std::env::var_os("MONOLITH_POLKIT_DEMO").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = (&user, password);
            let _ = tx.send(Ev::Done { cookie, result: Err("That password didn't work (demo: nothing was checked)".into()) });
            return;
        }
        let result = (|| -> Result<(), String> {
            // (polkit 126 and newer, on systemd: the helper isn't setuid any more and runs as a
            // service behind this socket; spawned, it said "Incorrect permissions … needs to be
            // setuid root" and every request failed (CachyOS). The user's name, then the cookie,
            // then the same conversation; polkit's own agent does the same, and falls back as here)
            const SOCKET: &str = "/run/polkit/agent-helper.socket";
            let (mut input, out, mut child): (Box<dyn Write>, Box<dyn std::io::Read>, Option<std::process::Child>) =
                match std::path::Path::new(SOCKET).exists().then(|| std::os::unix::net::UnixStream::connect(SOCKET)) {
                    Some(Ok(sock)) => {
                        let rd = sock.try_clone().map_err(|e| e.to_string())?;
                        let mut w: Box<dyn Write> = Box::new(sock);
                        writeln!(w, "{user}").map_err(|e| e.to_string())?;
                        (w, Box::new(rd), None)
                    }
                    _ => {
                        let path = helper_path().ok_or("polkit's helper isn't installed")?;
                        let mut c = Command::new(path).arg(&user).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
                        let i: Box<dyn Write> = Box::new(c.stdin.take().ok_or("no helper input")?);
                        let o: Box<dyn std::io::Read> = Box::new(c.stdout.take().ok_or("no helper output")?);
                        (i, o, Some(c))
                    }
                };
            let done = |c: &mut Option<std::process::Child>, kill: bool| if let Some(c) = c { if kill { let _ = c.kill(); } let _ = c.wait(); };
            writeln!(input, "{cookie}").map_err(|e| e.to_string())?;
            input.flush().map_err(|e| e.to_string())?;
            let out = BufReader::new(out);
            let mut said = String::new();
            let mut answered = false;
            for line in out.lines() {
                let Ok(l) = line else { break };
                if l.starts_with("PAM_PROMPT_ECHO_OFF") || l.starts_with("PAM_PROMPT_ECHO_ON") {
                    // (one password per try: a second prompt is a step this dialog can't answer)
                    if answered { done(&mut child, true); child = None; break; }
                    answered = true;
                    writeln!(input, "{password}").map_err(|e| e.to_string())?;
                    input.flush().map_err(|e| e.to_string())?;
                } else if let Some(m) = l.strip_prefix("PAM_ERROR_MSG ").or_else(|| l.strip_prefix("PAM_TEXT_INFO ")) {
                    said = m.trim().to_string();
                } else if l.trim() == "SUCCESS" { done(&mut child, false); return Ok(()); }
                else if l.trim() == "FAILURE" { break; }
            }
            done(&mut child, false);
            Err(if said.is_empty() { "That password didn't work".into() } else { said })
        })();
        let _ = tx.send(Ev::Done { cookie, result });
    });
}

/// the request being answered, and the ones waiting
pub struct Request { pub cookie: String, pub action: String, pub message: String, pub user: String, pub reply: async_channel::Sender<bool> }

#[derive(Default)]
pub struct Queue { pub now: Option<Request>, pub waiting: VecDeque<Request>, pub typed: String, pub error: String, pub busy: bool, pub shake: Option<std::time::Instant> }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Cancel, Go }

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the dialog's height for this request
pub fn height(p: &mut Painter, q: &Queue) -> u32 {
    let lines = q.now.as_ref().map_or(1, |r| crate::netpage::balanced(p, &r.message, 13.0, (W - 32) as f32).len());
    (16.0 + 44.0 + 12.0 + lines as f32 * 17.0 + 12.0 + 52.0 + if q.error.is_empty() { 0.0 } else { 12.0 + 15.0 } + 12.0 + 42.0 + 16.0) as u32
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, q: &Queue, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let Some(r) = &q.now else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let accent = p.colors.accent;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    // (shaken after a wrong password)
    let dx = q.shake.filter(|_| crate::draw::animations_on()).map_or(0.0, |t| { let k = (t.elapsed().as_secs_f32() / 0.42).min(1.0); (k * std::f32::consts::PI * 6.0).sin() * 12.0 * (1.0 - k) });
    let hair = p.colors.hair;
    Painter::outlined(&mut pm, dx * s, 0.0, wf * s, hf * s, 18.0 * s, p.colors.card(), s, crate::draw::rim(hair, p.colors.card()));
    crate::finish::glass_pane(&mut pm, (dx + 1.0) * s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s);
    let (x0, cw) = (16.0 + dx, wf - 32.0);
    let mut y = 16.0;
    Painter::pill(&mut pm, x0 * s, y * s, 44.0 * s, 44.0 * s, 14.0 * s, accent);
    glyph_f(p, &mut pm, "admin_panel_settings", x0 + 22.0, y + 22.0, 25.0, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
    p.text_k(&mut pm, "Authentication needed", (x0 + 56.0) * s, (y + 13.0) * s, 16.0 * s, text, 5);
    p.text_k(&mut pm, &r.action, (x0 + 56.0) * s, (y + 32.0) * s, 11.0 * s, sub, 0);
    y += 44.0 + 12.0;
    for l in crate::netpage::balanced(p, &r.message, 13.0 * s, cw * s) { p.text_k(&mut pm, &l, x0 * s, (y + 8.5) * s, 13.0 * s, text, 0); y += 17.0; }
    y += 12.0;
    Painter::pill(&mut pm, x0 * s, y * s, cw * s, 52.0 * s, 10.0 * s, p.colors.m("surface_container_high", (26, 26, 26), 1.0));
    let mid = y + 26.0;
    // (each dot arrives as it's typed: typed.rs)
    let tid = crate::draw::mid("typed-admin", 0);
    let end = p.typed(&mut pm, tid, &"•".repeat(q.typed.chars().count().min(40)), (x0 + 18.0) * s, mid * s, 15.0 * s, text, 0) / s;
    let ha = crate::typed::hint(tid, q.typed.is_empty());
    if ha > 0.01 { p.text_k(&mut pm, &crate::i18n::trf("{}'s password", &[&r.user]), (x0 + 18.0) * s, mid * s, 15.0 * s, crate::typed::faded(sub, ha), 0); }
    if !q.busy { Painter::pill(&mut pm, (end + 1.0) * s, (mid - 10.0) * s, 1.5 * s, 20.0 * s, 0.0, text); }
    y += 52.0;
    if !q.error.is_empty() { y += 12.0; p.text_k(&mut pm, &q.error, x0 * s, (y + 7.0) * s, 11.0 * s, danger, 0); y += 15.0; }
    y += 12.0;
    let mut hits = Vec::new();
    // (each button as wide as its word needs in the language spoken: "Έλεγχος ταυτότητας" filled
    // the 130 from edge to edge. The wider of its two words, so it stays as it is while checking)
    let gw = ["Checking…", "Authenticate"].iter().map(|l| p.width_k(l, 13.0 * s, 5) / s + 36.0).fold(130.0f32, f32::max).min(cw * 0.6);
    let nw = (p.width_k("Cancel", 13.0 * s, 0) / s + 36.0).max(110.0).min(cw - gw - 8.0);
    let gx = x0 + cw - gw;
    let cx = gx - 8.0 - nw;
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let ctl = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    Painter::pill(&mut pm, cx * s, y * s, nw * s, 42.0 * s, 10.0 * s, if hover == Some(Hit::Cancel) { ctl } else { high });
    let tw = p.width_k("Cancel", 13.0 * s, 0) / s;
    p.text_k(&mut pm, "Cancel", (cx + (nw - tw) / 2.0) * s, (y + 21.0) * s, 13.0 * s, text, 0);
    hits.push((cx, y, nw, 42.0, Hit::Cancel));
    Painter::pill(&mut pm, gx * s, y * s, gw * s, 42.0 * s, 10.0 * s, alpha(accent, if q.busy { 0.6 } else { 1.0 }));
    let label = if q.busy { "Checking…" } else { "Authenticate" };
    let tw = p.width_k(label, 13.0 * s, 5) / s;
    p.text_k(&mut pm, label, (gx + (gw - tw) / 2.0) * s, (y + 21.0) * s, 13.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0), 5);
    hits.push((gx, y, gw, 42.0, Hit::Go));
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}


/// the language polkit writes its own sentences in ("Authentication is required to mount…"): the
/// system's locale when that is the language the shell speaks, else the shell's own. It was LANG
/// alone: with the language picked in Settings, or set by LC_MESSAGES, the prompt's window was
/// in that language and polkit's sentence in English (#129)
fn locale_for(lang: &str, env: impl Fn(&str) -> Option<String>) -> String {
    let sys = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| env(k)).find(|v| !v.is_empty() && v != "C" && v != "POSIX");
    let want = lang.replace('-', "_");
    let two = |s: &str| s.split(['_', '.', '@']).next().unwrap_or("").to_lowercase();
    match sys { Some(s) if two(&s) == two(&want) => s, _ if want.is_empty() => "en_US.UTF-8".into(), _ => want }
}

#[cfg(test)]
mod tests {
    #[test]
    fn polkit_is_told_the_language_the_shell_speaks() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string());
        // (the system's own locale when it is that language: its country and writing kept)
        assert_eq!(super::locale_for("es", env(&[("LANG", "es_CO.UTF-8")])), "es_CO.UTF-8");
        assert_eq!(super::locale_for("es", env(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "es_ES.UTF-8")])), "es_ES.UTF-8");
        // (Spanish picked in Settings on an English system)
        assert_eq!(super::locale_for("es", env(&[("LANG", "en_US.UTF-8")])), "es");
        assert_eq!(super::locale_for("zh-CN", env(&[("LANG", "C")])), "zh_CN");
        assert_eq!(super::locale_for("en", env(&[])), "en");
        assert_eq!(super::locale_for("", env(&[])), "en_US.UTF-8");
    }
    /// the socket polkit 126+ uses (systemd): run inside a sandbox with a stand-in helper at
    /// /run/polkit/agent-helper.socket (it wants "user", "cookie", the password "right")
    #[test]
    #[ignore]
    fn the_password_goes_through_polkits_socket() {
        for (pw, ok) in [("right", true), ("wrong", false)] {
            let (tx, rx) = calloop::channel::channel();
            let mut lp = calloop::EventLoop::<Option<Result<(), String>>>::try_new().unwrap();
            lp.handle().insert_source(rx, |e, _, got| if let calloop::channel::Event::Msg(super::Ev::Done { cookie, result }) = e { assert_eq!(cookie, "cookie"); *got = Some(result); }).unwrap();
            super::check("user".into(), "cookie".into(), pw.into(), tx);
            let mut got = None;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while got.is_none() && std::time::Instant::now() < until { lp.dispatch(std::time::Duration::from_millis(100), &mut got).unwrap(); }
            let result = got.expect("no answer");
            assert_eq!(result.is_ok(), ok, "{result:?}");
        }
    }
}
