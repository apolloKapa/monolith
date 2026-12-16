//! The side bar's folder tree (as Thunar's tree pane): the folders in each folder, read on a
//! thread when it is opened, and which are open.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct Tree {
    /// the folders in a folder (sorted), once read
    pub kids: HashMap<PathBuf, Vec<PathBuf>>,
    pub open: HashSet<PathBuf>,
    asked: HashSet<PathBuf>,
    /// the folder last shown: its way down is opened once when it changes
    pub followed: Option<PathBuf>,
    tx: Sender<(PathBuf, Vec<PathBuf>)>,
    rx: Receiver<(PathBuf, Vec<PathBuf>)>,
}

impl Tree {
    pub fn new() -> Tree {
        let (tx, rx) = channel();
        Tree { kids: HashMap::new(), open: HashSet::new(), asked: HashSet::new(), followed: None, tx, rx }
    }

    /// the folders in `dir` (None while they are read)
    pub fn kids_of(&mut self, dir: &Path, hidden: bool, ctx: &egui::Context) -> Option<Vec<PathBuf>> {
        while let Ok((d, v)) = self.rx.try_recv() {
            self.asked.remove(&d);
            self.kids.insert(d, v);
        }
        if let Some(v) = self.kids.get(dir) {
            return Some(v.iter().filter(|p| hidden || !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).cloned().collect());
        }
        self.refresh(dir, ctx);
        None
    }

    /// read again, what was read shown until then: a folder opened in the tree, and every open
    /// one on F5 (only folders on show in a pane are watched: changes made by another app in
    /// one only open in the tree stayed unseen (#262))
    pub fn refresh(&mut self, dir: &Path, ctx: &egui::Context) {
        if self.asked.insert(dir.to_path_buf()) {
            let (tx, d, ctx) = (self.tx.clone(), dir.to_path_buf(), ctx.clone());
            std::thread::spawn(move || {
                let mut v: Vec<PathBuf> = std::fs::read_dir(&d).map(|rd| rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) || (e.file_type().is_ok_and(|t| t.is_symlink()) && e.path().is_dir())).map(|e| e.path()).collect()).unwrap_or_default();
                v.sort_by(|a, b| crate::util::natural_cmp(&a.file_name().unwrap_or_default().to_string_lossy(), &b.file_name().unwrap_or_default().to_string_lossy()));
                let _ = tx.send((d, v));
                ctx.request_repaint();
            });
        }
    }

    pub fn refresh_open(&mut self, ctx: &egui::Context) {
        let open: Vec<PathBuf> = self.kids.keys().filter(|k| self.open.contains(*k)).cloned().collect();
        for d in open {
            self.refresh(&d, ctx);
        }
    }

    /// read again (something changed in it)
    pub fn forget(&mut self, dir: &Path) {
        self.kids.remove(dir);
    }

    /// the way down to `to` opened (from `root`)
    pub fn open_to(&mut self, root: &Path, to: &Path) {
        if let Ok(rest) = to.strip_prefix(root) {
            let mut at = root.to_path_buf();
            self.open.insert(at.clone());
            for c in rest.parent().map(|p| p.components().collect::<Vec<_>>()).unwrap_or_default() {
                at.push(c);
                self.open.insert(at.clone());
            }
        }
    }
}
