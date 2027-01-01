//! The dock's badges (Dock → Notification badges, #127; off until it's switched on): a bubble on
//! an app's icon with how many of its notifications came since you last looked at it. It counts
//! the ones waiting in the notification list: opening the app, or clearing them there, takes them
//! off. An app that says its own number (Unity's launcher entry: Telegram, Thunderbird and others
//! send it on every desktop) has that one shown instead.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::desk::App;
use crate::notify::{Msg, Note};

/// one waiting: its number in the list, its app as its desktop file calls it ("" unknown) and as it calls itself
#[derive(Clone, Debug, PartialEq)]
struct One { id: u32, desktop: String, app: String }

#[derive(Default)]
pub struct Badges {
    new: Vec<One>,
    /// the apps that say their own number: desktop file → (who said it on the bus, the number)
    said: HashMap<String, (String, u32)>,
    /// the list as it was last looked at
    was: u64,
}

/// whether a notification is this app's: by its desktop file when it names one, else by its name
fn theirs(o: &One, id: &str) -> bool { if o.desktop.is_empty() { !o.app.is_empty() && crate::appmatch::same(&o.app, id) } else { crate::appmatch::same(&o.desktop, id) } }

impl Badges {
    pub fn came(&mut self, n: &Note) {
        self.new.retain(|o| o.id != n.id);
        self.new.push(One { id: n.id, desktop: n.desktop.clone(), app: n.app.clone() });
    }
    /// the list changed: the ones gone from it aren't counted any more. Whether any went
    pub fn listed(&mut self, list: &[Note]) -> bool {
        if self.new.is_empty() { return false; }
        let now = list.iter().fold(list.len() as u64, |h, n| h.wrapping_mul(0x100000001b3) ^ n.id as u64);
        if now == self.was { return false; }
        self.was = now;
        let n = self.new.len();
        self.new.retain(|o| list.iter().any(|x| x.id == o.id));
        self.new.len() != n
    }
    /// you're looking at this app
    pub fn looked(&mut self, id: &str) { self.new.retain(|o| !theirs(o, id)); }
    /// an app said its number
    pub fn says(&mut self, desktop: String, who: String, n: u32) { if self.said.len() < 200 || self.said.contains_key(&desktop) { self.said.insert(desktop, (who, n)); } }
    /// a program left the bus: what it said goes with it
    pub fn left(&mut self, who: &str) -> bool { let n = self.said.len(); self.said.retain(|_, v| v.0 != who); self.said.len() != n }
    pub fn clear(&mut self) { *self = Badges::default(); }
    /// the apps with their numbers in; `off`: the ones to leave out
    pub fn put<'a>(&self, apps: impl Iterator<Item = &'a mut App>, off: &[String]) {
        if self.new.is_empty() && self.said.is_empty() { return; }
        for a in apps {
            if off.iter().any(|o| crate::appmatch::same(o, &a.id)) { continue; }
            a.badge = match self.said.iter().find(|(d, _)| crate::appmatch::same(d, &a.id)) {
                Some((_, (_, n))) => *n,
                None => self.new.iter().filter(|o| theirs(o, &a.id)).count() as u32,
            };
        }
    }
}

/// the number as it's written
pub fn text(n: u32) -> String { if n > 99 { "99+".into() } else { n.to_string() } }

/// the dock's apps, to pick from in Settings (Apps without a badge): id, name
static DOCKED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
pub fn docked(l: Vec<(String, String)>) { if let Ok(mut d) = DOCKED.lock() && *d != l { *d = l; } }
/// … with the ones left out already that aren't in it now
pub fn to_pick() -> Vec<(String, String)> {
    let mut v = DOCKED.lock().map(|d| d.clone()).unwrap_or_default();
    for o in off_of(&crate::prefs::load()["dock"]) { if !v.iter().any(|(id, _)| *id == o) { let name = o.trim_end_matches(".desktop").to_string(); v.push((o, name)); } }
    v
}
/// the apps left out (dock.badgesOff)
pub fn off_of(dock: &serde_json::Value) -> Vec<String> { dock["badgesOff"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() }

/// "application://org.telegram.desktop.desktop" → "org.telegram.desktop"
fn entry_of(uri: &str) -> Option<String> {
    let d = uri.strip_prefix("application://")?; let d = d.strip_suffix(".desktop").unwrap_or(d);
    (!d.is_empty() && d.len() <= 200).then(|| d.to_string())
}

/// what an update says of the number: None nothing (only a progress bar, say)
fn number(count: Option<i64>, visible: Option<bool>) -> Option<u32> {
    match (count, visible) {
        (_, Some(false)) => Some(0),
        (Some(n), _) => Some(n.clamp(0, 9999) as u32),
        _ => None,
    }
}

/// the apps' own numbers listened for, from the first time the badges are on (two threads that
/// sleep until somebody says something)
pub fn listen(tx: impl Fn(Msg) + Send + Clone + 'static) {
    use zbus::blocking::MessageIterator;
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, Ordering::Relaxed) { return; }
    let Some(conn) = crate::bus::session() else { return };
    for (k, rule) in ["type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'", "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg2=''"].into_iter().enumerate() {
        let (c, tx) = (conn.clone(), tx.clone());
        let _ = std::thread::Builder::new().name("dock-badges".into()).spawn(move || {
            let Ok(rule) = zbus::MatchRule::try_from(rule) else { return };
            let Ok(it) = MessageIterator::for_match_rule(rule, &c, Some(64)) else { return };
            for m in it.flatten() {
                if k == 1 {
                    if let Ok((name, _, _)) = m.body().deserialize::<(String, String, String)>() { if name.starts_with(':') { tx(Msg::Left(name)); } }
                    continue;
                }
                let who = m.header().sender().map(|s| s.to_string()).unwrap_or_default();
                let b = m.body();
                let Ok((uri, props)) = b.deserialize::<(String, HashMap<String, zbus::zvariant::Value>)>() else { continue };
                let Some(d) = entry_of(&uri) else { continue };
                // (an x by the book; some send an i or a u)
                let count = props.get("count").and_then(|v| i64::try_from(v).ok().or_else(|| i32::try_from(v).ok().map(i64::from)).or_else(|| u32::try_from(v).ok().map(i64::from)));
                let visible = props.get("count-visible").and_then(|v| bool::try_from(v).ok());
                if let Some(n) = number(count, visible) { tx(Msg::Says(d, who, n)); }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, app: &str, desktop: &str) -> Note {
        Note { id, app: app.into(), desktop: desktop.into(), summary: String::new(), body: String::new(), actions: vec![], critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, born: std::time::Instant::now() }
    }
    fn apps() -> Vec<App> { ["zz-chat", "zz-mail", "zz-other"].iter().map(|i| App { id: i.to_string(), ..Default::default() }).collect() }
    fn counts(b: &Badges, off: &[&str]) -> Vec<u32> { let mut a = apps(); b.put(a.iter_mut(), &off.iter().map(|x| x.to_string()).collect::<Vec<_>>()); a.iter().map(|x| x.badge).collect() }

    #[test]
    fn counts_go_up_and_clear() {
        let mut b = Badges::default();
        let list = [note(1, "zz-chat", ""), note(2, "Whatever", "zz-chat"), note(3, "zz-chat", "zz-mail")];
        for n in &list { b.came(n); }
        assert_eq!(counts(&b, &[]), [2, 1, 0], "by its name, or by its desktop file when it says one");
        b.came(&list[0]);
        assert_eq!(counts(&b, &[]), [2, 1, 0], "one that takes its own place isn't a second one");
        assert!(!b.listed(&list) && b.listed(&list[1..]), "cleared in the list");
        assert_eq!(counts(&b, &[]), [1, 1, 0]);
        b.looked("zz-chat");
        assert_eq!(counts(&b, &[]), [0, 1, 0]);
        assert_eq!(counts(&b, &["zz-mail"]), [0, 0, 0], "left out");
        assert!(b.listed(&[]), "the whole list cleared");
        assert_eq!(counts(&b, &[]), [0, 0, 0]);
    }

    #[test]
    fn an_apps_own_number_wins() {
        let mut b = Badges::default();
        b.came(&note(1, "zz-chat", ""));
        b.says("zz-chat".into(), ":1.5".into(), 12);
        assert_eq!(counts(&b, &[]), [12, 0, 0]);
        b.says("zz-chat".into(), ":1.5".into(), 0);
        assert_eq!(counts(&b, &[]), [0, 0, 0], "read elsewhere: none, whatever waits in the list");
        assert!(!b.left(":1.6") && b.left(":1.5"));
        assert_eq!(counts(&b, &[]), [1, 0, 0], "closed: its notifications count again");
    }

    #[test]
    fn what_a_launcher_entry_says() {
        assert_eq!(entry_of("application://org.telegram.desktop.desktop").as_deref(), Some("org.telegram.desktop"));
        assert_eq!(entry_of("file:///x"), None);
        assert_eq!((number(Some(3), Some(true)), number(Some(3), Some(false)), number(Some(-4), None), number(None, None), number(None, Some(true))), (Some(3), Some(0), Some(0), None, None));
        assert_eq!((text(7), text(99), text(100)), ("7".into(), "99".into(), "99+".into()));
    }
}
