//! How much a folder holds, all the way down (the list's Size column): added up on a thread of
//! its own for the folders on show, one at a time, and kept until the folder changes. A huge
//! one stops counting at a point and says "more than".

use std::collections::{HashMap, VecDeque};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};

/// the most files one folder is counted to
const MOST: u64 = 400_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Total {
    pub bytes: u64,
    /// stopped at MOST: the folder holds more
    pub more: bool,
    /// some of it couldn't be read: at least this much (#205)
    pub missed: bool,
}

type Key = (PathBuf, i64);

/// the totals counted so far, by folder (and its time when counted): what sorting by Size goes
/// by, as the list shows them (#201)
static DONE: std::sync::LazyLock<Mutex<HashMap<PathBuf, (i64, u64)>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// a folder's total if it has been counted as it is now
pub fn known(path: &Path, mtime: i64) -> Option<u64> {
    DONE.lock().unwrap().get(path).filter(|(m, _)| *m == mtime).map(|(_, b)| *b)
}

struct Queue {
    /// what to count, with the round it was asked in
    jobs: Mutex<VecDeque<(Key, u64)>>,
    wake: Condvar,
}

pub struct Sizes {
    queue: Arc<Queue>,
    rx: Receiver<(Key, u64, Total)>,
    map: HashMap<Key, Option<Total>>,
    /// the round: a count asked for before the last forget() (begun before a copy finished) is
    /// of how it was, and isn't kept (#207)
    round: u64,
    /// totals came in since `fresh()` was last asked
    fresh: bool,
}

/// a folder's bytes, without going into links or other drives
pub fn total(root: &Path) -> Total {
    let dev = std::fs::symlink_metadata(root).map(|m| m.dev()).ok();
    let mut stack = vec![root.to_path_buf()];
    let (mut bytes, mut files) = (0u64, 0u64);
    let mut missed = false;
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            missed = true;
            continue;
        };
        for e in rd {
            let Some(m) = e.ok().and_then(|e| e.metadata().ok().map(|m| (e, m))) else {
                missed = true;
                continue;
            };
            let (e, m) = m;
            files += 1;
            if files > MOST {
                return Total { bytes, more: true, missed };
            }
            if m.is_dir() {
                if Some(m.dev()) == dev {
                    stack.push(e.path());
                }
            } else if !m.file_type().is_symlink() {
                bytes += m.len();
            }
        }
    }
    Total { bytes, more: false, missed }
}

impl Sizes {
    pub fn new(ctx: &egui::Context) -> Sizes {
        let queue = Arc::new(Queue { jobs: Mutex::new(VecDeque::new()), wake: Condvar::new() });
        let (tx, rx) = channel();
        let (q, ctx) = (queue.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let key = {
                    let mut jobs = q.jobs.lock().unwrap();
                    loop {
                        if let Some(k) = jobs.pop_back() {
                            break k;
                        }
                        jobs = q.wake.wait(jobs).unwrap();
                    }
                };
                let t = total(&key.0 .0);
                if tx.send((key.0, key.1, t)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Sizes { queue, rx, map: HashMap::new(), round: 0, fresh: false }
    }

    /// a folder's total, if it is counted yet (asked for if not)
    pub fn get(&mut self, path: &Path, mtime: i64) -> Option<Total> {
        self.take_in();
        let key = (path.to_path_buf(), mtime);
        if let Some(v) = self.map.get(&key) {
            return *v;
        }
        // (too many kept: the counted ones let go (counted again when shown); the ones being
        // counted stay, so they aren't asked for twice (#206))
        if self.map.len() > 4000 {
            self.map.retain(|_, v| v.is_none());
        }
        self.map.insert(key.clone(), None);
        let mut jobs = self.queue.jobs.lock().unwrap();
        jobs.push_back((key, self.round));
        // (what was scrolled past is let go: asked for again if it comes back)
        while jobs.len() > 300 {
            if let Some((old, _)) = jobs.pop_front() {
                self.map.remove(&old);
            }
        }
        self.queue.wake.notify_one();
        None
    }

    fn take_in(&mut self) {
        while let Ok((k, round, t)) = self.rx.try_recv() {
            if round == self.round {
                let mut done = DONE.lock().unwrap();
                if done.len() > 20_000 {
                    done.clear();
                }
                done.insert(k.0.clone(), (k.1, t.bytes));
                self.map.insert(k, Some(t));
                self.fresh = true;
            }
        }
    }

    /// whether totals came in since last asked
    pub fn fresh(&mut self) -> bool {
        self.take_in();
        std::mem::take(&mut self.fresh)
    }

    /// counted again from now on (something was copied, moved or deleted; F5): what is being
    /// counted too, as it may be of before (#207)
    pub fn forget(&mut self) {
        self.round += 1;
        self.map.clear();
        DONE.lock().unwrap().clear();
        self.queue.jobs.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_added_up_all_the_way_down() {
        let d = std::env::temp_dir().join(format!("strata-sizes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("one"), vec![7u8; 10_000]).unwrap();
        std::fs::write(d.join("a/b/two"), vec![7u8; 30_000]).unwrap();
        std::os::unix::fs::symlink(&d, d.join("a/loop")).unwrap();
        let t = total(&d);
        assert!(!t.more);
        assert_eq!(t.bytes, 40_000);
        let _ = std::fs::remove_dir_all(&d);
    }
}
