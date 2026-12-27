//! From one desktop (window manager) to another without logging out: Settings → Extras → Other
//! desktops, `monolith switch NAME`. You're asked first, in a window of its own (main.rs draws it
//! as About this computer's). Then your windows are closed the way their ✕ does, so an app with
//! something unsaved can ask; once they're gone a note is left for the login (relay.sh: it started
//! this desktop and starts the next one in its place), and this desktop ends. On the other side
//! your apps are opened again, on the workspaces they were on.
//!
//! A login that started its desktop directly (niri's own entry on the login screen) can't do that:
//! the login screen comes back once, with the desktop picked there.

use serde_json::{json, Value};
use tiny_skia::{Color, PixmapMut};

use crate::aboutwin::Hit as WinHit;
use crate::draw::{mid, Motion, Painter, OUT_CUBIC};

pub const W: u32 = 460;
pub const NAMES: [&str; 7] = ["bedrock", "niri", "hyprland", "sway", "mango", "driftwm", "umbriel"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit { Go, Stay, Reopen, Setup }

/// how far the other desktop is: Monolith is on it, it's there without, it isn't installed
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Have { Ready, New, Missing }

/// how this login goes on: in place; by the login screen, as it began before it could (Bedrock,
/// updated since); by the login screen each time
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way { Here, NextTime, Login }

pub struct Ask {
    pub to: String,
    pub have: Have,
    pub way: Way,
    pub reopen: bool,
    /// the apps with windows open: their id and how many
    pub apps: Vec<(String, usize)>,
}

fn state_dir() -> std::path::PathBuf {
    let base = std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(base).join("monolith")
}
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
pub fn name(k: &str) -> &'static str { crate::pages::wm_name(k) }

pub fn way() -> Way {
    if std::env::var_os("MONOLITH_RELAY").is_some_and(|v| !v.is_empty()) && std::env::var_os("XDG_RUNTIME_DIR").is_some() { return Way::Here; }
    let home = std::env::var("HOME").unwrap_or_default();
    let fresh = crate::umbriel::bedrock() && std::fs::read_to_string(format!("{home}/.local/bin/start-bedrock")).is_ok_and(|t| t.contains("relay.sh"));
    if fresh { Way::NextTime } else { Way::Login }
}

/// what Monolith can do on the desktop you're on and not on that one (from what each offers)
fn lacks(from: &str, to: &str) -> Vec<&'static str> {
    let keys = |k: &str| matches!(k, "bedrock" | "hyprland" | "umbriel");
    let mut v = Vec::new();
    if to == "sway" { v.push("Blur, shadows and round corners need SwayFX."); }
    if to == "driftwm" { v.push("Bookmarks take the workspaces' place, and mouse buttons can't be shortcuts."); }
    if keys(from) && !keys(to) { v.push("Shortcuts that apps set up for the whole desktop don't work there."); }
    v
}

/// a window asked to close, as its ✕ does, on whichever desktop this is
pub fn close_window(id: u64) {
    if crate::hypr::here() { crate::hypr::close_window(id); }
    else if crate::mango::here() { crate::mango::close_window(id); }
    else if crate::drift::here() { crate::drift::close_window(id); }
    else if crate::umbriel::here() { crate::umbriel::close_window(id); }
    else if crate::sway::here() { crate::sway::close_window(id); }
    else { crate::reap::bg(std::process::Command::new("niri").args(["msg", "action", "close-window", "--id", &id.to_string()]).spawn()); }
}

// ── the window ──

fn texts(a: &Ask) -> Vec<(String, bool)> {
    let (to, from) = (name(&a.to), name(crate::carry::desktop()));
    let t = |s: &str, f: &[&dyn std::fmt::Display]| crate::i18n::trf(s, f);
    let mut v = Vec::new();
    let picks = login_picks() == Picks::Yes;
    let why = crate::i18n::tr(if login_picks() == Picks::Old { "Monolith's login screen here is an older copy that can't have it picked for you (`monolith login-theme` brings it up to date)." } else { "the login screen here isn't Monolith's, so it can't be picked for you." });
    match a.have {
        Have::Missing => v.push((t("{} isn't installed yet. A terminal opens, installs it and sets Monolith up on it, then you're asked again.", &[&to]), false)),
        Have::New => v.push((t("{} is installed, but Monolith isn't on it yet. A terminal opens and sets it up (its config is backed up first), then you're asked again.", &[&to]), false)),
        Have::Ready => {
            v.push((match a.way {
                Way::Here => t("{} starts right here: no login screen, no password. The screen goes black for a moment.", &[&to]),
                Way::NextTime if picks => t("This login began before Monolith was updated, so this once you'll see the login screen, with {} picked on it. After that it goes straight there.", &[&to]),
                Way::Login if picks => t("{} was started by the login screen itself, so you'll see that once more, with {} picked on it.", &[&from, &to]),
                // (the owner's PC, 26 December: logged out, and the login screen had the old desktop
                // picked. Its files were root's copy from before it could be told)
                Way::NextTime => t("This login began before Monolith was updated, so this once you'll see the login screen. Pick {} there yourself: {} After that it goes straight there.", &[&to, &why]),
                Way::Login => t("{} was started by the login screen itself, so you'll see that once more. Pick {} there yourself: {}", &[&from, &to, &why]),
            }, false));
            let l: Vec<&str> = lacks(crate::carry::desktop(), &a.to).into_iter().map(crate::i18n::tr).collect();
            if !l.is_empty() { v.push((l.join(" "), true)); }
        }
    }
    v
}

fn faint(mut c: Color, k: f32) -> Color { c.set_alpha((c.alpha() * k).clamp(0.0, 1.0)); c }
fn lines(p: &mut Painter, t: &str, px: f32, s: f32) -> Vec<String> { crate::pages::wrap(p, t, px * s, (W as f32 - 64.0) * s) }

/// how tall it is
pub fn height(p: &mut Painter, a: &Ask) -> u32 {
    let mut h = 158.0;
    for (t, _) in texts(a) { h += lines(p, &t, 13.0, 1.0).len() as f32 * 19.0 + 8.0; }
    if a.have == Have::Ready {
        if !a.apps.is_empty() { h += 8.0 + 64.0 + 8.0 + 52.0; }
        if a.way == Way::Login && !crate::helper::packaged() { h += 48.0; }
    }
    (h + 84.0) as u32
}

/// the window; where its buttons are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, a: &Ask, hover: Option<WinHit>, mo: &mut Motion) -> Vec<(f32, f32, f32, f32, WinHit)> {
    let mut hits = Vec::new();
    mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent, frame, hair) = (c.text, c.accent, c.frame(), c.hair);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let ink = c.m("on_primary", (0, 0, 0), 1.0);
    let r = crate::draw::theme_corner(80.0, 12.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, frame, ow.max(1.0), crate::draw::rim(if ow > 0.0 { oc } else { hair }, frame), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);

    // from → to: the desktops' logos
    let px = (56.0 * s).round() as u32;
    for (k, x) in [(crate::carry::desktop(), wl / 2.0 - 84.0), (a.to.as_str(), wl / 2.0 + 28.0)] {
        if let Some(pic) = crate::pages::logo_pic(k, px) { crate::draw::blit_over(&mut pm, &pic.as_ref(), (x * s).round() as i32, (28.0 * s).round() as i32, None); }
    }
    crate::cc::glyph_f(p, &mut pm, "arrow_forward", wl / 2.0, 56.0, 24.0, sub, s, false);
    let title = crate::i18n::trf(match a.have { Have::Ready => "Switch to {}?", Have::New => "Set up {}?", Have::Missing => "Install {}?" }, &[&name(&a.to)]);
    let title = p.fit(&title, 20.0 * s, 5, (wl - 56.0) * s);
    let tw = p.width_k(&title, 20.0 * s, 5);
    p.text_k(&mut pm, &title, (wl * s - tw) / 2.0, 118.0 * s, 20.0 * s, text, 5);

    let mut y = 150.0;
    for (t, dim) in texts(a) {
        for l in lines(p, &t, 13.0, s) {
            let lw = p.width_k(&l, 13.0 * s, 0);
            p.text_k(&mut pm, &l, (wl * s - lw) / 2.0, (y + 9.5) * s, 13.0 * s, if dim { sub } else { text }, 0);
            y += 19.0;
        }
        y += 8.0;
    }
    if a.have == Have::Ready {
        if !a.apps.is_empty() {
            // the apps that close first
            y += 8.0;
            let n: usize = a.apps.iter().map(|x| x.1).sum();
            let t = if n == 1 { crate::i18n::tr("1 window closes first; it can ask you to save").to_string() } else { crate::i18n::trf("{} windows close first; an app can ask you to save", &[&n]) };
            let t = p.fit(&t, 12.0 * s, 0, (wl - 56.0) * s);
            let lw = p.width_k(&t, 12.0 * s, 0);
            p.text_k(&mut pm, &t, (wl * s - lw) / 2.0, (y + 8.0) * s, 12.0 * s, sub, 0);
            let show = a.apps.len().min(9);
            let iw = 32.0 + 10.0;
            let mut x = wl / 2.0 - (show as f32 * iw - 10.0) / 2.0;
            let ipx = (32.0 * s).round() as u32;
            for (id, _) in a.apps.iter().take(show) {
                let icon = crate::launcher::desktop_icon(id).unwrap_or_else(|| id.clone());
                match crate::pages::app_icon(p, &icon, ipx) {
                    Some(pic) => crate::draw::blit_over(&mut pm, &pic, (x * s).round() as i32, ((y + 24.0) * s).round() as i32, None),
                    None => crate::cc::glyph_f(p, &mut pm, "select_window", x + 16.0, y + 40.0, 26.0, sub, s, false),
                }
                x += iw;
            }
            y += 64.0 + 8.0;
            // opened again there?
            let hk = mo.to(mid("wmre", 0), (hover == Some(WinHit::Switch(Hit::Reopen))) as u8 as f32, 150.0, OUT_CUBIC);
            Painter::pill(&mut pm, 28.0 * s, y * s, (wl - 56.0) * s, 44.0 * s, 12.0 * s, crate::draw::lerp(faint(highest, 0.6), highest, hk));
            let t = p.fit("Open my apps again there", 13.0 * s, 5, (wl - 56.0 - 90.0) * s);
            p.text_k(&mut pm, &t, 44.0 * s, (y + 22.0) * s, 13.0 * s, text, 5);
            let k = mo.to(mid("wmre", 1), a.reopen as u8 as f32, 220.0, OUT_CUBIC);
            let (sx, sy) = (wl - 28.0 - 14.0 - 48.0, y + 8.0);
            Painter::pill(&mut pm, sx * s, sy * s, 48.0 * s, 28.0 * s, 14.0 * s, crate::draw::lerp(faint(text, 0.22), accent, k));
            let d = 14.0 + 6.0 * k;
            Painter::pill(&mut pm, (sx + 14.0 + 20.0 * k - d / 2.0) * s, (sy + 14.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, crate::draw::lerp(sub, ink, k));
            hits.push((28.0, y, wl - 56.0, 44.0, WinHit::Switch(Hit::Reopen)));
            y += 52.0;
        }
        if a.way == Way::Login && !crate::helper::packaged() {
            let label = "Skip the login screen from now on";
            let bw = crate::prefs::button_w(p, label, "bolt", s);
            let hk = mo.to(mid("wmset", 0), (hover == Some(WinHit::Switch(Hit::Setup))) as u8 as f32, 150.0, OUT_CUBIC);
            crate::prefs::button(p, &mut pm, (wl - bw) / 2.0, y + 22.0, bw, label, "bolt", highest, text, hk, 0.0, s);
            hits.push(((wl - bw) / 2.0, y + 2.0, bw, 40.0, WinHit::Switch(Hit::Setup)));
        }
    }

    // Stay / Switch
    let by = hl - 42.0;
    let go = match a.have { Have::Ready => "Switch", Have::New => "Set up", Have::Missing => "Install" };
    let (sw, gw) = (crate::prefs::button_w(p, "Stay here", "", s), crate::prefs::button_w(p, go, "swap_horiz", s));
    let mut x = (wl - sw - gw - 10.0) / 2.0;
    for (label, icon, bw, hit, fill, on) in [("Stay here", "", sw, Hit::Stay, highest, text), (go, "swap_horiz", gw, Hit::Go, accent, ink)] {
        let hk = mo.to(mid("wmbtn", (hit == Hit::Go) as usize), (hover == Some(WinHit::Switch(hit))) as u8 as f32, 150.0, OUT_CUBIC);
        crate::prefs::button(p, &mut pm, x, by, bw, label, icon, fill, on, hk, 0.0, s);
        hits.push((x, by - 20.0, bw, 40.0, WinHit::Switch(hit)));
        x += bw + 10.0;
    }
    hits
}

// ── leaving ──

/// an app opened again on the other side
#[derive(Clone, Debug, PartialEq)]
pub struct Back { pub app: String, pub ws: u64, pub out: String }

/// the switch under way: the windows still open are waited for
pub struct Leaving { pub to: String, pub wins: Vec<u64>, pub back: Vec<Back>, pub since: std::time::Instant, pub asked: bool, pub gone: Option<std::time::Instant>, pub waiting: bool }

/// what the "still open" notification was answered: 1 switch anyway, 2 stay
pub static ANSWER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// some app is still open: said, with the two ways on. (As a notification: the app's own question
/// is on the screen, and a window over it would be in its way)
pub fn say_waiting(names: Vec<String>, to: &str) {
    let to = name(to);
    std::thread::spawn(move || {
        let o = std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical",
            "-A", &format!("go={}", crate::i18n::tr("Switch anyway")), "-A", &format!("stay={}", crate::i18n::tr("Stay here")),
            &crate::i18n::trf("Still open: {}", &[&names.join(", ")]),
            &crate::i18n::trf("It may be asking you to save something. Once it's closed, {} starts.", &[&to])]).output();
        let said = o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        ANSWER.store(match said.as_str() { "go" => 1, "stay" => 2, _ => 0 }, std::sync::atomic::Ordering::Relaxed);
    });
}

fn login_look() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("MONOLITH_LOGIN_DIR").unwrap_or_else(|_| "/var/lib/monolith/login".into())).join("theme.conf.user")
}
/// whether the login screen will have the next desktop picked: Monolith's is there and reads it;
/// there but a copy from before it could (root's files, brought up to date by an update or
/// `monolith login-theme`); or it isn't Monolith's
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picks { Yes, Old, No }
pub fn login_picks() -> Picks {
    let dirs: Vec<std::path::PathBuf> = match std::env::var_os("MONOLITH_SDDM_THEME_DIR") {
        Some(d) => vec![d.into()],
        None => ["/usr/share/sddm/themes/monolith", "/usr/local/share/sddm/themes/monolith", "/run/current-system/sw/share/sddm/themes/monolith"].iter().map(Into::into).collect(),
    };
    picks_of(login_look().is_file(), dirs.iter().find_map(|d| std::fs::read_to_string(d.join("Main.qml")).ok()).as_deref())
}
/// (`look`: the file it's told in is there; `theme`: the theme's page, when there is one)
pub fn picks_of(look: bool, theme: Option<&str>) -> Picks {
    match theme { Some(t) if look && t.contains("nextSession") => Picks::Yes, Some(_) => Picks::Old, None => Picks::No }
}
/// Monolith's login screen told which desktop to have picked (None: nothing any more)
fn tell_login(to: Option<&str>) {
    let f = login_look();
    let Ok(t) = std::fs::read_to_string(&f) else { return };
    let had = t.lines().any(|l| l.starts_with("nextSession="));
    if !had && to.is_none() { return; }
    let mut out: String = t.lines().filter(|l| !l.starts_with("nextSession=")).map(|l| format!("{l}\n")).collect();
    if let Some(k) = to { out += &format!("nextSession={k}\n"); }
    let tmp = f.with_extension("next");
    if std::fs::write(&tmp, out).is_ok() {
        // (the login screen reads it as another user, whatever this one's umask says)
        let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o644));
        let _ = std::fs::rename(&tmp, &f);
    }
}

/// the note for what comes next, left right before this desktop ends; false: it couldn't be
pub fn note(to: &str, back: &[Back]) -> bool {
    let from = crate::carry::desktop();
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let apps: Vec<Value> = back.iter().map(|b| json!({ "app": b.app, "ws": b.ws, "out": b.out })).collect();
    let _ = std::fs::write(dir.join("reopen.json"), json!({ "to": to, "from": from, "at": now(), "apps": apps }).to_string());
    if way() == Way::Here {
        let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") else { return false };
        return std::fs::write(std::path::Path::new(&rt).join("monolith-next"), format!("{to} {from} {}\n", now())).is_ok();
    }
    // (the login screen's Monolith entry starts the desktop used last: this one now)
    let _ = std::fs::write(dir.join("session"), format!("{to}\n"));
    tell_login(Some(to));
    true
}
/// it didn't end after all: the note taken back
pub fn unnote() {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") { let _ = std::fs::remove_file(std::path::Path::new(&rt).join("monolith-next")); }
    let _ = std::fs::remove_file(state_dir().join("reopen.json"));
    tell_login(None);
}

// ── arriving ──

/// what a desktop's last words come to: the last line that says something went wrong, else the last
fn why(said: &str) -> String {
    let l: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let bad = |t: &str| { let t = t.to_lowercase(); ["error", "fail", "panick", "not found", "cannot", "can't", "denied", "no such"].iter().any(|w| t.contains(w)) };
    l.iter().rev().find(|x| bad(x)).or(l.last()).map(|t| t.chars().take(220).collect()).unwrap_or_default()
}

/// once, a moment after the shell starts: a desktop that couldn't start is said, and the apps to
/// open again are handed back (the ones left for this desktop, or brought back to it), by workspace
pub fn arrived() -> Vec<Back> {
    tell_login(None);
    let (dir, me) = (state_dir(), crate::carry::desktop());
    let failed = std::fs::read_to_string(dir.join("switch-failed")).ok();
    let _ = std::fs::remove_file(dir.join("switch-failed"));
    let mut came_back = false;
    if let Some(t) = &failed {
        let (first, rest) = t.split_once('\n').unwrap_or((t, ""));
        let f: Vec<&str> = first.split('\t').collect();
        if f.len() == 3 && NAMES.contains(&f[0]) && f[1] == me {
            came_back = true;
            let w = why(rest);
            let body = crate::i18n::trf("You're back on {}. The whole story: {}", &[&name(me), &"~/.local/state/monolith/session.log"]);
            crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", &crate::i18n::trf("{} couldn't start", &[&name(f[0])]),
                &if w.is_empty() { body } else { format!("{}.\n{body}", w.trim_end_matches('.')) }]).spawn());
        }
    }
    let f = dir.join("reopen.json");
    let v: Value = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(&f);
    back_of(&v, me, came_back, now())
}

fn back_of(v: &Value, me: &str, came_back: bool, now: u64) -> Vec<Back> {
    let mine = v["to"].as_str() == Some(me) || (came_back && v["from"].as_str() == Some(me));
    if !mine || now.saturating_sub(v["at"].as_u64().unwrap_or(0)) > 900 { return Vec::new(); }
    let mut l: Vec<Back> = v["apps"].as_array().into_iter().flatten().filter_map(|a| Some(Back { app: a["app"].as_str().filter(|x| !x.is_empty())?.to_string(), ws: a["ws"].as_u64().unwrap_or(1).max(1), out: a["out"].as_str().unwrap_or("").to_string() })).collect();
    l.sort_by(|a, b| (&a.out, a.ws).cmp(&(&b.out, b.ws)));
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(have: Have, way: Way, apps: usize) -> Ask {
        Ask { to: "niri".into(), have, way, reopen: true, apps: (0..apps).map(|i| (format!("app{i}"), 1 + i % 2)).collect() }
    }
    /// the login screen is said to pick the desktop only when it can: Monolith's, and a copy that reads it
    #[test]
    fn the_login_screen_picks_only_when_it_can() {
        assert_eq!(picks_of(true, Some("readonly property string nextSession: cfg(\"nextSession\", \"\")")), Picks::Yes);
        assert_eq!(picks_of(true, Some("Rectangle { }")), Picks::Old);
        assert_eq!(picks_of(false, Some("nextSession")), Picks::Old);
        assert_eq!(picks_of(true, None), Picks::No);
    }
    /// its words and buttons fit in it, whatever it asks, at every scale
    #[test]
    fn it_fits() {
        let mut p = Painter::new();
        for (a, n) in [(ask(Have::Ready, Way::Here, 0), 2), (ask(Have::Ready, Way::Here, 14), 3), (ask(Have::Ready, Way::Login, 3), 4), (ask(Have::New, Way::Here, 3), 2), (ask(Have::Missing, Way::Login, 3), 2)] {
            let h = height(&mut p, &a);
            for s in [1u32, 2] {
                let (w, hh) = (W * s, h * s);
                let mut px = vec![0u8; (w * hh * 4) as usize];
                let hits = paint(&mut p, &mut px, w, hh, s as f32, &a, None, &mut Motion::default());
                assert_eq!(hits.len(), n, "{:?} {:?}", a.have, a.way);
                for b in &hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= W as f32 && b.1 + b.3 <= h as f32, "{b:?} in {h}"); }
                for (i, x) in hits.iter().enumerate() { for y in &hits[i + 1..] { assert!(x.0 + x.2 <= y.0 || y.0 + y.2 <= x.0 || x.1 + x.3 <= y.1 || y.1 + y.3 <= x.1, "{x:?} over {y:?}"); } }
            }
        }
    }
    /// apps come back only on the desktop they were kept for, soon after, workspace by workspace
    #[test]
    fn what_comes_back() {
        let v = json!({ "to": "niri", "from": "bedrock", "at": 1000, "apps": [{ "app": "b", "ws": 3, "out": "A" }, { "app": "a", "ws": 1, "out": "A" }, { "app": "", "ws": 1 }] });
        let l = back_of(&v, "niri", false, 1010);
        assert_eq!(l.iter().map(|b| b.app.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(back_of(&v, "bedrock", false, 1010).is_empty());
        assert_eq!(back_of(&v, "bedrock", true, 1010).len(), 2);
        assert!(back_of(&v, "niri", false, 9000).is_empty());
        assert!(back_of(&Value::Null, "niri", false, 0).is_empty());
    }
    #[test]
    fn why_it_failed() {
        assert_eq!(why("starting\nerror: no seat\nbye\n"), "error: no seat");
        assert_eq!(why("one\ntwo\n"), "two");
        assert_eq!(why(""), "");
    }
}
