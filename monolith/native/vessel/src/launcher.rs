//! What Vessel started: playtime, stopping, loading (until the window shows), quick crashes.

use crate::runners::{self, LaunchError};
use crate::store::{self, Entry, Settings};
use crate::util;
use std::collections::HashMap;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Event {
    /// its window showed up
    Started(String),
    /// it ended: (id, exit code, seconds it ran)
    Finished(String, i32, f64),
    /// the time it was played can't be saved right now (it's kept and tried again): (id, why) (#920)
    Unsaved(String, String),
    /// its saves were looked at after it was played: (id, what became of the backup)
    Saves(String, Result<crate::saves::Made, String>),
    /// something to redraw
    Changed,
}

struct Running {
    child: Child,
    /// (on a clock that only runs forward: setting the PC's clock mid-game added or took hours, #919)
    start: Instant,
    /// how many of its seconds are in the library already (or on the list for it)
    counted: f64,
    /// the entry and the settings as it was started: its prefix and its Proton/Wine stay these while it
    /// runs, whatever is edited meanwhile
    e: Entry,
    s: Settings,
}

/// time that was played and isn't in the library yet
#[derive(Clone)]
struct Session {
    /// its own number: what is written is taken off the list by it, so nothing is counted twice
    n: u64,
    eid: String,
    secs: f64,
    /// when it ended, for "last played"
    ended: i64,
    /// that it can't be saved was said already
    told: bool,
}

#[derive(Default)]
struct State {
    running: HashMap<String, Running>,
    /// still loading (no window yet): when it was started
    starting: HashMap<String, Instant>,
    /// what ended, until it's in the library: a write that fails is tried again (#920)
    unsaved: Vec<Session>,
    sessions: u64,
    polls: u64,
}

#[derive(Clone)]
pub struct Launcher {
    state: Arc<Mutex<State>>,
    events: Sender<Event>,
    wake: Arc<Mutex<Option<Box<dyn Fn() + Send>>>>,
    /// held while playtime is written: by one at a time, and Quit waits here for a write under way (#921)
    saving: Arc<Mutex<()>>,
    /// the compositor is being asked for its windows, on a thread of its own (#922)
    looking: Arc<AtomicBool>,
    /// games whose saves are being copied after they were played: quitting now would lose that
    copying: Arc<Mutex<Vec<String>>>,
}

/// told to end (a log out, a shut down): the thread that looks at what runs sees to it
static TOLD_TO_END: AtomicBool = AtomicBool::new(false);

extern "C" fn on_end(_: libc::c_int) {
    TOLD_TO_END.store(true, Ordering::SeqCst);
}

/// a log out ends Vessel with a signal: what was played until then is counted first
pub fn end_on_signals() {
    for s in [libc::SIGTERM, libc::SIGHUP] {
        unsafe { libc::signal(s, on_end as *const () as libc::sighandler_t) };
    }
}

/// the time of a game that still runs goes into the library this often (seconds): a crash or a power cut
/// takes no more than that
const COUNT_EVERY: u64 = 300;

impl Launcher {
    /// the launcher and where its events arrive
    pub fn new() -> (Launcher, Receiver<Event>) {
        let (l, rx) = Launcher::idle();
        let me = l.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            if TOLD_TO_END.load(Ordering::SeqCst) {
                if let Err(e) = me.save_running() {
                    eprintln!("vessel: playtime wasn't saved: {e}");
                }
                crate::instance::close();
                std::process::exit(0);
            }
            me.poll();
        });
        (l, rx)
    }

    /// (without the thread that looks at what runs once a second)
    fn idle() -> (Launcher, Receiver<Event>) {
        let (tx, rx) = channel();
        (Launcher { state: Default::default(), events: tx, wake: Default::default(), saving: Default::default(), looking: Default::default(), copying: Default::default() }, rx)
    }

    /// called after each event, to wake the window
    pub fn on_event(&self, f: impl Fn() + Send + 'static) {
        *self.wake.lock().unwrap() = Some(Box::new(f));
    }

    fn send(&self, ev: Event) {
        let _ = self.events.send(ev);
        if let Some(w) = self.wake.lock().unwrap().as_ref() {
            w();
        }
    }

    pub fn is_running(&self, eid: &str) -> bool {
        self.state.lock().unwrap().running.contains_key(eid)
    }

    /// what runs for this entry: it and the settings as they were when it was started
    pub fn started(&self, eid: &str) -> Option<(Entry, Settings)> {
        self.state.lock().unwrap().running.get(eid).map(|r| (r.e.clone(), r.s.clone()))
    }

    pub fn is_starting(&self, eid: &str) -> bool {
        self.state.lock().unwrap().starting.contains_key(eid)
    }

    /// it was started less than `secs` ago
    pub fn just_started(&self, eid: &str, secs: f64) -> bool {
        self.state.lock().unwrap().running.get(eid).is_some_and(|r| r.start.elapsed().as_secs_f64() < secs)
    }

    pub fn any_starting(&self) -> bool {
        !self.state.lock().unwrap().starting.is_empty()
    }

    pub fn running_ids(&self) -> Vec<String> {
        self.state.lock().unwrap().running.keys().cloned().collect()
    }

    pub fn launch(&self, e: &Entry) -> Result<(), LaunchError> {
        if self.is_running(&e.id) {
            return Ok(());
        }
        let s = store::settings();
        let run = runners::pinned(e, &s);
        let child = runners::start_process(&run, &s, None, None, false, None)?;
        note_started(&run);
        {
            let mut st = self.state.lock().unwrap();
            let now = Instant::now();
            st.running.insert(e.id.clone(), Running { child, start: now, counted: 0.0, e: run, s });
            st.starting.insert(e.id.clone(), now);
        }
        self.send(Event::Changed);
        Ok(())
    }

    pub fn stop(&self, eid: &str) {
        let (pid, e, s) = match self.state.lock().unwrap().running.get(eid) {
            Some(r) => (r.child.id(), r.e.clone(), r.s.clone()),
            None => return,
        };
        runners::kill_group(pid, libc::SIGTERM);
        runners::kill_prefix(&e, &s);
        let me = self.clone();
        let eid = eid.to_string();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            let mut st = me.state.lock().unwrap();
            if let Some(r) = st.running.get_mut(&eid) {
                if r.child.id() == pid && matches!(r.child.try_wait(), Ok(None)) {
                    runners::kill_group(pid, libc::SIGKILL);
                }
            }
        });
    }

    fn poll(&self) {
        // what ended comes first and waits for nobody: behind a compositor slow to answer, a game that
        // crashed at once looked like one that was played for a while (#922)
        let (ended, polls, waiting, played) = {
            let mut st = self.state.lock().unwrap();
            let st = &mut *st;
            let (mut out, mut played) = (Vec::new(), Vec::new());
            for (eid, r) in st.running.iter_mut() {
                if let Ok(Some(status)) = r.child.try_wait() {
                    use std::os::unix::process::ExitStatusExt;
                    let code = status.code().unwrap_or_else(|| -status.signal().unwrap_or(0));
                    let secs = r.start.elapsed().as_secs_f64();
                    out.push((eid.clone(), code, secs, (secs - r.counted).max(0.0)));
                    // (a little before it was started, for a clock that isn't quite even with the drive's)
                    played.push((r.e.clone(), r.s.clone(), std::time::SystemTime::now() - r.start.elapsed() - Duration::from_secs(2)));
                }
            }
            for (eid, _, _, secs) in &out {
                st.running.remove(eid);
                st.starting.remove(eid);
                // (on the list in the same breath as off the running ones: Quit never sees neither, #921)
                st.sessions += 1;
                st.unsaved.push(Session { n: st.sessions, eid: eid.clone(), secs: *secs, ended: util::now_secs(), told: false });
            }
            st.polls += 1;
            if st.polls % COUNT_EVERY == 0 {
                for (eid, r) in st.running.iter_mut() {
                    let all = r.start.elapsed().as_secs_f64();
                    st.sessions += 1;
                    st.unsaved.push(Session { n: st.sessions, eid: eid.clone(), secs: all - r.counted, ended: util::now_secs(), told: false });
                    r.counted = all;
                }
            }
            (out, st.polls, st.unsaved.len(), played)
        };
        let mut changed = !ended.is_empty();
        for (eid, code, secs, _) in ended {
            self.send(Event::Finished(eid, code, secs));
        }
        for (e, s, since) in played {
            let me = self.clone();
            me.copying.lock().unwrap().push(e.name.clone());
            std::thread::spawn(move || {
                let done = std::panic::catch_unwind(|| crate::saves::after(&e, &s, since)).unwrap_or(None);
                let mut c = me.copying.lock().unwrap();
                if let Some(i) = c.iter().position(|n| *n == e.name) {
                    c.remove(i);
                }
                drop(c);
                me.send(match done {
                    Some(r) => Event::Saves(e.id, r),
                    None => Event::Changed,
                });
                // (the list for the next time: this game's saves didn't wait for it)
                if crate::store::settings().save_backups {
                    crate::saves::list(true);
                }
            });
        }
        // (what couldn't be written is tried again every ten seconds)
        if waiting > 0 && (changed || polls % 10 == 0 || polls % COUNT_EVERY == 0) {
            let _ = self.save_sessions();
            changed |= self.state.lock().unwrap().unsaved.len() < waiting;
        }
        if changed {
            self.send(Event::Changed);
        }
        self.look_for_windows();
    }

    /// games whose saves are being copied right now
    pub fn copying(&self) -> Vec<String> {
        self.copying.lock().unwrap().clone()
    }

    /// loading: done once its window shows (or after 3 minutes, or when the compositor can't tell). The
    /// compositor is asked once for all that are starting, on a thread of its own: its answer can take
    /// seconds (#922)
    fn look_for_windows(&self) {
        let starting: Vec<(String, Instant, Option<(u32, Entry, Settings)>)> = {
            let st = self.state.lock().unwrap();
            st.starting.iter().map(|(k, t)| (k.clone(), *t, st.running.get(k).map(|r| (r.child.id(), r.e.clone(), r.s.clone())))).collect()
        };
        if starting.is_empty() || self.looking.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let windows = runners::window_pids();
            let mut changed = false;
            for (eid, t0, run) in starting {
                let shown = match (&windows, &run) {
                    (Some(pids), Some((pid, e, s))) => Some(runners::has_window_in(pids, e, Some(*pid), s)),
                    _ => None,
                };
                if shown != Some(false) || t0.elapsed().as_secs() > 180 {
                    // (unless it ended and was started again meanwhile: that one is still loading)
                    let mut st = me.state.lock().unwrap();
                    if st.starting.get(&eid) != Some(&t0) {
                        continue;
                    }
                    st.starting.remove(&eid);
                    drop(st);
                    changed = true;
                    if shown == Some(true) {
                        me.send(Event::Started(eid));
                    }
                }
            }
            me.looking.store(false, Ordering::SeqCst);
            if changed {
                me.send(Event::Changed);
            }
        });
    }

    /// writes what was played into the library; what can't be written stays on the list. An error: why
    /// something still isn't saved (#920)
    fn save_sessions(&self) -> Result<(), String> {
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        self.write_sessions()
    }

    /// (with `saving` held)
    fn write_sessions(&self) -> Result<(), String> {
        let list = self.state.lock().unwrap().unsaved.clone();
        let mut failed = None;
        for x in list {
            match store::try_add_playtime(&x.eid, x.secs, x.ended) {
                // (written, or its entry was removed meanwhile: there's nothing to count it on)
                Ok(_) => self.state.lock().unwrap().unsaved.retain(|u| u.n != x.n),
                Err(why) => {
                    let first = self.state.lock().unwrap().unsaved.iter_mut().find(|u| u.n == x.n)
                        .is_some_and(|u| !std::mem::replace(&mut u.told, true));
                    if first {
                        eprintln!("vessel: couldn't count the playtime of {}: {why}", x.eid);
                        self.send(Event::Unsaved(x.eid.clone(), why.clone()));
                    }
                    failed = Some(why);
                }
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// is everything that was played in the library? (Waits for a write that's under way)
    pub fn all_saved(&self) -> bool {
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        self.state.lock().unwrap().unsaved.is_empty()
    }

    /// when Vessel closes: counts the time so far of everything still running, and sees what ended into
    /// the library (waiting for a write that's under way, #921). An error: why some playtime isn't saved.
    /// It's kept then, and what runs goes on being timed, to try again or to close without it (#920)
    pub fn save_running(&self) -> Result<(), String> {
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut st = self.state.lock().unwrap();
            let st = &mut *st;
            for (eid, r) in st.running.iter_mut() {
                st.sessions += 1;
                st.unsaved.push(Session { n: st.sessions, eid: eid.clone(), secs: r.start.elapsed().as_secs_f64() - r.counted, ended: util::now_secs(), told: false });
                // (its time so far is on the list now: from here it counts anew)
                r.start = Instant::now();
                r.counted = 0.0;
            }
        }
        self.write_sessions()?;
        let mut st = self.state.lock().unwrap();
        st.running.clear();
        st.starting.clear();
        Ok(())
    }
}

/// an entry was started (`run`: pinned): when, and the prefix it runs in if it had none of its own yet, so
/// renaming it or moving the prefixes folder later keeps its saves
pub fn note_started(run: &Entry) {
    let done = store::update_entry(&run.id, |x| {
        x.last_played = util::now_secs();
        if x.prefix.is_empty() && run.runner != "native" {
            x.prefix = run.prefix.clone();
        }
    });
    if let Err(e) = done {
        eprintln!("vessel: couldn't note that {} was started: {e}", run.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{join, scratch};

    #[test]
    fn stop_reaches_the_prefix_it_was_started_in() {
        let h = scratch::home();
        let proton = scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-9"));
        let (a, b) = (join(&h.dir, "a"), join(&h.dir, "b"));
        for p in [&a, &b] {
            std::fs::create_dir_all(join(p, "pfx")).unwrap();
        }
        let exe = scratch::put(&join(&h.dir, "game/game.exe"), "MZ");
        let e = Entry { id: "g".into(), name: "Game".into(), runner: "proton".into(), exe, prefix: a.clone(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        let (l, _rx) = Launcher::new();
        l.launch(&e).unwrap();
        assert!(l.is_running("g"));
        // its prefix and its Proton are changed while it runs
        let newer = scratch::proton(&join(&runners::proton_install_dir(), "GE-Proton11-10"));
        store::update_entry("g", |x| x.prefix = b.clone()).unwrap();
        l.stop("g");
        scratch::wait("it stops", || !l.is_running("g"));
        scratch::wait("its wineserver is asked", || util::exists(&join(&proton, "asked")));
        assert_eq!(std::fs::read_to_string(join(&proton, "asked")).unwrap(), format!("{}/pfx -k\n", a));
        assert!(!util::exists(&join(&newer, "asked")));
    }

    fn native(h: &scratch::Home, does: &str) -> Entry {
        let exe = scratch::script(&join(&h.dir, "g/run"), does);
        let e = Entry { id: "g".into(), name: "Game".into(), runner: "native".into(), exe, ..Entry::new() };
        store::put_entry(&e).unwrap();
        e
    }

    #[test]
    fn a_game_that_ended_is_seen_while_the_compositor_is_slow() {
        let h = scratch::home();
        // (a compositor that never answers: asking it gives up after two seconds)
        scratch::script(&join(&h.dir, "bin/hyprctl"), "sleep 3");
        let e = native(&h, "exit 3");
        let (l, rx) = Launcher::idle();
        unsafe { std::env::set_var("HYPRLAND_INSTANCE_SIGNATURE", "test") };
        l.launch(&e).unwrap();
        let (mut slowest, mut finished) = (0.0f64, None);
        for _ in 0..200 {
            let t = Instant::now();
            l.poll();
            slowest = slowest.max(t.elapsed().as_secs_f64());
            finished = rx.try_iter().find_map(|ev| match ev {
                Event::Finished(_, code, secs) => Some((code, secs)),
                _ => None,
            });
            if finished.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        unsafe { std::env::remove_var("HYPRLAND_INSTANCE_SIGNATURE") };
        let (code, secs) = finished.expect("it ended");
        // looking at what runs never waited for the windows, and the crash is still a quick one
        assert!(code == 3 && slowest < 1.5 && secs < 1.5, "{code} {slowest} {secs}");
    }

    #[test]
    fn playtime_that_cannot_be_saved_waits_and_is_counted_once() {
        let h = scratch::home();
        let e = native(&h, "exec sleep 60");
        let (l, rx) = Launcher::idle();
        l.launch(&e).unwrap();
        // it has run for half a minute, and ten minutes of an earlier time aren't written yet
        let pid = {
            let mut st = l.state.lock().unwrap();
            st.unsaved.push(Session { n: 99, eid: "g".into(), secs: 600.0, ended: 1000, told: false });
            let r = st.running.get_mut("g").unwrap();
            r.start = Instant::now().checked_sub(Duration::from_secs(30)).unwrap();
            r.child.id()
        };
        let good = std::fs::read(store::library_file()).unwrap();
        std::fs::write(store::library_file(), "[{").unwrap();
        // the library can't be written: the time stays on the list, and that is said once
        for _ in 0..20 {
            l.poll();
        }
        assert_eq!(rx.try_iter().filter(|ev| matches!(ev, Event::Unsaved(id, _) if id == "g")).count(), 1);
        assert!(!l.all_saved());
        // closing then: nothing is let go of, and the game goes on being timed
        assert!(l.save_running().is_err() && l.is_running("g"));
        // the library is back: all of it is written, once
        std::fs::write(store::library_file(), good).unwrap();
        for _ in 0..10 {
            l.poll();
        }
        assert!(l.all_saved() && l.is_running("g"));
        assert!(l.save_running().is_ok() && !l.is_running("g") && l.save_running().is_ok());
        let played = store::get_entry("g").unwrap().playtime;
        runners::kill_group(pid, libc::SIGKILL);
        assert!((630..=632).contains(&played), "{played}");
    }

    #[test]
    fn closing_waits_for_a_save_that_is_under_way() {
        let _h = scratch::home();
        let (l, _rx) = Launcher::idle();
        let writing = l.saving.lock().unwrap();
        let (l2, done) = (l.clone(), Arc::new(AtomicBool::new(false)));
        let d2 = done.clone();
        let closing = std::thread::spawn(move || {
            let r = l2.save_running();
            d2.store(true, Ordering::SeqCst);
            r
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(!done.load(Ordering::SeqCst));
        drop(writing);
        assert!(closing.join().unwrap().is_ok());
    }

    #[test]
    fn a_first_start_writes_the_prefix_down() {
        let _h = scratch::home();
        let s = store::settings();
        let e = Entry { id: "g".into(), name: "Game".into(), runner: "proton".into(), ..Entry::new() };
        store::put_entry(&e).unwrap();
        note_started(&runners::pinned(&e, &s));
        let now = store::get_entry("g").unwrap();
        assert_eq!(now.prefix, join(&s.prefix_root, "game"));
        // (its Proton isn't: it follows the default)
        assert!(now.version.is_empty() && now.last_played > 0);
    }
}
