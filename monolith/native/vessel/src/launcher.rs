//! What Vessel started: playtime, stopping, loading (until the window shows), quick crashes.

use crate::runners::{self, LaunchError};
use crate::store::{self, Entry, Settings};
use crate::util;
use std::collections::HashMap;
use std::process::Child;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Event {
    /// its window showed up
    Started(String),
    /// it ended: (id, exit code, seconds it ran)
    Finished(String, i32, f64),
    /// something to redraw
    Changed,
}

struct Running {
    child: Child,
    start: f64,
    /// the entry and the settings as it was started: its prefix and its Proton/Wine stay these while it
    /// runs, whatever is edited meanwhile
    e: Entry,
    s: Settings,
}

#[derive(Default)]
struct State {
    running: HashMap<String, Running>,
    /// still loading (no window yet): when it was started
    starting: HashMap<String, f64>,
}

#[derive(Clone)]
pub struct Launcher {
    state: Arc<Mutex<State>>,
    events: Sender<Event>,
    wake: Arc<Mutex<Option<Box<dyn Fn() + Send>>>>,
}

impl Launcher {
    /// the launcher and where its events arrive
    pub fn new() -> (Launcher, Receiver<Event>) {
        let (tx, rx) = channel();
        let l = Launcher { state: Default::default(), events: tx, wake: Default::default() };
        let me = l.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            me.poll();
        });
        (l, rx)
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

    pub fn is_starting(&self, eid: &str) -> bool {
        self.state.lock().unwrap().starting.contains_key(eid)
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
            st.running.insert(e.id.clone(), Running { child, start: util::now(), e: run, s });
            st.starting.insert(e.id.clone(), util::now());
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
        let mut changed = false;
        let mut events = Vec::new();
        // loading: done once its window shows (or after 3 minutes, or when the compositor can't tell)
        let starting: Vec<(String, f64, Option<(u32, Entry, Settings)>)> = {
            let st = self.state.lock().unwrap();
            st.starting.iter().map(|(k, t)| (k.clone(), *t, st.running.get(k).map(|r| (r.child.id(), r.e.clone(), r.s.clone())))).collect()
        };
        for (eid, t0, run) in starting {
            let shown = run.as_ref().and_then(|(pid, e, s)| runners::has_window(e, Some(*pid), s));
            if shown != Some(false) || util::now() - t0 > 180.0 {
                self.state.lock().unwrap().starting.remove(&eid);
                changed = true;
                if shown == Some(true) {
                    events.push(Event::Started(eid));
                }
            }
        }
        let ended: Vec<(String, i32, f64)> = {
            let mut st = self.state.lock().unwrap();
            let mut out = Vec::new();
            for (eid, r) in st.running.iter_mut() {
                if let Ok(Some(status)) = r.child.try_wait() {
                    use std::os::unix::process::ExitStatusExt;
                    let code = status.code().unwrap_or_else(|| -status.signal().unwrap_or(0));
                    out.push((eid.clone(), code, util::now() - r.start));
                }
            }
            for (eid, _, _) in &out {
                st.running.remove(eid);
                st.starting.remove(eid);
            }
            out
        };
        for (eid, code, secs) in ended {
            store::add_playtime(&eid, secs);
            events.push(Event::Finished(eid, code, secs));
            changed = true;
        }
        for ev in events {
            self.send(ev);
        }
        if changed {
            self.send(Event::Changed);
        }
    }

    /// counts the time so far of everything still running (when Vessel closes)
    pub fn save_running(&self) {
        let mut st = self.state.lock().unwrap();
        for (eid, r) in st.running.drain() {
            store::add_playtime(&eid, util::now() - r.start);
        }
        st.starting.clear();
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
