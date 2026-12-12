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
}

type Key = (PathBuf, i64);

struct Queue {
    jobs: Mutex<VecDeque<Key>>,
    wake: Condvar,
}

pub struct Sizes {
    queue: Arc<Queue>,
    rx: Receiver<(Key, Total)>,
    map: HashMap<Key, Option<Total>>,
}

/// a folder's bytes, without going into links or other drives
pub fn total(root: &Path) -> Total {
    let dev = std::fs::symlink_metadata(root).map(|m| m.dev()).ok();
    let mut stack = vec![root.to_path_buf()];
    let (mut bytes, mut files) = (0u64, 0u64);
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            files += 1;
            if files > MOST {
                return Total { bytes, more: true };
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
    Total { bytes, more: false }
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
                let t = total(&key.0);
                if tx.send((key, t)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Sizes { queue, rx, map: HashMap::new() }
    }

    /// a folder's total, if it is counted yet (asked for if not)
    pub fn get(&mut self, path: &Path, mtime: i64) -> Option<Total> {
        while let Ok((k, t)) = self.rx.try_recv() {
            self.map.insert(k, Some(t));
        }
        let key = (path.to_path_buf(), mtime);
        if let Some(v) = self.map.get(&key) {
            return *v;
        }
        if self.map.len() > 4000 {
            self.map.retain(|_, v| v.is_some());
        }
        self.map.insert(key.clone(), None);
        let mut jobs = self.queue.jobs.lock().unwrap();
        jobs.push_back(key);
        // (what was scrolled past is let go: asked for again if it comes back)
        while jobs.len() > 300 {
            if let Some(old) = jobs.pop_front() {
                self.map.remove(&old);
            }
        }
        self.queue.wake.notify_one();
        None
    }

    /// counted again from now on (something was copied, moved or deleted)
    pub fn forget(&mut self) {
        self.map.retain(|_, v| v.is_none());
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
