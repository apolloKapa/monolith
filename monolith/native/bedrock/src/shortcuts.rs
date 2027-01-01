//! Global shortcuts for apps (#66): keys that work while another window has the keyboard (Discord's
//! mute, OBS's record), asked for through the desktop portal (org.freedesktop.portal.GlobalShortcuts,
//! its bus side in shortbus.rs).
//!
//! What an app gets: to be told that one of its own keys was pressed and let go, nothing else. It
//! never sees other keys. You say yes first, in Monolith's window (the shell's sharepick.rs), where
//! each key can be changed or left out. Bedrock's and Monolith's own keys come first: a key of
//! theirs can't be given, nor one another app has, nor one you type with (a letter, Enter, an
//! arrow) without Ctrl, Alt or Super. What was allowed is kept in ~/.config/bedrock/
//! app-shortcuts.toml, so an app that starts again isn't asked about again.

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::channel,
};
use xkbcommon::xkb;

use crate::{
    config::Combo,
    share::one_line,
    shortbus::{self, Call, In, Out, Told, Wish},
    state::{AnvilState, Backend},
};

/// how many one app may have, and how long you have to answer
const MOST: usize = 64;
const WAIT: Duration = Duration::from_secs(120);
/// how long new keys are waited for
const RECORD: Duration = Duration::from_secs(15);

/// one shortcut of an app
#[derive(Clone, Debug, PartialEq)]
struct Short {
    id: String,
    about: String,
    keys: Option<Combo>,
}

/// an app's session with the portal
#[derive(Debug)]
struct Session {
    path: String,
    /// the portal it goes through (its name on the bus)
    from: String,
    app: String,
    list: Vec<Short>,
    bound: bool,
}

/// why a key can't be had
#[derive(Clone, Debug, PartialEq)]
enum No {
    /// Bedrock's or Monolith's own
    Own,
    /// another app's
    App(String),
    /// another of the same app's
    Twice,
    /// one you type with
    Typing,
}

/// what you're being asked
#[derive(Debug)]
struct Ask {
    session: String,
    request: Option<String>,
    call: Option<Call>,
    app: String,
    items: Vec<(Short, Option<(String, No)>)>,
    /// what the shell must say to be the one asked
    token: String,
    dir: PathBuf,
    since: Instant,
    recording: Option<(usize, Instant)>,
}

/// a key held down now
#[derive(Debug)]
struct Held {
    code: u32,
    session: String,
    id: String,
}

#[derive(Debug, Default)]
pub struct Shortcuts {
    bus: Option<mpsc::Sender<Out>>,
    started: bool,
    sessions: Vec<Session>,
    known: Known,
    /// apps whose keys couldn't be kept yet: with the next that can
    unkept: std::collections::BTreeSet<String>,
    /// what to say on screen: they couldn't be kept
    wrong: Option<String>,
    asks: VecDeque<Ask>,
    held: Vec<Held>,
}

/// what was allowed before: by app, then by the app's own name for the shortcut
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Known {
    #[serde(default)]
    apps: BTreeMap<String, BTreeMap<String, Kept>>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// "CTRL+SHIFT+m"; empty: you left it without a key
    #[serde(default)]
    keys: String,
    #[serde(default)]
    about: String,
}

impl Known {
    /// Err: it's there but can't be read, or has a mistake in it (it's never written over then: one
    /// typo, and the next "yes" kept that app alone (#1284))
    fn load(p: &Path) -> Result<Known, String> {
        match std::fs::read_to_string(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Known::default()),
            Err(e) => Err(format!("{}: {e}", p.display())),
            Ok(t) => toml::from_str(&t).map_err(|e| format!("{}: {e}", p.display())),
        }
    }

    fn save(&self, p: &Path) -> Result<(), String> {
        let head = "# The keys apps may use while another window has the keyboard, as you allowed them.\n# Take an app's table out (or `bedrock msg forget-app-shortcuts APP`) and it has to ask again.\n\n";
        let t = toml::to_string(self).map_err(|e| e.to_string())?;
        crate::config::swap_in(p, &format!("{head}{t}")).map_err(|e| e.to_string())
    }
}

fn file() -> PathBuf {
    crate::config::path().with_file_name("app-shortcuts.toml")
}

/// a key as an app writes it ("CTRL+ALT+a", LOGO for Super; the freedesktop shortcuts spec)
fn read_keys(s: &str) -> Option<Combo> {
    // (NumLock on or off is nobody's business: the keys count either way)
    let s: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.eq_ignore_ascii_case("num")).collect();
    // (a "+" itself is written "plus"; "CTRL++" isn't a key)
    if s.is_empty() || s.iter().any(|p| p.is_empty()) {
        return None;
    }
    // (only one that can be written down and read back as the same: the wheel and a mouse's buttons
    // are keys to Bedrock's own shortcuts alone, and were kept as "CTRL+" (#1283))
    Combo::parse(&s.join("+")).filter(|c| Combo::parse(&write_keys(c)) == Some(*c))
}

/// the same, written down
fn write_keys(c: &Combo) -> String {
    let mut s = String::new();
    for (on, n) in [(c.logo, "LOGO+"), (c.ctrl, "CTRL+"), (c.alt, "ALT+"), (c.shift, "SHIFT+")] {
        if on {
            s.push_str(n);
        }
    }
    s + &xkb::keysym_get_name(Keysym::new(c.sym))
}

/// a key in words, as Monolith writes its own ("Ctrl+Shift+M")
fn say_keys(c: &Combo) -> String {
    let mut s = String::new();
    for (on, n) in [(c.logo, "Super+"), (c.ctrl, "Ctrl+"), (c.alt, "Alt+"), (c.shift, "Shift+")] {
        if on {
            s.push_str(n);
        }
    }
    let ch = char::from_u32(xkb::keysym_to_utf32(Keysym::new(c.sym))).filter(|c| !c.is_control() && !c.is_whitespace());
    let name = xkb::keysym_get_name(Keysym::new(c.sym));
    let keypad = name.starts_with("KP_");
    match ch {
        Some(ch) if !keypad => s.extend(ch.to_uppercase()),
        _ => s.push_str(&name.trim_start_matches("XF86").replacen("KP_", "Keypad ", 1).replace('_', " ").replace("Prior", "Page Up").replace("Next", "Page Down").replace("space", "Space")),
    }
    s
}

/// a key that only holds others (Shift, Super, AltGr, a lock)
fn is_modifier(sym: u32) -> bool {
    matches!(sym, 0xffe1..=0xffee | 0xfe01..=0xfe13 | 0xff7e | 0xff7f | 0xff20)
}

/// a key you type or move about with, and no Ctrl, Alt or Super with it: given to an app, it would
/// be lost everywhere else, and the app would know when you type it
fn is_typing(c: &Combo) -> bool {
    if c.ctrl || c.alt || c.logo {
        return false;
    }
    // (everything that writes something (Enter, Tab, Escape and Backspace among them), the dead
    // keys, and the arrows with Home, End and the page keys, on the keypad too)
    xkb::keysym_to_utf32(Keysym::new(c.sym)) != 0 || matches!(c.sym, 0xfe50..=0xfe93 | 0xff50..=0xff58 | 0xff95..=0xff9f)
}

/// whether this key can be had, by `id` of `app`
fn refused(c: &Combo, own: &[(Combo, String)], others: &[(String, String, Combo)], app: &str, id: &str) -> Option<No> {
    if is_modifier(c.sym) || is_typing(c) {
        return Some(No::Typing);
    }
    // (Bedrock's own two beside the settings': the quit, and the text consoles)
    let quit = c.ctrl && c.alt && !c.logo && !c.shift && c.sym == 0xff08;
    let vt = c.ctrl && c.alt && ((0xffbe..=0xffc9).contains(&c.sym) || (0x1008fe01..=0x1008fe0c).contains(&c.sym));
    if quit || vt || own.iter().any(|(k, _)| k == c) {
        return Some(No::Own);
    }
    others.iter().find(|(a, i, k)| k == c && !(a == app && i == id)).map(|(a, _, _)| if a == app { No::Twice } else { No::App(a.clone()) })
}

impl Shortcuts {
    fn say(&self, o: Out) {
        if let Some(b) = &self.bus {
            let _ = b.send(o);
        }
    }

    /// every key an app has or was allowed: (app, its shortcut, the key)
    fn taken(&self) -> Vec<(String, String, Combo)> {
        let running = self.sessions.iter().flat_map(|s| s.list.iter().filter_map(|x| Some((s.app.clone(), x.id.clone(), x.keys?))));
        let known = self.known.apps.iter().flat_map(|(a, l)| l.iter().filter_map(|(i, k)| Some((a.clone(), i.clone(), read_keys(&k.keys)?))));
        running.chain(known).collect()
    }

    /// a key pressed: whose it is, if an app's. The app is told; true: nobody else gets the key
    pub fn pressed(&mut self, m: &ModifiersState, sym: Keysym, code: u32, time: u64) -> bool {
        let Some((from, session, id)) = self.sessions.iter().find_map(|s| s.list.iter().find(|x| x.keys.is_some_and(|k| k.matches(m, sym))).map(|x| (s.from.clone(), s.path.clone(), x.id.clone()))) else {
            return false;
        };
        if self.held.iter().any(|h| h.code == code) {
            return true;
        }
        self.held.push(Held { code, session: session.clone(), id: id.clone() });
        self.say(Out::Key { to: from, session, id, time, down: true });
        true
    }

    /// keys let go: the apps that had them are told (`gone` says which)
    fn let_go(&mut self, time: u64, gone: impl Fn(&Held) -> bool) {
        let (off, on) = std::mem::take(&mut self.held).into_iter().partition(|h| gone(h));
        self.held = on;
        for h in off as Vec<Held> {
            if let Some(s) = self.sessions.iter().find(|s| s.path == h.session) {
                self.say(Out::Key { to: s.from.clone(), session: h.session, id: h.id, time, down: false });
            }
        }
    }

    pub fn released(&mut self, code: u32, time: u64) {
        if !self.held.is_empty() {
            self.let_go(time, |h| h.code == code);
        }
    }

    /// new keys are being waited for in the window that asks
    pub fn recording(&self) -> bool {
        self.asks.front().is_some_and(|a| a.recording.is_some())
    }

    /// a key pressed while new ones are waited for: taken as them. True: nobody gets the key
    pub fn record(&mut self, m: &ModifiersState, sym: Keysym, own: &[(Combo, String)]) -> bool {
        let taken = self.taken();
        let Some(a) = self.asks.front_mut() else { return false };
        let Some((i, _)) = a.recording else { return false };
        if is_modifier(sym.raw()) {
            return false; // (more to come)
        }
        a.recording = None;
        let Some(mut c) = Combo::parse(&xkb::keysym_get_name(sym)) else { return true };
        (c.logo, c.ctrl, c.alt, c.shift) = (m.logo, m.ctrl, m.alt, m.shift);
        // (Escape alone: as it was)
        if !(c.sym == 0xff1b && !(c.logo || c.ctrl || c.alt || c.shift)) {
            a.put(i, c, own, &taken);
        }
        a.write();
        true
    }

    /// what a session's app is told it has
    fn told(l: &[Short]) -> Vec<Told> {
        l.iter().map(|s| Told { id: s.id.clone(), about: s.about.clone(), keys: s.keys.as_ref().map(say_keys).unwrap_or_default() }).collect()
    }

    /// a "yes": the keys are the app's from now on, and kept
    fn allow(&mut self, a: Ask) {
        if !a.app.is_empty() {
            let e = self.known.apps.entry(a.app.clone()).or_default();
            for (s, _) in &a.items {
                e.insert(s.id.clone(), Kept { keys: s.keys.as_ref().map(write_keys).unwrap_or_default(), about: s.about.clone() });
            }
            if let Err(e) = self.keep(&a.app, &file()) {
                tracing::warn!("global shortcuts: not kept: {e}");
                self.wrong = Some(e);
            }
        }
        self.give(a);
    }

    /// an app's keys written into the file as it is now, everything else in it as it is
    fn keep(&mut self, app: &str, p: &Path) -> Result<(), String> {
        self.unkept.insert(app.to_string());
        let mut now = Known::load(p)?;
        for a in &self.unkept {
            if let Some(l) = self.known.apps.get(a) {
                now.apps.insert(a.clone(), l.clone());
            }
        }
        now.save(p)?;
        self.known = now;
        self.unkept.clear();
        Ok(())
    }

    /// its keys are the app's in this session
    fn give(&mut self, a: Ask) {
        let list: Vec<Short> = a.items.iter().map(|(s, _)| s.clone()).collect();
        let told = Self::told(&list);
        self.let_go(0, |h| h.session == a.session);
        if let Some(s) = self.sessions.iter_mut().find(|s| s.path == a.session) {
            s.list = list;
            s.bound = true;
            // (asked for by the app's own settings, not by a question it waits on: it's told)
            if a.call.is_none() {
                let o = Out::Changed { to: s.from.clone(), session: s.path.clone(), list: told.clone() };
                self.say(o);
            }
        }
        if let Some(call) = a.call {
            self.say(Out::Answer { call, code: 0, list: Some(told) });
        }
    }

    /// the question asked now taken away, its window with it
    fn take(&mut self) -> Option<Ask> {
        let a = self.asks.pop_front()?;
        a.wipe();
        Some(a)
    }

    /// nobody could be asked, or nobody answered: an app you allowed before has the keys that still
    /// work, one that's new has none
    fn unanswered(&mut self, a: Ask, code: u32) {
        if a.call.is_some() && self.known.apps.get(&a.app).is_some_and(|k| a.items.iter().all(|(s, _)| k.contains_key(&s.id))) {
            self.give(a);
        } else {
            self.refuse(a, code);
        }
    }

    fn refuse(&mut self, a: Ask, code: u32) {
        if let Some(call) = a.call {
            self.say(Out::Answer { call, code, list: None });
        }
    }

    /// a session's end: its keys are free, what it was asking is taken back
    fn close(&mut self, gone: impl Fn(&Session) -> bool) {
        let off: Vec<String> = self.sessions.iter().filter(|s| gone(s)).map(|s| s.path.clone()).collect();
        self.held.retain(|h| !off.contains(&h.session));
        self.sessions.retain(|s| !off.contains(&s.path));
        self.drop_asks(|a| off.contains(&a.session));
    }

    fn drop_asks(&mut self, gone: impl Fn(&Ask) -> bool) {
        for a in std::mem::take(&mut self.asks) {
            if gone(&a) {
                a.wipe();
                self.refuse(a, 2);
            } else {
                self.asks.push_back(a);
            }
        }
    }

    /// what the portal asks. `own`: the settings' own keys
    fn asked(&mut self, i: In, own: &[(Combo, String)]) {
        match i {
            In::Create { from, session, app, call } => {
                let ok = !self.sessions.iter().any(|s| s.path == session);
                if ok {
                    self.sessions.push(Session { path: session, from, app: one_line(&app), list: Vec::new(), bound: false });
                }
                self.say(Out::Answer { call, code: if ok { 0 } else { 2 }, list: None });
            }
            In::Bind { request, session, wishes, call } => {
                let Some(s) = self.sessions.iter().find(|s| s.path == session) else {
                    return self.say(Out::Answer { call, code: 2, list: None });
                };
                let app = s.app.clone();
                let list = self.wanted(&app, wishes, own);
                // (nothing new: what you said before counts, no question. Unless a key of its isn't
                // free any more: yours or another app's now, it did nothing and nobody was told (#1282))
                let known = self.known.apps.get(&app);
                let new = list.iter().any(|(s, why)| known.is_none_or(|k| !k.contains_key(&s.id)) || why.is_some());
                let ask = Ask::new(session, Some(request), Some(call), app, list);
                if new {
                    self.asks.push_back(ask);
                } else {
                    self.allow(ask);
                }
            }
            In::List { session, call } => {
                let list = match self.sessions.iter().find(|s| s.path == session) {
                    Some(s) if s.bound => Self::told(&s.list),
                    Some(s) => self.known.apps.get(&s.app).into_iter().flatten().map(|(i, k)| Told { id: i.clone(), about: k.about.clone(), keys: read_keys(&k.keys).as_ref().map(say_keys).unwrap_or_default() }).collect(),
                    None => return self.say(Out::Answer { call, code: 2, list: None }),
                };
                self.say(Out::Answer { call, code: 0, list: Some(list) });
            }
            In::Configure { session } => {
                let Some(s) = self.sessions.iter().find(|s| s.path == session && s.bound && !s.list.is_empty()) else { return };
                if self.asks.iter().any(|a| a.session == session) {
                    return;
                }
                let a = Ask::new(session, None, None, s.app.clone(), s.list.iter().map(|x| (x.clone(), None)).collect());
                self.asks.push_back(a);
            }
            In::CloseSession(p) => self.close(|s| s.path == p),
            In::CloseRequest(p) => self.drop_asks(|a| a.request.as_deref() == Some(p.as_str())),
            In::Gone(from) => self.close(|s| s.from == from),
        }
    }

    /// an app's wishes with the keys they'd have: what you said before, else what it would like
    /// when that's free
    fn wanted(&self, app: &str, wishes: Vec<Wish>, own: &[(Combo, String)]) -> Vec<(Short, Option<(String, No)>)> {
        let known = self.known.apps.get(app).filter(|_| !app.is_empty());
        let mut taken = self.taken();
        let mut l: Vec<(Short, Option<(String, No)>)> = Vec::new();
        for w in wishes {
            if l.len() >= MOST || l.iter().any(|(s, _)| s.id == w.id) || w.id.len() > 200 {
                continue;
            }
            let about = one_line(&w.about);
            let about = if about.is_empty() { one_line(&w.id) } else { about };
            let mut s = Short { id: w.id, about, keys: None };
            let mut why = None;
            if let Some(c) = read_keys(known.and_then(|k| k.get(&s.id)).map_or(&w.keys, |k| &k.keys)) {
                match refused(&c, own, &taken, app, &s.id) {
                    None => s.keys = Some(c),
                    Some(no) => why = Some((say_keys(&c), no)),
                }
            }
            if let Some(c) = s.keys {
                taken.push((app.to_string(), s.id.clone(), c));
            }
            l.push((s, why));
        }
        l
    }
}

impl Ask {
    fn new(session: String, request: Option<String>, call: Option<Call>, app: String, items: Vec<(Short, Option<(String, No)>)>) -> Ask {
        let (token, dir) = Self::place();
        Ask { session, request, call, app, items, token, dir, since: Instant::now(), recording: None }
    }

    /// a word only its window knows, and the folder it reads
    fn place() -> (String, PathBuf) {
        let token = format!("{:032x}", rand::random::<u128>());
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default().join(format!("bedrock-shortcuts-{}", &token[..12]));
        (token, dir)
    }

    /// a key for one of them, if it can be had; else why not
    fn put(&mut self, i: usize, c: Combo, own: &[(Combo, String)], taken: &[(String, String, Combo)]) {
        let others = self.others(taken);
        let Some(it) = self.items.get_mut(i) else { return };
        match refused(&c, own, &others, &self.app, &it.0.id) {
            None => {
                it.0.keys = Some(c);
                it.1 = None;
            }
            Some(no) => it.1 = Some((say_keys(&c), no)),
        }
    }

    /// the keys that aren't free for this window: everybody's, with its own as they are in it now, not
    /// as the app had them before. The same app's other shortcuts, asked for elsewhere, keep theirs:
    /// all of them were let go, and one key could be two of its shortcuts (#1229)
    fn others(&self, taken: &[(String, String, Combo)]) -> Vec<(String, String, Combo)> {
        let mut o = taken.to_vec();
        o.retain(|(a, i, _)| *a != self.app || !self.items.iter().any(|(s, _)| s.id == *i));
        o.extend(self.items.iter().filter_map(|(s, _)| Some((self.app.clone(), s.id.clone(), s.keys?))));
        o
    }

    /// keys that were free when this was asked and aren't any more (another app was allowed them, or
    /// you took them for one of yours, while it waited): taken out, with why. True: there were some.
    /// Both apps were told they had the key, and only one ever got it (#1228)
    fn recheck(&mut self, own: &[(Combo, String)], taken: &[(String, String, Combo)]) -> bool {
        let mut lost = false;
        for i in 0..self.items.len() {
            let others = self.others(taken);
            let (s, why) = &mut self.items[i];
            let Some(k) = s.keys else { continue };
            if let Some(no) = refused(&k, own, &others, &self.app, &s.id) {
                (s.keys, *why) = (None, Some((say_keys(&k), no)));
                lost = true;
            }
        }
        lost
    }

    /// the window's words, where the shell reads them (again after each change)
    fn write(&self) {
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|(s, why)| {
                let (note, keys, app) = match why {
                    None => ("", "", ""),
                    Some((k, No::Own)) => ("own", k.as_str(), ""),
                    Some((k, No::App(a))) => ("app", k.as_str(), a.as_str()),
                    Some((k, No::Twice)) => ("twice", k.as_str(), ""),
                    Some((k, No::Typing)) => ("typing", k.as_str(), ""),
                };
                json!({ "about": s.about, "keys": s.keys.as_ref().map(say_keys).unwrap_or_default(), "note": note, "note_keys": keys, "note_app": app })
            })
            .collect();
        let v = json!({ "app": self.app, "token": self.token, "recording": self.recording.map(|r| r.0), "items": items });
        let write = || -> std::io::Result<()> {
            use std::os::unix::fs::DirBuilderExt;
            if !self.dir.is_dir() {
                std::fs::DirBuilder::new().mode(0o700).create(&self.dir)?;
            }
            let tmp = self.dir.join("shortcuts.new");
            std::fs::write(&tmp, v.to_string())?;
            std::fs::rename(&tmp, self.dir.join("shortcuts"))
        };
        if let Err(e) = write() {
            tracing::warn!("global shortcuts: {}: {e}", self.dir.display());
        }
    }

    fn wipe(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// a connection to a socket here that doesn't wait: made, or refused, at once
fn connect_at_once(path: &Path) -> std::io::Result<std::os::unix::net::UnixStream> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    let name = path.as_os_str().as_bytes();
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if name.is_empty() || name.len() >= addr.sun_path.len() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (to, from) in addr.sun_path.iter_mut().zip(name) {
        *to = *from as libc::c_char;
    }
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let len = (std::mem::size_of::<libc::sa_family_t>() + name.len() + 1) as libc::socklen_t;
    if unsafe { libc::connect(fd.as_raw_fd(), &addr as *const libc::sockaddr_un as *const libc::sockaddr, len) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(fd.into())
}

/// the shell asked to show the window for `dir`; Err: it isn't running
fn show(dir: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let sock = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default().join("monolith-native.sock");
    // (never waited for: a shell that hangs with its queue full held the connect, and with it every
    // screen. A word on its socket's buffer: nor for the shell to read it)
    let mut s = connect_at_once(&sock)?;
    s.write_all(format!("sharepick {}\n", dir.display()).as_bytes())
}

impl<B: Backend + 'static> AnvilState<B> {
    /// on the session bus from before anything is started (the portal looks for its backends when
    /// it starts)
    pub fn shortcuts_start(&mut self) {
        if std::mem::replace(&mut self.shortcuts.started, true) {
            return;
        }
        self.shortcuts.known = Known::load(&file()).unwrap_or_else(|e| {
            tracing::warn!("global shortcuts: {e}: left as it is, apps ask again until it's corrected");
            Known::default()
        });
        let (tx, rx) = channel::channel();
        let took = self.handle.insert_source(rx, |e, _, state| {
            if let channel::Event::Msg(i) = e {
                let own = state.wm.binds.clone();
                state.shortcuts.asked(i, &own);
                state.shortcuts_tick();
            }
        });
        if took.is_ok() {
            self.shortcuts.bus = shortbus::start(tx, B::OWN_SESSION);
        }
    }

    /// each turn of the loop: the next question shown, one nobody answers given up, keys that
    /// aren't held any more (their keyboard unplugged, the screen locked) let go
    pub fn shortcuts_tick(&mut self) {
        if let Some(e) = self.shortcuts.wrong.take() {
            self.say_long("App shortcuts: only for now", &format!("They couldn't be saved. {e}"));
        }
        if !self.shortcuts.held.is_empty() {
            let locked = self.is_locked();
            let now = Duration::from(self.clock.now()).as_millis() as u64;
            let down: Vec<u32> = self.extras.keys_held.iter().map(|(_, k)| *k).collect();
            self.shortcuts.let_go(now, |h| locked || !down.contains(&h.code));
        }
        if self.shortcuts.asks.is_empty() || self.is_locked() {
            return;
        }
        let taken = self.shortcuts.taken();
        let Some(a) = self.shortcuts.asks.front_mut() else { return };
        if !a.dir.is_dir() {
            // (its turn: the time starts now, and the keys are looked at again)
            a.since = Instant::now();
            a.recheck(&self.wm.binds, &taken);
            a.write();
            let (dir, app) = (a.dir.clone(), a.app.clone());
            // (its folder can't be made (the drive full): asked again at every turn, for good)
            let shown = if dir.is_dir() { show(&dir) } else { Err(std::io::Error::other("its folder couldn't be made")) };
            if let Err(e) = shown {
                // (no shell to ask with: no keys, rather than keys nobody agreed to)
                tracing::warn!("global shortcuts: {app:?} couldn't be asked about, Monolith isn't there: {e}");
                if let Some(a) = self.shortcuts.take() {
                    self.shortcuts.unanswered(a, 2);
                }
            }
            return;
        }
        if a.recording.is_some_and(|(_, t)| t.elapsed() > RECORD) {
            a.recording = None;
            a.write();
        }
        if a.since.elapsed() > WAIT {
            if let Some(a) = self.shortcuts.take() {
                self.shortcuts.unanswered(a, 1);
            }
        }
    }

    /// what the window says (ipc `app-shortcuts-…`), and the list for whoever asks
    pub fn ipc_shortcuts(&mut self, what: &str, req: &Value) -> Result<Value, String> {
        match what {
            "app-shortcuts" => {
                let s = &self.shortcuts;
                let running: Vec<Value> = s.sessions.iter().map(|x| json!({ "app": x.app, "shortcuts": Shortcuts::told(&x.list).into_iter().map(|t| json!({ "id": t.id, "about": t.about, "keys": t.keys })).collect::<Vec<_>>() })).collect();
                let known: serde_json::Map<String, Value> = s.known.apps.iter().map(|(a, l)| (a.clone(), json!(l.iter().map(|(i, k)| json!({ "id": i, "about": k.about, "keys": read_keys(&k.keys).as_ref().map(say_keys).unwrap_or_default() })).collect::<Vec<_>>()))).collect();
                return Ok(json!({ "running": running, "allowed": known }));
            }
            "app-shortcuts-forget" => {
                let app = req["app"].as_str().ok_or("which app (\"app\")?")?;
                return self.shortcuts_forget(app).map(|()| Value::Null);
            }
            _ => {}
        }
        let own = self.wm.binds.clone();
        let Some(a) = self.shortcuts.asks.front_mut().filter(|a| req["token"].as_str() == Some(a.token.as_str()) && a.dir.is_dir()) else {
            return Err("nothing is being asked".into());
        };
        let item = req["item"].as_u64().map(|i| i as usize).filter(|i| *i < a.items.len());
        match what {
            "app-shortcuts-record" => {
                a.recording = item.map(|i| (i, Instant::now()));
                a.write();
            }
            "app-shortcuts-clear" => {
                let i = item.ok_or("which one?")?;
                a.recording = None;
                a.items[i].0.keys = None;
                a.items[i].1 = None;
                a.write();
            }
            "app-shortcuts-answer" => {
                let yes = req["allow"].as_bool() == Some(true);
                let Some(mut a) = self.shortcuts.take() else { return Ok(Value::Null) };
                if yes {
                    // (keys taken by you or another app while the window was open: asked again, with
                    // what became of them)
                    if a.recheck(&own, &self.shortcuts.taken()) {
                        a.wipe();
                        (a.token, a.dir) = Ask::place();
                        a.recording = None;
                        self.shortcuts.asks.push_front(a);
                        self.shortcuts_tick();
                        return Ok(Value::Null);
                    }
                    self.shortcuts.allow(a);
                } else {
                    self.shortcuts.refuse(a, 1);
                }
                self.shortcuts_tick();
            }
            _ => return Err(format!("unknown request {what:?}")),
        }
        Ok(Value::Null)
    }

    /// an app's keys taken back: it has none from now on, and has to ask again
    pub fn shortcuts_forget(&mut self, app: &str) -> Result<(), String> {
        let s = &mut self.shortcuts;
        let mut now = Known::load(&file())?;
        let had = now.apps.remove(app).is_some() | s.known.apps.contains_key(app);
        if had {
            now.save(&file())?;
            s.known.apps.remove(app);
            s.unkept.remove(app);
        }
        let of: Vec<String> = s.sessions.iter().filter(|x| x.app == app).map(|x| x.path.clone()).collect();
        if !had && of.is_empty() {
            return Err(format!("no app {app:?} has keys"));
        }
        s.let_go(0, |h| of.contains(&h.session));
        let mut out = Vec::new();
        for x in s.sessions.iter_mut().filter(|x| x.app == app) {
            for k in &mut x.list {
                k.keys = None;
            }
            out.push(Out::Changed { to: x.from.clone(), session: x.path.clone(), list: Shortcuts::told(&x.list) });
        }
        for o in out {
            s.say(o);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the shell's socket: joined when it listens, an error at once when it doesn't, and an error
    /// at once (never a wait) when it listens but its queue is full, as a shell that hangs
    #[test]
    fn a_shell_that_hangs_is_not_waited_for() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("bedrock-sock-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("s");
        let _ = std::fs::remove_file(&p);
        assert!(connect_at_once(&p).is_err());
        let l = std::os::unix::net::UnixListener::bind(&p).unwrap();
        let mut s = connect_at_once(&p).expect("it listens");
        s.write_all(b"word\n").unwrap();
        // (nobody takes them: its queue fills; then each try must come back by itself)
        let t0 = std::time::Instant::now();
        let mut kept = vec![s];
        let mut refused = false;
        for _ in 0..10000 {
            match connect_at_once(&p) {
                Ok(s) => kept.push(s),
                Err(_) => {
                    refused = true;
                    break;
                }
            }
        }
        assert!(refused, "a full queue never said no");
        assert!(t0.elapsed() < std::time::Duration::from_secs(5), "it waited: {:?}", t0.elapsed());
        drop(l);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn wish(id: &str, keys: &str) -> Wish {
        Wish { id: id.into(), about: format!("does {id}"), keys: keys.into() }
    }

    fn own() -> Vec<(Combo, String)> {
        vec![(Combo::parse("Super+Shift+S").unwrap(), "spawn shot".into())]
    }

    #[test]
    fn keys_are_read_and_said() {
        for (a, said, kept) in [
            ("CTRL+SHIFT+m", "Ctrl+Shift+M", "CTRL+SHIFT+m"),
            ("LOGO+ALT+F5", "Super+Alt+F5", "LOGO+ALT+F5"),
            ("ctrl+num+KP_1", "Ctrl+Keypad 1", "CTRL+KP_1"),
            ("CTRL+plus", "Ctrl++", "CTRL+plus"),
            ("CTRL+space", "Ctrl+Space", "CTRL+space"),
            ("XF86AudioMicMute", "AudioMicMute", "XF86AudioMicMute"),
        ] {
            let c = read_keys(a).unwrap_or_else(|| panic!("{a}"));
            assert_eq!(say_keys(&c), said);
            assert_eq!(write_keys(&c), kept);
            assert_eq!(read_keys(&write_keys(&c)), Some(c));
        }
        for a in ["", "CTRL+", "CTRL++", "HYPER+a", "Press some keys", "CTRL+nokey", "CTRL+WheelUp", "LOGO+WheelScrollDown", "CTRL+MouseBack", "MouseForward"] {
            assert_eq!(read_keys(a), None, "{a}");
        }
    }

    /// no app gets a key that is typed with, yours, or another app's
    #[test]
    fn keys_that_cant_be_had() {
        let others = vec![("obs".to_string(), "rec".to_string(), read_keys("CTRL+F9").unwrap())];
        let r = |k: &str| refused(&read_keys(k).unwrap(), &own(), &others, "discord", "mute");
        for k in ["a", "SHIFT+a", "1", "space", "Return", "Escape", "BackSpace", "Tab", "Left", "KP_5", "KP_Left", "dead_acute", "eacute", "SHIFT+Tab"] {
            assert_eq!(r(k), Some(No::Typing), "{k}");
        }
        for k in ["Shift_L", "CTRL+Super_L", "ISO_Level3_Shift", "Caps_Lock"] {
            assert_eq!(r(k), Some(No::Typing), "{k}");
        }
        for k in ["LOGO+SHIFT+s", "CTRL+ALT+BackSpace", "CTRL+ALT+F2"] {
            assert_eq!(r(k), Some(No::Own), "{k}");
        }
        assert_eq!(r("CTRL+F9"), Some(No::App("obs".into())));
        for k in ["F9", "Pause", "CTRL+SHIFT+m", "XF86AudioMicMute", "ALT+a", "LOGO+s", "Insert"] {
            assert_eq!(r(k), None, "{k}");
        }
    }

    #[test]
    fn wishes_are_sorted_out() {
        let mut s = Shortcuts::default();
        s.known.apps.entry("discord".into()).or_default().insert("deafen".into(), Kept { keys: "CTRL+F7".into(), about: String::new() });
        s.known.apps.entry("obs".into()).or_default().insert("rec".into(), Kept { keys: "CTRL+F9".into(), about: String::new() });
        let l = s.wanted("discord", vec![wish("mute", "CTRL+SHIFT+m"), wish("mute", "F1"), wish("again", "CTRL+SHIFT+m"), wish("deafen", "F2"), wish("clip", "CTRL+F9"), wish("shot", "LOGO+SHIFT+s"), wish("log", "a"), wish("bare", "")], &own());
        let l: Vec<(String, String, Option<No>)> = l.into_iter().map(|(s, n)| (s.id, s.keys.as_ref().map(say_keys).unwrap_or_default(), n.map(|n| n.1))).collect();
        let w = |a: &str, b: &str, n: Option<No>| (a.to_string(), b.to_string(), n);
        assert_eq!(
            l,
            vec![
                w("mute", "Ctrl+Shift+M", None),
                w("again", "", Some(No::Twice)),
                // (yours from before, not the app's new wish)
                w("deafen", "Ctrl+F7", None),
                w("clip", "", Some(No::App("obs".into()))),
                w("shot", "", Some(No::Own)),
                w("log", "", Some(No::Typing)),
                w("bare", "", None),
            ]
        );
        assert_eq!(s.wanted("x", (0..500).map(|i| wish(&i.to_string(), "")).collect(), &[]).len(), MOST);
    }

    /// a key goes to its app once, down and up, and to nobody after the session's end
    #[test]
    fn a_key_goes_to_its_app() {
        let (tx, rx) = mpsc::channel();
        let mut s = Shortcuts { bus: Some(tx), ..Default::default() };
        s.sessions.push(Session { path: "/s/1".into(), from: ":1.5".into(), app: "discord".into(), bound: true, list: vec![Short { id: "mute".into(), about: String::new(), keys: read_keys("CTRL+SHIFT+m") }] });
        let m = ModifiersState { ctrl: true, shift: true, ..Default::default() };
        let key = |n: &str| xkb::keysym_from_name(n, 0);
        assert!(!s.pressed(&ModifiersState { ctrl: true, ..Default::default() }, key("m"), 50, 1));
        assert!(!s.pressed(&m, key("n"), 49, 1));
        assert!(rx.try_recv().is_err());
        assert!(s.pressed(&m, key("M"), 50, 7));
        assert!(s.pressed(&m, key("M"), 50, 8));
        s.released(49, 9);
        s.released(50, 9);
        s.released(50, 10);
        let got: Vec<(String, String, u64, bool)> = rx.try_iter().filter_map(|o| if let Out::Key { to, id, time, down, .. } = o { Some((to, id, time, down)) } else { None }).collect();
        assert_eq!(got, vec![(":1.5".into(), "mute".into(), 7, true), (":1.5".into(), "mute".into(), 9, false)]);
        s.asked(In::Gone(":1.5".into()), &[]);
        assert!(!s.pressed(&m, key("M"), 50, 11));
    }

    #[test]
    fn new_keys_are_taken_in_the_window() {
        let mut s = Shortcuts::default();
        let item = |id: &str, k: &str| (Short { id: id.into(), about: String::new(), keys: read_keys(k) }, None);
        s.asks.push_back(Ask::new("/s/1".into(), None, None, "discord".into(), vec![item("mute", "CTRL+F1"), item("deafen", "CTRL+F2")]));
        s.asks[0].dir = std::env::temp_dir().join(format!("bedrock-short-test-{}", std::process::id()));
        let none = ModifiersState::default();
        let ctrl = ModifiersState { ctrl: true, ..none };
        let key = |n: &str| xkb::keysym_from_name(n, 0);
        // (nothing waited for: the key is left alone)
        assert!(!s.record(&ctrl, key("F5"), &own()));
        let mut go = |m: &ModifiersState, k: &str| {
            s.asks[0].recording = Some((0, Instant::now()));
            assert!(!s.record(m, key("Control_L"), &own()));
            assert!(s.record(m, key(k), &own()));
            assert!(!s.recording());
            (s.asks[0].items[0].0.keys.as_ref().map(say_keys).unwrap_or_default(), s.asks[0].items[0].1.clone().map(|n| n.1))
        };
        assert_eq!(go(&ctrl, "F5"), ("Ctrl+F5".into(), None));
        // (one that can't be had: the one before stays, and why is said)
        assert_eq!(go(&ctrl, "F2"), ("Ctrl+F5".into(), Some(No::Twice)));
        assert_eq!(go(&none, "x"), ("Ctrl+F5".into(), Some(No::Typing)));
        // (its own from before this window is free again)
        assert_eq!(go(&ctrl, "F1"), ("Ctrl+F1".into(), None));
        assert_eq!(go(&none, "Escape"), ("Ctrl+F1".into(), None));
        s.asks[0].wipe();
    }

    /// two apps that asked for the same free key: the second hears it's gone when its turn comes (#1228)
    #[test]
    fn a_key_two_apps_wait_for_goes_to_one() {
        let mut s = Shortcuts::default();
        let mut asks: Vec<Ask> = ["obs", "discord"].iter().map(|app| {
            let list = s.wanted(app, vec![wish("rec", "CTRL+F7"), wish("mute", "")], &own());
            assert_eq!(list[0].0.keys, read_keys("CTRL+F7"));
            Ask::new(format!("/s/{app}"), None, None, app.to_string(), list)
        }).collect();
        assert!(!asks[0].recheck(&own(), &s.taken()));
        s.sessions.push(Session { path: "/s/obs".into(), from: ":1.1".into(), app: "obs".into(), bound: true, list: asks[0].items.iter().map(|i| i.0.clone()).collect() });
        assert!(asks[1].recheck(&own(), &s.taken()));
        assert_eq!(asks[1].items[0].0.keys, None);
        assert_eq!(asks[1].items[0].1.clone().map(|n| n.1), Some(No::App("obs".into())));
        // (looked at once more: nothing new, so a yes goes through)
        assert!(!asks[1].recheck(&own(), &s.taken()));
        // (one of yours by now)
        asks[1].items[0].0.keys = own()[0].0.into();
        assert!(asks[1].recheck(&own(), &s.taken()));
        assert_eq!(asks[1].items[0].1.clone().map(|n| n.1), Some(No::Own));
    }

    /// a key allowed before that's one of yours by now is asked about, not given (#1282)
    #[test]
    fn a_key_from_before_is_looked_at_again() {
        let mut s = Shortcuts::default();
        s.known.apps.entry("obs".into()).or_default().extend([("rec", "CTRL+F7"), ("mute", "CTRL+F8")].map(|(i, k)| (i.to_string(), Kept { keys: k.into(), about: String::new() })));
        let l = s.wanted("obs", vec![wish("rec", ""), wish("mute", "")], &own());
        assert!(l.iter().all(|x| x.0.keys.is_some() && x.1.is_none()));
        let mine = vec![(Combo::parse("Ctrl+F7").unwrap(), "close".to_string())];
        let l = s.wanted("obs", vec![wish("rec", ""), wish("mute", "")], &mine);
        assert_eq!((l[0].0.keys, l[0].1.clone()), (None, Some(("Ctrl+F7".into(), No::Own))));
        assert_eq!(l[1].0.keys, read_keys("CTRL+F8"));
        // (nobody there to ask: the ones that work, and what was kept stays kept)
        s.sessions.push(Session { path: "/s/1".into(), from: ":1.1".into(), app: "obs".into(), bound: false, list: vec![] });
        s.give(Ask::new("/s/1".into(), None, None, "obs".into(), l));
        assert!(s.sessions[0].bound && s.sessions[0].list[1].keys.is_some() && s.known.apps["obs"]["rec"].keys == "CTRL+F7");
    }

    /// the same app's other shortcut, in another window of it, keeps its key (#1229)
    #[test]
    fn a_key_isnt_taken_from_the_app_s_other_shortcut() {
        let mut s = Shortcuts::default();
        s.sessions.push(Session { path: "/s/1".into(), from: ":1.1".into(), app: "obs".into(), bound: true, list: vec![Short { id: "rec".into(), about: String::new(), keys: read_keys("CTRL+F7") }] });
        let mut a = Ask::new("/s/2".into(), None, None, "obs".into(), s.wanted("obs", vec![wish("mute", "")], &own()));
        let taken = s.taken();
        a.put(0, read_keys("CTRL+F7").unwrap(), &own(), &taken);
        assert_eq!((a.items[0].0.keys, a.items[0].1.clone().map(|n| n.1)), (None, Some(No::Twice)));
        a.put(0, read_keys("CTRL+F8").unwrap(), &own(), &taken);
        assert_eq!(a.items[0].0.keys, read_keys("CTRL+F8"));
        // (its own from before is free for it again)
        let mut b = Ask::new("/s/1".into(), None, None, "obs".into(), s.wanted("obs", vec![wish("rec", "CTRL+F9")], &own()));
        b.put(0, read_keys("CTRL+F7").unwrap(), &own(), &taken);
        assert_eq!(b.items[0].1.clone().map(|n| n.1), None);
    }

    #[test]
    fn what_was_allowed_is_kept() {
        let p = std::env::temp_dir().join(format!("bedrock-short-kept-{}.toml", std::process::id()));
        let mut k = Known::default();
        k.apps.entry("com.discordapp.Discord".into()).or_default().insert("a.b \"c\"\n".into(), Kept { keys: "CTRL+F1".into(), about: "Mute".into() });
        k.save(&p).unwrap();
        assert_eq!(Known::load(&p), Ok(k.clone()));
        // (a typo in it: what's allowed meanwhile is this session's, and goes in once it's corrected (#1284))
        let good = std::fs::read_to_string(&p).unwrap();
        let bad = format!("{good}\n[apps.");
        std::fs::write(&p, &bad).unwrap();
        assert!(Known::load(&p).is_err());
        let mut s = Shortcuts::default();
        let mut allow = |s: &mut Shortcuts, app: &str| {
            s.known.apps.entry(app.into()).or_default().insert("rec".into(), Kept { keys: "CTRL+F9".into(), about: String::new() });
            s.keep(app, &p)
        };
        assert!(allow(&mut s, "obs").is_err() && std::fs::read_to_string(&p).unwrap() == bad);
        std::fs::write(&p, &good).unwrap();
        allow(&mut s, "mpv").unwrap();
        assert_eq!(Known::load(&p).unwrap().apps.keys().collect::<Vec<_>>(), ["com.discordapp.Discord", "mpv", "obs"]);
        assert_eq!(Known::load(&p), Ok(s.known.clone()));
        // (gone: begun anew)
        std::fs::remove_file(&p).unwrap();
        allow(&mut s, "mpv").unwrap();
        assert_eq!(s.known.apps.len(), 1);
        let _ = std::fs::remove_file(&p);
    }
}
