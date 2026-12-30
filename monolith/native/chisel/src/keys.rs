//! The key that starts and stops it: a shortcut of the desktop's while Chisel is open, so a single
//! key (Z) can be one too, and is every other app's again when Chisel closes.
//!
//! Hyprland and sway are asked by their own commands; X11 gives the key to whoever asks for it.
//! On Monolith's other desktops (Bedrock, niri and the rest) Monolith keeps the shortcuts, and is
//! asked. Elsewhere an app can't take a key: `chisel toggle` goes on a shortcut there.

use crate::Order;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;

/// a key as it's kept and shown: "Z", "Ctrl+Shift+F6"
#[derive(Clone, PartialEq, Debug)]
pub struct Key { ctrl: bool, alt: bool, shift: bool, key: egui::Key }

impl Key {
    pub fn of(key: egui::Key, m: egui::Modifiers) -> Option<Key> { sym(key)?; Some(Key { ctrl: m.ctrl, alt: m.alt, shift: m.shift, key }) }
    pub fn read(t: &str) -> Option<Key> {
        let mut parts: Vec<&str> = t.split('+').collect();
        let key = egui::Key::from_name(parts.pop()?)?;
        let has = |n: &str| parts.contains(&n);
        parts.iter().all(|p| ["Ctrl", "Alt", "Shift"].contains(p)).then_some(())?;
        sym(key)?;
        Some(Key { ctrl: has("Ctrl"), alt: has("Alt"), shift: has("Shift"), key })
    }
    pub fn name(&self) -> String {
        let mut s = String::new();
        for (on, n) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] { if on { s += n; } }
        s + self.key.name()
    }
    /// used for typing by itself: it's let go while a number is typed in Chisel
    pub fn types(&self) -> bool { !self.ctrl && !self.alt && !(egui::Key::F1..=egui::Key::F35).contains(&self.key) }
    /// X's numbers for its modifiers (Hyprland counts them the same way)
    fn mask(&self) -> u16 { self.shift as u16 | (self.ctrl as u16) << 2 | (self.alt as u16) << 3 }
}

/// its name as the desktops know it (xkb's), and X's number for it; None: no key for this
fn sym(k: egui::Key) -> Option<(String, u32)> {
    use egui::Key as K;
    let n = k.name();
    let c = n.chars().next()?;
    if n.len() == 1 && c.is_ascii_alphanumeric() { let c = c.to_ascii_lowercase(); return Some((c.to_string(), c as u32)); }
    if (K::F1..=K::F12).contains(&k) { let i: u32 = n[1..].parse().ok()?; return Some((n.to_string(), 0xffbd + i)); }
    let (t, v) = match k {
        K::Space => ("space", 0x20), K::Tab => ("Tab", 0xff09), K::Insert => ("Insert", 0xff63), K::Home => ("Home", 0xff50), K::End => ("End", 0xff57),
        K::PageUp => ("Page_Up", 0xff55), K::PageDown => ("Page_Down", 0xff56), K::Minus => ("minus", 0x2d), K::Equals => ("equal", 0x3d),
        K::Comma => ("comma", 0x2c), K::Period => ("period", 0x2e), K::Slash => ("slash", 0x2f), K::Backslash => ("backslash", 0x5c),
        K::Semicolon => ("semicolon", 0x3b), K::Quote => ("apostrophe", 0x27), K::Backtick => ("grave", 0x60),
        K::OpenBracket => ("bracketleft", 0x5b), K::CloseBracket => ("bracketright", 0x5d),
        _ => return None,
    };
    Some((t.to_string(), v))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Hyprland, Sway, X11, Monolith }
/// how this desktop gives a key to an app (None: it doesn't)
pub fn way() -> Option<Way> {
    let has = |n: &str| std::env::var_os(n).is_some_and(|v| !v.is_empty());
    if has("HYPRLAND_INSTANCE_SIGNATURE") { return Some(Way::Hyprland); }
    if has("SWAYSOCK") { return Some(Way::Sway); }
    if has("DISPLAY") && !has("WAYLAND_DISPLAY") { return Some(Way::X11); }
    monolith().map(|_| Way::Monolith)
}
/// Monolith's command, while its shell runs here (it keeps the keys of the desktop it runs on)
fn monolith() -> Option<std::path::PathBuf> {
    let run = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !run.join("monolith-native.sock").exists() { return None; }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    dirs.into_iter().chain(home.map(|h| h.join(".local/bin"))).map(|d| d.join("monolith")).find(|p| p.is_file())
}

/// the key while it's Chisel's; dropped, it's everybody's again
pub enum Held { Asked(Child), #[allow(dead_code)] /** kept: dropping it lets the key go */ X(x::Grab) }
impl Drop for Held {
    fn drop(&mut self) { if let Held::Asked(c) = self { drop(c.stdin.take()); let _ = c.wait(); } }
}

const TAKEN: &str = "Your desktop uses that key for something else";
const NOT: &str = "The desktop didn't take that key";

/// the key taken. Err: why it can't be
pub fn hold(k: &Key, way: Way, tell: Sender<Order>, wake: impl Fn() + Send + 'static) -> Result<Held, &'static str> {
    let (name, num) = sym(k.key).ok_or(NOT)?;
    let me = std::env::current_exe().map_err(|_| NOT)?;
    // (the shell runs it: a folder with a space or a quote in its name is still one word)
    let run = format!("'{}' toggle", me.to_string_lossy().replace('\'', "'\\''"));
    let mods: Vec<&str> = [(k.ctrl, "Ctrl"), (k.alt, "Alt"), (k.shift, "Shift")].iter().filter(|m| m.0).map(|m| m.1).collect();
    match way {
        Way::X11 => x::grab(num, k.mask(), tell, wake).map(Held::X),
        Way::Monolith => {
            let m = monolith().ok_or(NOT)?;
            let m = m.to_string_lossy();
            let keys = [&mods[..], &[name.as_str()]].concat().join("+");
            // (it answers in a word: ok, or taken when a shortcut of yours has that key)
            match said(&m, &["chisel", "key", "take", &keys]).as_deref().map(str::trim) {
                Some("ok") => after(&[&m, "chisel", "key", "give", &keys]),
                Some("taken") => Err(TAKEN),
                _ => Err(NOT),
            }
        }
        Way::Hyprland => {
            if hypr_has(&said("hyprctl", &["binds", "-j"]).ok_or(NOT)?, &name, k.mask()) { return Err(TAKEN); }
            let keys = [&mods[..], &[name.as_str()]].concat().join(" + ");
            // (its config is Lua or the older kind; each kind only knows its own way of asking)
            let q = |t: &str| serde_json::to_string(t).unwrap_or_default();
            let lua = said("hyprctl", &["eval", &format!("hl.bind({}, hl.dsp.exec_cmd({}))", q(&keys), q(&run))]).is_some_and(|t| t.trim() == "ok");
            if lua { return after(&["hyprctl", "eval", &format!("hl.unbind({})", q(&keys))]); }
            let old = format!("{},{name}", mods.join(" "));
            if said("hyprctl", &["keyword", "bind", &format!("{old},exec,{run}")]).is_none_or(|t| t.trim() != "ok") { return Err(NOT); }
            after(&["hyprctl", "keyword", "unbind", &old])
        }
        Way::Sway => {
            let conf: serde_json::Value = serde_json::from_str(&said("swaymsg", &["-r", "-t", "get_config"]).ok_or(NOT)?).map_err(|_| NOT)?;
            if sway_has(conf["config"].as_str().unwrap_or(""), &name, &mods) { return Err(TAKEN); }
            let keys = [&mods[..], &[name.as_str()]].concat().join("+");
            if said("swaymsg", &["--", &format!("bindsym --no-repeat --to-code {keys} exec {run}")]).is_none() { return Err(NOT); }
            after(&["swaymsg", "--", &format!("unbindsym --to-code {keys}")])
        }
    }
}

/// what a program answered (None: it isn't there, or it failed)
fn said(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
/// a small helper that waits for Chisel to end, however it does, and gives the key back: left
/// behind by a crash, a Z was no app's any more until the next login
fn after(undo: &[&str]) -> Result<Held, &'static str> {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new("sh");
    c.args(["-c", "read -r x; exec \"$@\"", "chisel-key"]).args(undo).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    match c.spawn() {
        Ok(c) => Ok(Held::Asked(c)),
        Err(_) => { said(undo[0], &undo[1..]); Err(NOT) }
    }
}
fn hypr_has(binds: &str, name: &str, mask: u16) -> bool {
    let v: serde_json::Value = serde_json::from_str(binds).unwrap_or_default();
    v.as_array().into_iter().flatten().any(|b| b["submap"].as_str().unwrap_or("").is_empty() && b["modmask"].as_u64() == Some(mask as u64) && b["key"].as_str().is_some_and(|k| k.eq_ignore_ascii_case(name)))
}
fn sway_has(conf: &str, name: &str, mods: &[&str]) -> bool {
    let norm = |t: &str| {
        let mut v: Vec<String> = t.split('+').map(|p| match p.to_lowercase().as_str() { "control" => "ctrl".into(), "mod1" => "alt".into(), p => p.to_string() }).collect();
        v.sort();
        v
    };
    let mine = norm(&[mods, &[name]].concat().join("+"));
    conf.lines().filter_map(|l| l.trim().strip_prefix("bindsym ")).filter_map(|l| l.split_whitespace().find(|w| !w.starts_with("--"))).any(|k| norm(k) == mine)
}

mod x {
    use super::{NOT, Order, Sender, TAKEN};
    use std::os::fd::AsRawFd;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};

    /// (its connection closed, X gives the key back: at a crash as well)
    pub struct Grab { stop: Arc<AtomicBool>, th: Option<std::thread::JoinHandle<()>> }
    impl Drop for Grab { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); if let Some(t) = self.th.take() { let _ = t.join(); } } }

    pub fn grab(sym: u32, mask: u16, tell: Sender<Order>, wake: impl Fn() + Send + 'static) -> Result<Grab, &'static str> {
        let (c, n) = x11rb::connect(None).map_err(|_| NOT)?;
        let (root, lo, hi) = { let s = c.setup(); (s.roots[n].root, s.min_keycode, s.max_keycode) };
        let map = c.get_keyboard_mapping(lo, hi - lo + 1).map_err(|_| NOT)?.reply().map_err(|_| NOT)?;
        let per = (map.keysyms_per_keycode as usize).max(1);
        let code = map.keysyms.chunks(per).position(|k| k.contains(&sym)).ok_or(NOT)? as u8 + lo;
        // (Caps Lock and Num Lock on or off: X counts them as other keys)
        for lock in [0u16, 2, 16, 18] {
            c.grab_key(true, root, ModMask::from(mask | lock), code, GrabMode::ASYNC, GrabMode::ASYNC).map_err(|_| NOT)?.check().map_err(|_| TAKEN)?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let th = std::thread::spawn(move || {
            // (held down, X sends it let go and pressed again at the same moment, over and over)
            let mut up = None;
            while !s.load(Ordering::Relaxed) {
                match c.poll_for_event() {
                    Ok(Some(Event::KeyPress(e))) => { if up != Some(e.time) && tell.send(Order::Toggle).is_ok() { wake(); } }
                    Ok(Some(Event::KeyRelease(e))) => up = Some(e.time),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        let mut p = libc::pollfd { fd: c.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 };
                        unsafe { libc::poll(&mut p, 1, 100); }
                    }
                    Err(_) => return,
                }
            }
        });
        Ok(Grab { stop, th: Some(th) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key as K, Modifiers};
    #[test]
    fn a_key_is_kept_and_read_back() {
        for (k, m, t) in [(K::Z, Modifiers::NONE, "Z"), (K::F6, Modifiers::CTRL | Modifiers::SHIFT, "Ctrl+Shift+F6"), (K::Num1, Modifiers::ALT, "Alt+1"), (K::Space, Modifiers::NONE, "Space")] {
            let k = Key::of(k, m).unwrap();
            assert_eq!(k.name(), t);
            assert_eq!(Key::read(t), Some(k));
        }
        assert!(Key::read("").is_none() && Key::read("Ctrl+").is_none() && Key::read("Hyper+Z").is_none() && Key::of(K::Escape, Modifiers::NONE).is_none());
        assert!(Key::read("Z").unwrap().types() && Key::read("Shift+1").unwrap().types() && !Key::read("F6").unwrap().types() && !Key::read("Ctrl+Z").unwrap().types());
        assert_eq!((sym(K::Z), sym(K::F1), sym(K::F12)), (Some(("z".into(), 0x7a)), Some(("F1".into(), 0xffbe)), Some(("F12".into(), 0xffc9))));
    }
    #[test]
    fn a_key_of_yours_is_left_alone() {
        let b = r#"[{"modmask":0,"key":"F6","submap":""},{"modmask":64,"key":"Z","submap":""},{"modmask":0,"key":"X","submap":"resize"}]"#;
        assert!(hypr_has(b, "F6", 0) && hypr_has(b, "f6", 0) && !hypr_has(b, "z", 0) && !hypr_has(b, "x", 0) && !hypr_has(b, "F6", 4));
        let s = "set $mod Mod4\nbindsym $mod+z kill\n  bindsym --to-code Control+F6 exec x\nbindsym z exec y\n";
        assert!(sway_has(s, "z", &[]) && sway_has(s, "F6", &["Ctrl"]) && !sway_has(s, "F6", &[]) && !sway_has(s, "x", &[]));
    }
}
