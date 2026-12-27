//! Super + Tab: how much memory each window's app uses, its helpers with it, and ending it. Read on
//! a thread every two seconds while the list is open (each process's own share: what several of
//! them use together counts once). A window inside another's reach, a game Steam started or a player
//! started from a terminal, is its own: not part of the other's number, nor ended with it. Ending
//! takes two presses; the app is asked to go (SIGTERM), and after three seconds made to.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// a card's End button, as the list's hits: this plus the card
pub const END: usize = 5_000_000;
/// how long the first press waits for the second
const ARMED: Duration = Duration::from_millis(3500);

/// one window's: the bytes, and the processes they're of
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use { pub bytes: u64, pub pids: Vec<i32> }

#[derive(Debug, Default)]
struct In { now: HashMap<u64, Use>, armed: Option<(u64, Instant)> }
/// kept by the list: let go, the reading stops
#[derive(Clone, Debug, Default)]
pub struct Watch(Arc<Mutex<In>>);

impl Watch {
    pub fn start(ids: Vec<u64>) -> Watch {
        let w = Watch::default();
        let weak = Arc::downgrade(&w.0);
        std::thread::spawn(move || {
            while let Some(a) = weak.upgrade() {
                let new = crate::endtask::uses(&ids);
                let Ok(mut g) = a.lock() else { return };
                // (redrawn when a number as it's shown changed)
                let shown = |m: &HashMap<u64, Use>| m.iter().map(|(k, u)| (*k, size(u.bytes))).collect::<HashMap<_, _>>();
                let changed = shown(&g.now) != shown(&new);
                g.now = new;
                drop(g);
                drop(a);
                if changed { crate::pages::redraw(); }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        w
    }
    pub fn of(&self, id: u64) -> Option<u64> { self.0.lock().ok()?.now.get(&id).map(|u| u.bytes).filter(|b| *b > 0) }
    /// it can be ended from here (not Monolith's own, nor anything of the desktop's)
    pub fn can(&self, id: u64) -> bool { self.0.lock().is_ok_and(|g| g.now.get(&id).is_some_and(|u| !u.pids.is_empty())) }
    /// pressed once, waiting for the second
    pub fn armed(&self, id: u64) -> bool { self.0.lock().is_ok_and(|g| g.armed.is_some_and(|(i, at)| i == id && at.elapsed() < ARMED)) }
    /// End pressed: the first arms it (None), the second ends it: the windows that go with it
    pub fn press(&self, id: u64) -> Option<Vec<u64>> {
        if !self.can(id) { return None; }
        let ready = self.armed(id);
        let Ok(mut g) = self.0.lock() else { return None };
        if !ready {
            g.armed = Some((id, Instant::now()));
            std::thread::spawn(|| { std::thread::sleep(ARMED + Duration::from_millis(60)); crate::pages::redraw(); });
            return None;
        }
        g.armed = None;
        let pids = g.now.get(&id)?.pids.clone();
        let gone: Vec<u64> = g.now.iter().filter(|(_, u)| u.pids.iter().any(|p| pids.contains(p))).map(|(k, _)| *k).collect();
        for k in &gone { g.now.remove(k); }
        crate::endtask::end_softly(pids);
        Some(gone)
    }
}

/// "1.4 GiB", "320 MiB"
pub fn size(b: u64) -> String { let m = b as f64 / 1_048_576.0; if m >= 1000.0 { format!("{:.1} GiB", m / 1024.0) } else { format!("{:.0} MiB", m.max(1.0)) } }

/// what's each window's own of the processes it reaches (`all`: window → its app's processes): a
/// window whose app is wholly inside another's keeps them, the other gives them up
pub fn own(all: &HashMap<u64, Vec<i32>>) -> HashMap<u64, Vec<i32>> {
    let sets: HashMap<u64, HashSet<i32>> = all.iter().map(|(k, v)| (*k, v.iter().copied().collect())).collect();
    all.iter().map(|(k, v)| {
        let me = &sets[k];
        let inner: Vec<&HashSet<i32>> = sets.values().filter(|o| !o.is_empty() && o.len() < me.len() && o.is_subset(me)).collect();
        (*k, v.iter().copied().filter(|p| !inner.iter().any(|o| o.contains(p))).collect())
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_its_own_not_steams() {
        let all = HashMap::from([(1, vec![30, 31, 33, 34]), (2, vec![33, 34]), (3, vec![33, 34]), (4, vec![50]), (5, vec![])]);
        let o = own(&all);
        assert_eq!((&o[&1], &o[&2], &o[&3], &o[&4]), (&vec![30, 31], &vec![33, 34], &vec![33, 34], &vec![50]));
        assert!(o[&5].is_empty());
        assert_eq!((size(5 << 20), size(1536 << 20), size(0)), ("5 MiB".into(), "1.5 GiB".into(), "1 MiB".into()));
    }

    #[test]
    fn two_presses() {
        let w = Watch::default();
        w.0.lock().unwrap().now = HashMap::from([(1, Use { bytes: 5, pids: vec![-5] }), (2, Use::default())]);
        assert!(w.press(2).is_none() && !w.armed(2));
        assert!(w.press(1).is_none() && w.armed(1) && !w.armed(2));
        w.0.lock().unwrap().armed = Some((1, Instant::now() - ARMED * 2));
        assert!(!w.armed(1));
    }
}
