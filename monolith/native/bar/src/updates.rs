//! New versions of Monolith, looked for as the shell looks (shell/scripts/updates.sh check, a minute
//! after starting and then every updates.interval minutes, unless updates.check is off): a newer one
//! is said once (updates.announced), with Update, which runs the update in your terminal.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// `last`: when it last looked (or started); `every`: the minutes it waits, as last read;
/// `looked`: it has looked since it started
pub struct Updates { next: Instant, last: Instant, every: u64, looked: bool }

/// when it next looks once the interval is changed to `every` minutes: that long after the last
/// look, be that sooner or later than it was due. Only the sooner of the two was taken: from a
/// minute to an hour just after a look, it looked again after the minute (#927). Before the first
/// look (a minute after starting) nothing moves it back
fn due(next: Instant, last: Instant, every: u64, looked: bool) -> Instant {
    let by_new = last + Duration::from_secs(every * 60);
    if looked { by_new } else { next.min(by_new) }
}

/// a check's answer read: its head ("@<version> <commit>", in words; None when it has none) and
/// its changes, oldest first whichever way they were found. GitHub's list comes oldest first, a
/// git checkout's (git log) newest first, and both were read as the first: in a checkout the
/// notice called the oldest change the latest, and About showed the oldest few on top (#925)
pub fn answer(text: &str) -> (Option<Vec<String>>, Vec<String>) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    let Some(head) = lines.first().and_then(|l| l.strip_prefix('@')) else { return (None, Vec::new()) };
    let head: Vec<String> = head.split(' ').map(String::from).collect();
    let mut log: Vec<String> = lines[1..].iter().map(|l| l.to_string()).collect();
    if head.first().is_some_and(|v| v == "git") { log.reverse(); }
    (Some(head), log)
}

/// what the notice says of the changes (each one's title: its line up to the tab), oldest first
fn notice_body(log: &[String]) -> String {
    let title = |l: &String| l.split('\t').next().unwrap_or(l).to_string();
    match log.len() { 0 => "Open Settings → About to see it".to_string(), 1 => crate::i18n::trf("1 change: {}", &[&title(&log[0])]), n => crate::i18n::trf("{} changes, the latest: {}", &[&n, &title(&log[n - 1])]) }
}

/// Settings → Updates: Check every (minutes, 1 to 60; written as 20 or 20.0)
fn interval() -> u64 { crate::settings::get("updates.interval").as_f64().map_or(60, |m| m.round().max(1.0) as u64).clamp(1, 60) }

fn settings() -> serde_json::Value {
    (*crate::settings::current()).clone()
}

/// the shell's folder (its scripts and version), next to the entry file the helper uses
fn shell_dir() -> Option<PathBuf> { crate::helper::shell_dir() }

/// the update itself, in a terminal (the script's own update: the installer of the new version)
pub fn update() {
    let Some(dir) = shell_dir() else { return };
    let script = dir.join("scripts/updates.sh");
    // (a system package, NixOS's: updated with the system. Said, with the two commands that do it)
    let cmd = if crate::helper::packaged() { "monolith install; echo; echo 'You can close this window.'; read -r _" }
        else { "sh \"$1\" update \"$2\"; echo; echo 'Done. You can close this window.'; read -r _" };
    // (your terminal as words, the script and folder as arguments: nothing built into a shell line)
    let t = crate::launcher::terminal_argv();
    let Some((first, rest)) = t.split_first() else { return };
    crate::reap::bg(Command::new(first).args(rest).args(["sh", "-c", cmd, "_"]).arg(&script).arg(&dir).spawn());
}

impl Updates {
    /// looked for now (Settings → Updates & about: Check), whatever the interval says
    pub fn check_now(&mut self) { self.look(true); }

    pub fn new() -> Updates {
        // (Bedrock updated under a session that's still on the old one: said once a login)
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(12));
            if !crate::umbriel::bedrock_outdated() { return; }
            let mark = crate::secure::runtime_dir().join("monolith-bedrock-outdated");
            if mark.exists() || !crate::secure::write_private(&mark, b"said") { return; }
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "system-software-update",
                crate::i18n::tr("Log out and back in to finish the update"),
                crate::i18n::tr("Bedrock was updated, but the one that's running is still the old one: its new keys and fixes come with your next login.")]).spawn());
        });
        Updates { next: Instant::now() + Duration::from_secs(60), last: Instant::now(), every: interval(), looked: false }
    }

    /// looked at every second: due, it checks on a thread
    pub fn tick(&mut self) { self.look(false); }

    /// `asked`: now, due or not
    fn look(&mut self, asked: bool) {
        // (the interval changed: the next check by the new one, from the last. Shortened from an
        // hour to a minute just after a check, it still waited the hour (#339); and made longer,
        // it's put back as well (#927))
        let every = interval();
        if every != self.every {
            self.every = every;
            self.next = due(self.next, self.last, every, self.looked);
        }
        if !asked && Instant::now() < self.next { return; }
        let v = settings();
        self.last = Instant::now();
        self.next = Instant::now() + Duration::from_secs(every * 60);
        self.looked = true;
        if v["updates"]["check"].as_bool() == Some(false) || crate::net::off() { return; }
        let Some(dir) = shell_dir() else { return };
        // (installed by Nix: updated with the flake, never by itself)
        if dir.canonicalize().is_ok_and(|d| d.starts_with("/nix/store")) { return; }
        // (its number taken as it starts: an answer older than one already shown is dropped, #926)
        let n = crate::pages::check_started();
        std::thread::spawn(move || check(&dir, n));
    }
}

/// a newer Monolith is out (the last check found one): the bar's Monolith updates module lights up
pub static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings is open on its About page (set by the window as it draws)
pub static ABOUT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn check(dir: &std::path::Path, n: u64) {
    let Ok(o) = crate::net::script(dir.join("scripts/updates.sh")).arg("check").arg(dir).output() else { return };
    let text = String::from_utf8_lossy(&o.stdout).to_string();
    // (the bar's dot, About and its changelog all from this one answer (#337); up to date:
    // the waiting update's changelog forgotten; offline (2) or failed: left as it was. An answer
    // older than the one shown says nothing here either (#926))
    if !crate::pages::about_found(&text, o.status.code().unwrap_or(-1), n) { return; }
    let (Some(head), log) = answer(&text) else { return };
    let (ver, commit) = (head.first().map_or("", |s| s.as_str()), head.get(1).map_or("", |s| s.as_str()));
    let key = if commit.is_empty() { ver } else { commit };
    if key.is_empty() || settings()["updates"]["announced"].as_str() == Some(key) { return; }
    // (not while you're on Settings → About, which shows it with the Update button: counted as told)
    if ABOUT_OPEN.load(std::sync::atomic::Ordering::Relaxed) { crate::settings::write("updates.announced", key.into()); return; }
    // (one notice up for it at a time; counted as told only once it was shown. Kept as told before
    // notify-send ran, a notice that failed meant no word of that update ever (#338))
    static SHOWING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    if SHOWING.lock().is_ok_and(|s| *s == key) { return; }
    if let Ok(mut s) = SHOWING.lock() { *s = key.to_string(); }
    struct Done; impl Drop for Done { fn drop(&mut self) { if let Ok(mut s) = SHOWING.lock() { s.clear(); } } }
    let _done = Done;
    let mine = std::fs::read_to_string(dir.join("../version.txt")).unwrap_or_default().trim().to_string();
    let title = if !ver.is_empty() && !["new", "git"].contains(&ver) && ver != mine { crate::i18n::trf("A new version of Monolith ({})", &[&ver]) } else { "A new version of Monolith".into() };
    // (each change's title: the line up to its tab, the rest of its description after it)
    let body = notice_body(&log);
    let answer = Command::new("notify-send").args(["-a", "Monolith", "-i", "system-software-update", "-A", "update=Update", "-A", "later=Later", "--wait", &title, &body]).output();
    let Ok(a) = answer else { return };
    if !a.status.success() { return; }
    crate::settings::write("updates.announced", key.into());
    if String::from_utf8_lossy(&a.stdout).trim() == "update" { update(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (#925)
    #[test]
    fn the_latest_change_is_the_newest_from_github_and_from_a_checkout() {
        // (GitHub's compare: oldest first; git log: newest first)
        let hub = "@8.0.6 abc1234\nFirst fix\tits long story\nSecond fix\nNewest fix\tand why\n";
        let git = "@git abc1234\nNewest fix\tand why\nSecond fix\nFirst fix\tits long story\n";
        let (head, log) = answer(hub);
        assert_eq!(head, Some(vec!["8.0.6".to_string(), "abc1234".to_string()]));
        assert_eq!(log, ["First fix\tits long story", "Second fix", "Newest fix\tand why"]);
        assert_eq!(answer(git).1, log);
        assert_eq!(answer(git).0.unwrap()[0], "git");
        assert!(notice_body(&log).ends_with("Newest fix") && notice_body(&answer(git).1).ends_with("Newest fix"));
        assert!(notice_body(&log[..1]).ends_with("First fix"));
        // (up to date, or no answer: no head, no changes)
        assert_eq!(answer(""), (None, Vec::new()));
        assert_eq!(answer("fatal: something\n"), (None, Vec::new()));
        assert_eq!(answer("@new abc1234\n"), (Some(vec!["new".to_string(), "abc1234".to_string()]), Vec::new()));
    }

    /// OpenBSD's sh (pdksh) reads an apostrophe in a comment inside `$( … )` as an open quote:
    /// updates.sh stopped with "no closing quote" there, and the update menu never found anything
    /// (2 January 2027). No comment lines inside a command block, in any script run by plain sh
    #[test]
    fn plain_sh_scripts_keep_comments_out_of_command_blocks() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell/scripts");
        let mut seen = 0;
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = f.path();
            if p.extension().is_none_or(|e| e != "sh") { continue; }
            let text = std::fs::read_to_string(&p).unwrap();
            if !text.starts_with("#!/bin/sh") { continue; }
            seen += 1;
            let mut open = false;
            for (n, line) in text.lines().enumerate() {
                let l = line.trim();
                assert!(!(open && l.starts_with('#')), "{}:{}: a comment inside $( ), which OpenBSD's sh can't read", p.display(), n + 1);
                if l.ends_with("$(") { open = true; } else if open && l.starts_with(')') { open = false; }
            }
        }
        assert!(seen > 0, "no plain sh scripts found in {}", dir.display());
    }

    /// (#927)
    #[test]
    fn a_changed_interval_counts_from_the_last_look_both_ways() {
        let last = Instant::now();
        let min = |m: u64| Duration::from_secs(m * 60);
        // (a minute made an hour just after a look: not again after the minute)
        assert_eq!(due(last + min(1), last, 60, true), last + min(60));
        // (an hour made a minute: not the hour's wait (#339))
        assert_eq!(due(last + min(60), last, 1, true), last + min(1));
        // (before the first look, a minute after starting: it stays there)
        assert_eq!(due(last + min(1), last, 60, false), last + min(1));
        assert_eq!(due(last + min(1), last, 1, false), last + min(1));
    }
}
