//! The window's state, and everything it does: going places, selecting, the work started from
//! menus and keys. What is drawn is in ui.rs; it only ever asks for things by adding an `Action`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;

use egui::{Key, Modifiers};

use crate::actions::Custom;
use crate::clip::Clip;
use crate::convert::{self, Target};
use crate::dir::{self, Entry, Place};
use crate::git::{self, Repos};
use crate::icons::Icons;
use crate::keys;
use crate::lan;
use crate::marks::{self, Folders, Marks};
use crate::mime::Kind;
use crate::ops::{self, Conflict, JobRef, Undo};
use crate::net;
use crate::places::{self, Drive, Spot};
use crate::preview::Preview;
use crate::recent;
use crate::rename;
use crate::search::{self, Search};
use crate::sizes::Sizes;
use crate::settings::{Look, Settings, View};
use crate::share;
use crate::theme::{self, Colours, Theme};
use crate::thumbs::Thumbs;
use crate::tree::Tree;
use crate::{open, util};
use crate::i18n::{tr, trf};

/// (tab, pane in it)
pub type PaneId = (usize, usize);

/// what is said once paths were copied
pub fn paths_said(n: usize) -> String {
    if n == 1 { tr("Copied the path").to_string() } else { trf("Copied {} paths", &[&n]) }
}

/// "Moving 3 things" once it is over: "Moved 3 things"
pub fn done_text(title: &str) -> String {
    // (the past tense a text of its own with the rest put in, so a language can set it apart)
    for (doing, done) in [(tr("Moving"), words!("Moved{}")), (tr("Copying"), words!("Copied{}")), (tr("Deleting"), words!("Deleted{}")), (tr("Converting"), words!("Converted{}")), (tr("Extracting"), words!("Extracted{}")), (tr("Installing"), words!("Installed{}")), (tr("Restoring"), words!("Put back{}")), (tr("Emptying"), words!("Emptied{}")), (tr("Undoing"), words!("Undone{}")), (tr("Making"), words!("Made{}"))] {
        if let Some(rest) = title.strip_prefix(doing) {
            return trf(done, &[&rest]);
        }
    }
    trf("Done: {}", &[&title])
}

pub struct Rename {
    pub path: PathBuf,
    pub text: String,
    pub fresh: bool,
}

/// the selection: its paths, and a number that changes with every change to them (what the
/// status bar's summary is kept by, Pane::sel_info). Read it as the set it is; change it only
/// through these, so the number moves
#[derive(Default, Clone, Debug)]
pub struct Sel {
    set: HashSet<PathBuf>,
    version: u64,
}

static SEL_GEN: AtomicU64 = AtomicU64::new(1);
fn sel_gen() -> u64 {
    SEL_GEN.fetch_add(1, Ordering::Relaxed)
}

impl Sel {
    pub fn insert(&mut self, p: PathBuf) -> bool {
        self.version = sel_gen();
        self.set.insert(p)
    }
    pub fn remove(&mut self, p: &Path) -> bool {
        self.version = sel_gen();
        self.set.remove(p)
    }
    pub fn clear(&mut self) {
        if !self.set.is_empty() {
            self.version = sel_gen();
            self.set.clear();
        }
    }
    pub fn retain(&mut self, f: impl FnMut(&PathBuf) -> bool) {
        let n = self.set.len();
        self.set.retain(f);
        if self.set.len() != n {
            self.version = sel_gen();
        }
    }
    pub fn version(&self) -> u64 {
        self.version
    }
}

impl std::ops::Deref for Sel {
    type Target = HashSet<PathBuf>;
    fn deref(&self) -> &HashSet<PathBuf> {
        &self.set
    }
}

impl FromIterator<PathBuf> for Sel {
    fn from_iter<I: IntoIterator<Item = PathBuf>>(it: I) -> Self {
        Sel { set: it.into_iter().collect(), version: sel_gen() }
    }
}

/// what the status bar says of the selection: how many, how many are files and their bytes, the
/// one when it's one
#[derive(Clone, Default)]
pub struct SelInfo {
    pub count: usize,
    pub files: usize,
    pub bytes: u64,
    pub one: Option<Entry>,
}

pub struct Pane {
    pub place: Place,
    /// the archive copy it shows, held so no clean-up takes it away meanwhile (#643)
    pub inside_hold: Option<std::fs::File>,
    /// where each thing is drawn when the folder is arranged freely (else empty): the arrow keys
    /// go to the nearest one that way (#386)
    pub slots: Vec<egui::Rect>,
    /// this pane, whatever tab it ends up in or its place among the tabs; and how many times it
    /// has gone somewhere: an archive opened (unpacked a while) goes there only in the same pane,
    /// and only if nothing else was opened in it meanwhile (#234, #235)
    pub uid: u64,
    pub went: u64,
    pub entries: Vec<Entry>,
    /// what is on show (hidden files and the filter taken out), as places in `entries`
    pub shown: Vec<usize>,
    pub selected: Sel,
    /// (the summary of the selection, kept while neither it nor what's shown changes: it was
    /// worked out from every shown file each frame, 16 ms with 50 000 selected)
    sel_cache: std::cell::RefCell<Option<((u64, usize, usize, usize), f64, SelInfo)>>,
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
    pub loading: bool,
    /// something changed while it was being read: read again when that is done
    pub stale: bool,
    pub error: Option<String>,
    pub generation: u64,
    pub filter: String,
    /// what is shown narrowed besides the name: its kind, how new, how big
    pub filters: search::Filters,
    /// picking for another app (the file chooser): its filter, and whether only folders are
    /// picked (#116)
    pub pick_rule: Option<(Option<crate::chooser::Filter>, bool)>,
    pub filtering: bool,
    pub focus_filter: bool,
    /// bring this one into view
    pub reveal: Option<usize>,
    pub select_after: Vec<PathBuf>,
    /// …and their properties shown once they are
    pub props_after: bool,
    pub rename: Option<Rename>,
    pub edit_path: Option<(String, bool)>,
    /// Tab was pressed in the path being typed: the folder completed (ui.rs), and the folders it
    /// could be when there are several
    pub complete: bool,
    pub completions: Vec<String>,
    pub band: Option<egui::Pos2>,
    /// the rubber band's box as last drawn (content coordinates): it fades out from there when let go
    pub band_last: Option<egui::Rect>,
    pub typed: String,
    pub typed_at: f64,
    pub to_top: bool,
    /// how many across (the icon view) and how many fit on a page: for the arrow keys
    pub cols: usize,
    pub page: usize,
    /// when it last went somewhere (or changed how it shows things): what is shown glides in
    pub arrived: f64,
    /// the filter looking in the folders inside too (what it found is what is shown)
    pub search: Option<Search>,
    /// when to start (or start again) that search: a moment after the typing stops
    pub search_due: Option<f64>,
    /// Enter pressed before a search below found anything: the first it finds for this text gets
    /// selected (#639)
    pub pick_first: Option<String>,
    /// a kept search run here: whether it looks in the folders inside (None: as the setting says)
    pub below: Option<bool>,
    /// this folder's own way of being shown (Settings: each folder remembers it)
    pub look: Option<Look>,
    /// the compact view: how many go down a column (the arrows across move by that)
    pub rows: usize,
    /// side by side and compared: what differs here from the other side, by path
    pub diffs: HashMap<PathBuf, crate::compare::Diff>,
    /// counted up each time what is shown is worked out again (the same number of things can be
    /// other ones (#760))
    pub shown_rev: u64,
    /// how far it is scrolled (kept for a closed tab), and where to scroll once it is read
    pub scroll: egui::Vec2,
    pub scroll_to: Option<egui::Vec2>,
}

impl Pane {
    pub fn new(place: Place) -> Pane {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Pane {
            place,
            inside_hold: None,
            slots: Vec::new(),
            pick_rule: None,
            uid: NEXT.fetch_add(1, Ordering::Relaxed),
            went: 0,
            entries: Vec::new(),
            shown: Vec::new(),
            selected: Sel::default(),
            sel_cache: std::cell::RefCell::new(None),
            anchor: None,
            cursor: None,
            back: Vec::new(),
            forward: Vec::new(),
            loading: false,
            stale: false,
            error: None,
            generation: 0,
            filter: String::new(),
            filters: search::Filters::default(),
            filtering: false,
            focus_filter: false,
            reveal: None,
            select_after: Vec::new(),
            props_after: false,
            rename: None,
            edit_path: None,
            complete: false,
            completions: Vec::new(),
            band: None,
            band_last: None,
            typed: String::new(),
            typed_at: 0.0,
            to_top: false,
            cols: 1,
            page: 10,
            arrived: 0.0,
            search: None,
            search_due: None,
            pick_first: None,
            below: None,
            look: None,
            rows: 1,
            diffs: HashMap::new(),
            shown_rev: 0,
            scroll: egui::Vec2::ZERO,
            scroll_to: None,
        }
    }

    /// how this pane shows things: its folder's own way, else the default
    pub fn look_in(&self, s: &Settings) -> Look {
        self.look.unwrap_or_else(|| s.saved_look.unwrap_or(Look::of(s)))
    }

    pub fn entry(&self, i: usize) -> &Entry {
        &self.entries[self.shown[i]]
    }

    /// the folder as it was just read, in place of what was shown
    pub fn set_entries(&mut self, entries: Vec<Entry>, s: &Settings) {
        // (the cursor stays on its thing, wherever that now is)
        let at = self.cursor.and_then(|c| self.shown.get(c)).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        // (where a Shift-click starts from kept by itself (#313))
        let from = self.anchor.and_then(|c| self.shown.get(c)).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        self.entries = entries;
        self.shown.clear();
        self.cursor = None;
        self.refilter(s);
        self.cursor = at.and_then(|p| self.index_of(&p));
        self.anchor = from.and_then(|p| self.index_of(&p)).or(self.cursor);
    }

    pub fn refilter(&mut self, s: &Settings) {
        let at = self.cursor.and_then(|c| self.shown.get(c)).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        let from = self.anchor.and_then(|c| self.shown.get(c)).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        let look = self.look_in(s);
        // (folders by the totals the Size column shows, when it shows them (#201))
        let totals = |e: &Entry| crate::sizes::known(&e.path, e.mtime);
        let by_totals = s.folder_sizes && self.place != Place::Trash && look.sort == dir::SortBy::Size;
        dir::sort_with(&mut self.entries, look.sort, look.descending, s.folders_first, by_totals.then_some(&totals as &dyn Fn(&Entry) -> Option<u64>));
        if self.place == Place::Recent {
            // (Recent: the newest first, always)
            self.entries.sort_by(|a, b| b.used.cmp(&a.used));
        } else if self.search.is_some() && look.sort == dir::SortBy::Name && !look.descending {
            // (found below: what is called what was typed first, then the nearest)
            let q = self.filter.clone();
            let root_depth = self.place.dir().map_or(0, |d| d.components().count());
            self.entries.sort_by_cached_key(|e| (search::rank(&e.name, &q), e.path.components().count().saturating_sub(root_depth), !e.is_dir, e.name.to_lowercase()));
        }
        let words = search::words(&self.filter);
        // (picked by hand one by one: a hidden one is shown too, else it would be copied unseen)
        let trash = matches!(self.place, Place::Trash | Place::Collection);
        let (filters, now) = (self.filters, util::now());
        self.shown_rev += 1;
        self.shown = (0..self.entries.len()).filter(|&i| {
            let e = &self.entries[i];
            (s.hidden || trash || !e.hidden) && (words.is_empty() || search::matches(&e.name, &words)) && filters.keep(e, now) && self.pick_rule.as_ref().is_none_or(|(f, dirs)| e.is_dir || (!dirs && f.as_ref().is_none_or(|f| crate::chooser::allows(f, &e.name, &e.mime))))
        }).collect();
        self.cursor = at.and_then(|p| self.index_of(&p));
        self.anchor = from.and_then(|p| self.index_of(&p)).or(self.cursor);
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.shown.iter().position(|&i| self.entries[i].path == path)
    }

    /// what is selected, in the order it is shown
    pub fn selection(&self) -> Vec<Entry> {
        if self.selected.is_empty() {
            return Vec::new();
        }
        self.shown.iter().map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path)).cloned().collect()
    }

    /// the selection summed up, for what's drawn each frame: worked out again when the selection
    /// or what's shown changes, and at most every quarter second besides (sizes that come later)
    pub fn sel_info(&self, now: f64) -> SelInfo {
        if self.selected.is_empty() {
            return SelInfo::default();
        }
        let key = (self.selected.version(), self.shown.len(), self.entries.len(), self.entries.as_ptr() as usize);
        if let Some((k, at, info)) = &*self.sel_cache.borrow() {
            if *k == key && (now - at).abs() < 0.25 {
                return info.clone();
            }
        }
        let mut info = SelInfo::default();
        for e in self.shown.iter().map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path)) {
            info.count += 1;
            if !e.is_dir {
                info.files += 1;
                info.bytes += e.size;
            }
            if info.count == 1 {
                info.one = Some(e.clone());
            }
        }
        if info.count != 1 {
            info.one = None;
        }
        *self.sel_cache.borrow_mut() = Some((key, now, info.clone()));
        info
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected.clear();
        if i < self.shown.len() {
            self.selected.insert(self.entry(i).path.clone());
            self.cursor = Some(i);
            self.anchor = Some(i);
        }
    }

    pub fn toggle(&mut self, i: usize) {
        let p = self.entry(i).path.clone();
        if !self.selected.remove(&p) {
            self.selected.insert(p);
        }
        self.cursor = Some(i);
        self.anchor = Some(i);
    }

    pub fn range_to(&mut self, i: usize) {
        let a = self.anchor.unwrap_or(i).min(self.shown.len().saturating_sub(1));
        self.selected.clear();
        for k in a.min(i)..=a.max(i) {
            self.selected.insert(self.entry(k).path.clone());
        }
        self.cursor = Some(i);
    }

    pub fn select_all(&mut self) {
        self.selected = self.shown.iter().map(|&i| self.entries[i].path.clone()).collect();
    }

    /// things from all over (Recent, Starred, the collection, a search below): each says where it is
    pub fn mixed(&self) -> bool {
        matches!(self.place, Place::Recent | Place::Starred | Place::Collection) || self.search.is_some()
    }

    /// no search, no filter: all the folder holds in sight (something just made, or asked for)
    pub fn show_all(&mut self) {
        self.end_search();
        self.filter.clear();
        self.filters = search::Filters::default();
        self.filtering = false;
    }

    /// the search below stopped, and what the folder holds shown again (from `reload`)
    pub fn end_search(&mut self) -> bool {
        self.search_due = None;
        self.search.take().is_some()
    }

    /// the folder whose changes this pane shows
    pub fn watched(&self) -> PathBuf {
        match &self.place {
            Place::Dir(p) => p.clone(),
            Place::Trash => util::data_dir().join("Trash/info"),
            Place::Recent => util::data_dir(),
            Place::Starred | Place::Collection => util::config_dir().join("strata"),
        }
    }
}

pub struct Tab {
    pub panes: Vec<Pane>,
    pub active: usize,
    /// side by side: the left one's share of the width (the line between them dragged)
    pub split: f32,
    /// the two sides compared (marks on what differs)
    pub compare: Option<crate::compare::Comparing>,
    /// kept at the front, narrower, without a close button
    pub pinned: bool,
}

impl Tab {
    pub fn new(panes: Vec<Pane>, active: usize) -> Tab {
        Tab { panes, active, split: 0.5, compare: None, pinned: false }
    }
}

/// where a tab moved from `from` towards `to` can go: pinned ones stay among the pinned (at the
/// front), the others after them
pub fn tab_slot(pinned: &[bool], from: usize, to: usize) -> usize {
    let pins = pinned.iter().filter(|p| **p).count();
    let to = to.min(pinned.len().saturating_sub(1));
    if pinned.get(from).copied().unwrap_or(false) { to.min(pins.saturating_sub(1)) } else { to.max(pins) }
}

/// the tabs to open from the ones kept: each one's sides (as they are kept: a path, "trash:"…),
/// the side in front and whether it is pinned; then the tab in front, and the ones whose folder
/// isn't there now, kept for next time. `there`: can this kept place be shown now
pub(crate) fn tabs_from(k: &marks::Kept, there: impl Fn(&str) -> bool) -> (Vec<(Vec<String>, usize, bool)>, usize, Vec<marks::Away>) {
    let mut front = k.front;
    let mut all: Vec<(String, Option<(String, String, usize)>, bool)> = k.tabs.iter().enumerate().map(|(i, t)| (t.clone(), k.splits.get(i).cloned().flatten(), i < k.pinned)).collect();
    // (the ones away last time put back where they were, to be tried again: each after the ones
    // put back before it, so two that stood side by side come back in their order, not turned
    // round (#916); a pinned one among the pinned and pinned again, the others after them (#915))
    let mut pins = k.pinned.min(all.len());
    let mut away = k.away.clone();
    away.sort_by_key(|a| a.at);
    for (n, a) in away.into_iter().enumerate() {
        let at = (a.at + n).min(all.len());
        let at = if a.pinned { at.min(pins) } else { at.max(pins) };
        if a.pinned {
            pins += 1;
        }
        all.insert(at, (a.place, a.split, a.pinned));
        if at <= front {
            front += 1;
        }
    }
    // (a folder gone since: its tab left out (kept for later), and the one in front still
    // the same tab)
    let f0 = front;
    let (mut out, mut left) = (Vec::new(), Vec::new());
    for (i, (t, split, pinned)) in all.into_iter().enumerate() {
        // (split: both sides, the same one in front (#102). Also with only one of them there:
        // the tab came back as that side alone and was kept so, the split lost for good (#914))
        let sides = match &split {
            Some((a, b, n)) if there(a) || there(b) => Some((vec![a.clone(), b.clone()], (*n).min(1))),
            _ if there(&t) => Some((vec![t.clone()], 0)),
            _ => None,
        };
        match sides {
            Some((sides, active)) => out.push((sides, active, pinned)),
            None => {
                if i < f0 {
                    front = front.saturating_sub(1);
                }
                left.push(marks::Away { at: out.len(), place: t, pinned, split });
            }
        }
    }
    // (not kept on forever: the last few)
    let extra = left.len().saturating_sub(8);
    left.drain(..extra);
    (out, front, left)
}

/// a place in a folder that was moved or renamed (was, now) goes with it: true when it did
pub(crate) fn place_follows(pl: &mut Place, pairs: &[(PathBuf, PathBuf)]) -> bool {
    if let Place::Dir(d) = pl {
        for (from, to) in pairs {
            if let Ok(rest) = d.strip_prefix(from) {
                *d = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
                return true;
            }
        }
    }
    false
}

/// does a tab's name or folder have every word typed in it (the tab list's search)
pub fn tab_matches(words: &[String], title: &str, path: &str) -> bool {
    words.iter().all(|w| search::matches(title, std::slice::from_ref(w)) || search::matches(path, std::slice::from_ref(w)))
}

pub enum Action {
    Go(PaneId, Place),
    Back(PaneId),
    Forward(PaneId),
    Up(PaneId),
    Reload,
    Focus(PaneId),
    Open(PaneId, Vec<Entry>),
    OpenWith(String, Vec<PathBuf>),
    /// …and made the default for this type ("Always")
    OpenWithAlways(String, Vec<PathBuf>, String),
    OpenWithAsk(Vec<PathBuf>, String),
    Run(PathBuf),
    NewTab(Place),
    CloseTab(usize),
    SwitchTab(usize),
    Split,
    NewWindow,
    /// a window to be shown to others
    Present,
    /// a tab's folder opened in a window of its own
    TabWindow(usize),
    /// Find copies' ticked ones, by group, looked at again before they go (#90)
    TrashCopies(Vec<(Vec<PathBuf>, HashSet<PathBuf>)>),
    /// a tab moved to another place in the row (pinned ones stay at the front)
    MoveTab(usize, usize),
    Pin(usize, bool),
    Copy(Vec<PathBuf>, bool),
    Paste(PathBuf),
    Transfer { sources: Vec<PathBuf>, dest: PathBuf, moving: bool },
    Trash(Vec<PathBuf>),
    DeleteAsk(Vec<PathBuf>),
    Restore(Vec<Entry>),
    PurgeAsk(Vec<Entry>),
    EmptyTrashAsk,
    Rename(PaneId, PathBuf),
    RenameDone(PaneId, PathBuf, String),
    NewFolder(PaneId),
    NewFile(PaneId),
    Convert(Vec<PathBuf>, Target, PathBuf),
    /// Compress…: how small first, then done
    CompressAsk(Vec<Entry>, PathBuf),
    Compress(Vec<PathBuf>, crate::smaller::Want, PathBuf),
    /// copies of the same file in a folder, found and shown
    FindCopies(PathBuf),
    /// a map of what fills a folder
    WhatFills(PaneId, PathBuf),
    /// an archive opened like a folder (unpacked into the cache first, once)
    OpenArchive(PaneId, PathBuf),
    /// Edit → Trim: asks from where to where first
    TrimAsk(PathBuf, Target),
    ConvertInside(Vec<PathBuf>, Kind, Target),
    Extract(Vec<PathBuf>, PathBuf),
    /// .ttf / .otf files put in your fonts folder
    InstallFonts(Vec<PathBuf>),
    /// a picture or a video as Monolith's wallpaper (#81)
    Wallpaper(PathBuf),
    /// how to get the rar program; its command, in a terminal (#82)
    RarAsk,
    RarGet(String),
    Bookmark(PathBuf, bool),
    Mount(String),
    Unmount(String),
    /// the whole drive a part is on taken out safely: every part let go, then switched off
    Remove(String),
    /// a folder in a window of its own
    WindowAt(PathBuf),
    Terminal(PathBuf),
    Properties(Vec<Entry>),
    /// text put on the clipboard, then the words said once it is there (and only then)
    CopyText(String, String),
    Undo,
    Resort,
    Colours(Colours),
    /// the corners: Monolith's Roundness followed, Strata's own
    Corners(bool, f32),
    Save,
    About,
    Settings,
    /// the drive switches changed: the helper started or stopped
    Automount,
    Toast(String),
    Duplicate(Vec<PathBuf>),
    Star(Vec<PathBuf>, bool),
    /// put in the collection (or taken out)
    Collect(Vec<PathBuf>, bool),
    /// the ones in it that aren't there any more taken out
    CollectionTidy,
    EmptyCollectionAsk,
    /// where the collection goes: copied into a folder, or (true) made into one archive
    CollectionAsk(bool),
    /// taken out of Recent (None: all of it, after asking)
    ForgetRecent(Vec<PathBuf>),
    ClearRecentAsk,
    /// more than one renamed at once: the question with the new names
    RenameMany(PaneId, Vec<PathBuf>),
    RenameManyDone(PaneId, Vec<PathBuf>, Vec<String>),
    /// a quick look at what is selected (Space)
    Look(PaneId),
    /// the folder something is in, with it selected (from Recent, Starred, a search)
    Reveal(PaneId, PathBuf),
    ConnectAsk(String),
    Connect { url: String, password: String, keep: bool },
    Disconnect(String),
    KeepServer(String, bool),
    Redo,
    /// links to these made in the folder
    MakeLinks(Vec<PathBuf>, PathBuf),
    /// a new file from one in ~/Templates
    FromTemplate(PaneId, PathBuf),
    Invert(PaneId),
    SelectPatternAsk(PaneId),
    SelectPattern(PaneId, String, bool),
    /// a highlight colour (None: taken off)
    Highlight(Vec<PathBuf>, Option<String>),
    SendMail(Vec<PathBuf>),
    SendBluetooth(Vec<PathBuf>),
    /// your own menu item (its place in the list), on these, from this folder
    Custom(usize, Vec<PathBuf>, PathBuf),
    /// the rights on these and what is inside: (files, folders, a file's run bit kept)
    SetRights(Vec<PathBuf>, u32, u32, bool),
    /// the song, its tags as changed, and as they were read (None: write them all)
    /// the tags changed (None: left alone), and what is told when they were written
    WriteTags(PathBuf, Vec<Option<String>>, Option<Arc<AtomicBool>>),
    Git(PathBuf, git::Cmd),
    GitCommitAsk(PathBuf),
    GitRestoreAsk(PathBuf, Vec<PathBuf>),
    /// a git command's output in a terminal (its words after "git")
    GitTerminal(PathBuf, String),
    ShareAsk(PathBuf),
    Share(share::Share),
    Unshare(String),
    NearbyAsk,
    OpenAsAdmin(PathBuf),
    /// the rights of each changed, away from the window (path, name, new mode, new group), then
    /// the Rights tab's look at them (these things) made again (#492)
    ChangeRights(Vec<(PathBuf, String, Option<u32>, Option<u32>)>, RightsShared, Vec<(PathBuf, String, bool)>),
    /// a folder arranged freely (or lined up again: its places forgotten)
    Arrange(PathBuf, bool),
    LineUp(PathBuf),
    /// things placed freely: (name, where)
    Place(PathBuf, Vec<(String, (f32, f32))>),
    /// the selection of this pane copied (or moved) into the other folder: asked first
    SendOver(PaneId, bool),
    /// where a copy went, with what came in selected
    ShowMade(PathBuf, Vec<PathBuf>),
    /// the tab closed last opened again; the closed tabs forgotten
    ReopenTab,
    ForgetClosed,
    /// the search in this pane kept by name (asked first), run again, forgotten
    SaveSearchAsk(PaneId),
    SaveSearch(PaneId, String),
    RunSearch(PaneId, usize),
    ForgetSearch(usize),
    /// the name typed and the filters taken off
    ClearSearch(PaneId),
    /// the two sides compared (or not), and the same-size files looked into too
    Compare(bool, bool),
}

pub struct RenameMany {
    pub id: PaneId,
    pub paths: Vec<PathBuf>,
    pub names: Vec<String>,
    pub rule: rename::Rule,
    /// what the rule makes of them, kept till it changes: each picture of the dialog asked the
    /// drive about every file again
    pub made: Option<RenameMade>,
}

pub struct RenameMade {
    pub rule: String,
    pub new: Vec<String>,
    pub said: Vec<Option<rename::DateSaid>>,
    pub problems: Vec<Option<String>>,
}

pub struct Connect {
    pub url: String,
    pub password: String,
    pub keep: bool,
    pub error: Option<String>,
    pub busy: bool,
    /// where the address field puts its cursor the first time
    pub fresh: bool,
    /// the connection this dialog started: only its answer closes it or is said in it, and one
    /// called off (Cancel) neither saves nor opens anything (#321, #322)
    pub req: Option<u64>,
}

/// a window picking for another app: what it asked, the filter on, the name to save under
pub struct Pick {
    pub ask: crate::chooser::Ask,
    pub filter: Option<usize>,
    pub name: String,
    /// this one is there already, and since when that is asked: the button says Replace
    pub replace: Option<(PathBuf, std::time::Instant)>,
    pub said: Option<String>,
    /// the app that asks, by the name people know it by
    pub by: Option<String>,
    /// the name's field given the keyboard, its name without the ending picked
    pub fresh: bool,
    /// the service was told that the window is there
    pub told: bool,
    /// the app's own questions, answered (in their order)
    pub choices: Vec<String>,
}

impl Pick {
    pub fn new(ask: crate::chooser::Ask) -> Pick {
        Pick { filter: ask.current, name: ask.name.clone(), by: crate::chooser::app_name(&ask.app), fresh: ask.save, choices: ask.choices.iter().map(|c| c.3.clone()).collect(), ask, replace: None, said: None, told: false }
    }

    /// what keeps a file from being saved as `name` in `here`
    fn trouble(here: &Path, name: &str) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
            return Some(if name.contains('/') { tr("A name can't have a / in it").into() } else { tr("Give it a name").into() });
        }
        if name.len() > 255 {
            return Some(tr("That name is too long").into());
        }
        let to = here.join(name);
        if to.is_dir() {
            return Some(trf("“{}” is a folder", &[&name]));
        }
        let open = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0);
        (!open(here)).then(|| tr("You can't save in this folder: pick another").into())
    }
}

/// one thing's rights, as looked at away from the window: every one of a big selection looked at
/// on each frame froze it (#492)
#[derive(Clone, Debug)]
pub struct RightsItem {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

/// …all of them, with the names of their owners and groups and the groups you are in
#[derive(Clone, Debug, Default)]
pub struct RightsSeen {
    pub items: Vec<RightsItem>,
    pub users: HashMap<u32, String>,
    pub groups: HashMap<u32, String>,
    pub mine: Vec<(u32, String)>,
}

pub type RightsShared = Arc<std::sync::Mutex<Option<RightsSeen>>>;

/// looked at (again) on the calling thread: run on a worker
pub fn look_at_rights(things: &[(PathBuf, String, bool)]) -> RightsSeen {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut seen = RightsSeen { mine: util::my_groups(), ..Default::default() };
    for (path, name, is_dir) in things {
        if let Ok(m) = std::fs::metadata(path) {
            seen.users.entry(m.uid()).or_insert_with(|| util::user_name(m.uid()));
            seen.groups.entry(m.gid()).or_insert_with(|| util::group_name(m.gid()));
            seen.items.push(RightsItem { path: path.clone(), name: name.clone(), is_dir: *is_dir, mode: m.permissions().mode(), uid: m.uid(), gid: m.gid() });
        }
    }
    seen
}

pub struct Props {
    pub entries: Vec<Entry>,
    pub size: Arc<AtomicU64>,
    pub done: Arc<AtomicBool>,
    pub stop: Arc<AtomicBool>,
    /// 0 about it, 1 rights, 2 emblems, 3 the song's tags
    pub tab: u8,
    /// the song's tags, as read (and being changed)
    pub tags: Option<Result<crate::tags::Form, String>>,
    /// …being read, away from the window (ffprobe on a slow drive froze it (#143))
    pub tags_rx: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    /// …to be read again, what was typed kept: the file changed (#866)
    pub tags_again: bool,
    /// why what it is about can't be looked at now: gone, or not to be reached (#869)
    pub away: Option<String>,
    /// picking an icon of its own: the words looked for
    pub picking: Option<String>,
    /// its checksums, being read or read (the Checksum tab), and one pasted in to compare
    pub sums: Option<Arc<crate::sums::Sums>>,
    pub pasted: String,
    /// when the photo was taken, read once with the size, away from the window (read again on
    /// each frame, it froze it on a slow drive (#485))
    pub taken: Arc<std::sync::OnceLock<Option<crate::exif::Taken>>>,
    /// when the file was last looked at again: replaced while this is open, all it says is
    /// read again together (#486)
    pub checked: f64,
    /// the Rights tab's look at them, made away from the window (#492)
    pub rights: RightsShared,
    pub rights_asked: bool,
}

/// the thing nearest to `from` in the direction `dir` (a unit step along x or y), straight ahead
/// counted nearer than to the side; `from` itself when there is none that way
pub fn nearest_toward(slots: &[egui::Rect], from: usize, dir: egui::Vec2) -> usize {
    let Some(here) = slots.get(from).map(|r| r.center()) else { return from };
    let mut best = (f32::INFINITY, from);
    for (i, r) in slots.iter().enumerate() {
        let d = r.center() - here;
        let ahead = d.x * dir.x + d.y * dir.y;
        if i == from || ahead < 1.0 || !r.is_finite() {
            continue;
        }
        let side = (d.x * dir.y - d.y * dir.x).abs();
        let score = ahead + side * 2.0;
        if score < best.0 {
            best = (score, i);
        }
    }
    best.1
}

/// things grouped by the folder each is in: a link made beside each one, not all beside the first
/// (from Recent, Starred or a search below, they are from all over (#454))
pub fn beside_each(paths: &[PathBuf]) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut out: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for p in paths {
        let Some(d) = p.parent() else { continue };
        match out.iter_mut().find(|(x, _)| x == d) {
            Some((_, v)) => v.push(p.clone()),
            None => out.push((d.to_path_buf(), vec![p.clone()])),
        }
    }
    out
}

/// what Samba is asked, and what came of it
pub enum ShareDid {
    Listed,
    Asked(PathBuf),
    Add(share::Share),
    Remove(String),
    Added(String),
    Removed(String),
    Failed(String),
}

/// a card's photos being counted for the import question, away from the window: it opens at
/// once, and closing it stops the count (#420)
pub struct Counting {
    pub rx: Receiver<(usize, usize, bool)>,
    stop: Arc<AtomicBool>,
}

impl Drop for Counting {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub enum Dialog {
    /// the window asked to close while copies or other work go on
    Closing,
    /// what is to be deleted, with which file each was when asked (#225)
    Delete(Vec<PathBuf>, Vec<Option<ops::Same>>),
    Purge(Vec<Entry>, Vec<Option<ops::Same>>),
    /// what was in the trash when asked: only that is deleted (#226)
    EmptyTrash(Vec<(PathBuf, PathBuf, Option<ops::Same>)>),
    /// names there already: each one's answer (Keep both at first), shown side by side with the
    /// one there; `reveal`: the pane to show what came in, once it is done
    Conflict { sources: Vec<PathBuf>, dest: PathBuf, moving: bool, clashes: Vec<Clash>, reveal: Option<PaneId> },
    /// the selection copied or moved into the other folder (side by side): asked first
    SendOver { sources: Vec<PathBuf>, dest: PathBuf, moving: bool, to: PaneId },
    /// the search in a pane kept: its name being typed
    SaveSearch { id: PaneId, name: String, fresh: bool },
    /// a picture on the clipboard, to be saved here as a file: its name and kind picked first
    PastePicture { dest: PathBuf, img: Arc<image::RgbaImage>, tex: egui::TextureHandle, name: String, webp: bool, fresh: bool },
    Properties(Props),
    OpenWith {
        paths: Vec<PathBuf>,
        mime: String,
        filter: String,
        /// the choice kept for the type (on from the start: chosen once, it was asked for again
        /// each time, the box to tick unseen)
        always: bool,
        /// asked because a file was opened that has no app yet
        none: bool,
    },
    About,
    Settings,
    RenameMany(RenameMany),
    Connect(Connect),
    ClearRecent,
    EmptyCollection,
    /// RAR picked with no rar program here: what it takes (#82)
    Rar,
    /// the collection copied into a folder, or (`pack`: the kinds, the one picked, the name) made
    /// into an archive there. `bytes`: its files together, `folders`: how many folders are in it;
    /// `same`: the ones that get another name, worked out for `same_for` (the folder typed)
    Collection { items: Vec<PathBuf>, bytes: u64, folders: usize, dest: String, near: Vec<(String, PathBuf)>, pack: Option<(Vec<Target>, usize, String)>, same: Vec<(PathBuf, std::ffi::OsString)>, same_for: Option<PathBuf>, fresh: bool },
    SelectPattern { id: PaneId, pattern: String, case: bool, fresh: bool },
    GitCommit { root: PathBuf, message: String, all: bool, since: u64 },
    GitRestore { root: PathBuf, paths: Vec<PathBuf> },
    /// `busy`: Samba being asked (the list, or a change), away from the window
    Share { share: share::Share, shared: bool, error: Option<String>, busy: bool },
    Nearby { rx: Option<Receiver<Result<Vec<lan::Found>, String>>>, found: Vec<lan::Found>, error: Option<String> },
    /// a camera's photos: copied from `from` (DCIM) into `to`?
    /// `n` photos and videos, `other` other files (copied along: the folder is copied whole (#418)),
    /// `more`: counting stopped, there are more (#419)
    Import { from: PathBuf, to: PathBuf, n: usize, other: usize, more: bool, counting: Option<Counting> },
    /// a drive's own program: run it?
    Autorun { program: PathBuf },
    /// copies found in a folder: the ones ticked go to the trash
    Copies { dir: PathBuf, hunt: Arc<crate::tidy::Hunt>, ticked: HashSet<PathBuf>, ticked_once: bool },
    /// what fills a folder: the map, and the folders gone into (by their place in their parent)
    Fills { pane: PaneId, dir: PathBuf, survey: Arc<crate::tidy::Survey>, into: Vec<usize> },
    /// a song or video cut: from, to (as typed: "1:05", "65.5"), and how long it is
    /// `len`: None while it is measured or when it couldn't be (#522, #523)
    /// `kinds`: videos, sounds, pictures; `turns`: what becomes another kind ("WAV → MP3"); `mb`: as typed
    Compress { paths: Vec<PathBuf>, dest: PathBuf, bytes: u64, kinds: [usize; 3], turns: Vec<String>, want: crate::smaller::Want, mb: String },
    Trim { path: PathBuf, target: Target, from: String, to: String, len: Option<f64>, measuring: Option<Receiver<Option<f64>>> },
}

/// a name that is there already, for the conflict question
pub struct Clash {
    /// the one coming and the one there (None when it can't be read)
    pub from: Option<Entry>,
    pub there: Option<Entry>,
    pub path: PathBuf,
    pub choice: Conflict,
    /// what Keep both would name the one coming
    pub both_name: String,
    /// the one there can go to a trash (a share, some drives: there is none)
    pub trash: bool,
}

/// a copy or move that ended this time (Settings has none of it: the status bar's list)
pub struct Finished {
    pub title: String,
    pub route: ops::Route,
    /// None: it went well; else what went wrong ("Stopped" when it was stopped)
    pub error: Option<String>,
    pub made: Vec<PathBuf>,
    /// what it didn't get to (tried again with Try the rest again)
    pub left: Vec<PathBuf>,
}

/// a tab closed (Ctrl+Shift+T opens it again): its folders, where it was, what was selected
pub struct Closed {
    pub at: usize,
    pub active: usize,
    pub pinned: bool,
    pub panes: Vec<ClosedPane>,
}

pub struct ClosedPane {
    pub place: Place,
    pub selected: Vec<PathBuf>,
    pub scroll: egui::Vec2,
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: f64,
    pub undo: bool,
    /// when it came (it slides up)
    pub at: f64,
}

/// a drive mounted or let go (in the background: polkit may be asking for the password)
pub enum DriveDone {
    Mounted(Result<PathBuf, String>),
    /// let go: the other parts of the same drive still in use (None: can't be told)
    Unmounted(Result<Option<Vec<PathBuf>>, String>),
    /// the whole drive taken out: switched off or ejected (true), or only let go (false)
    Removed(Result<bool, String>),
}

/// a server connected or let go (in the background)
pub enum NetDone {
    Connected { url: String, keep: bool, req: u64, r: Result<PathBuf, String> },
    Disconnected(Result<(), String>),
}

/// what a menu on the selection offers, worked out once when the selection changes
pub struct MenuCache {
    pub key: Vec<PathBuf>,
    pub targets: Vec<Target>,
    pub apps: Vec<&'static open::App>,
    pub mime: String,
    /// it can be the wallpaper, and there's a Monolith to show it
    pub wallpaper: bool,
    /// the rar program was here (the RAR row changes as it's installed)
    rar: bool,
}

/// what the folders selected hold, looked up on a thread when their menu opens
pub struct Inside {
    pub key: Vec<PathBuf>,
    pub rx: Receiver<(Vec<(Kind, usize, Vec<String>)>, bool)>,
    /// what was found, and whether the looking stopped before the end
    pub found: Option<(Vec<(Kind, usize, Vec<String>)>, bool)>,
    /// when it was looked at, and whether that look is done
    pub at: std::time::Instant,
    pub done: bool,
}

/// what the drawing code needs besides the panes
pub struct Sh {
    pub settings: Settings,
    pub theme: Theme,
    pub icons: Icons,
    pub thumbs: Thumbs,
    pub clip: Clip,
    pub actions: Vec<Action>,
    pub spots: Vec<Spot>,
    pub bookmarks: Vec<Spot>,
    pub drives: Vec<Drive>,
    pub menu: Option<MenuCache>,
    pub inside: Option<Inside>,
    pub jobs: Vec<JobRef>,
    pub undo: Vec<Undo>,
    pub toast: Option<Toast>,
    /// the drive being mounted or let go
    pub drive_busy: Option<String>,
    /// is udisks there (Settings: the drive switches)
    pub udisks: Option<bool>,
    /// the drives that can be picked to mount by themselves (Settings → Drives; looked at again
    /// with the side bar's drives while Settings is open)
    pub pickable: Vec<crate::udisks::Pickable>,
    /// the starred things
    pub stars: Vec<PathBuf>,
    /// when the stars' list was last seen changed: another window's star shows here too (#583)
    pub stars_stamp: Option<std::time::SystemTime>,
    /// what is in the collection, and when its list was last seen changed
    pub collected: Vec<PathBuf>,
    pub collected_stamp: Option<std::time::SystemTime>,
    /// the servers kept and connected
    pub servers: Vec<net::Server>,
    /// the server being connected or let go
    pub net_busy: Option<String>,
    /// the folders' totals (the list)
    pub sizes: Sizes,
    /// what was undone, to be done again
    pub redo: Vec<Undo>,
    pub marks: Marks,
    pub folders: Folders,
    pub customs: Vec<Custom>,
    pub repos: Repos,
    pub shares: Vec<share::Share>,
    pub tree: Tree,
    /// things dropped with the right button held: the menu asking what to do (where it is)
    pub drop_ask: Option<(Vec<PathBuf>, PathBuf, egui::Pos2)>,
    /// the drag on now was started with the right button
    pub drag_secondary: bool,
    /// files dropped from outside (another window or app): moved (true) or copied, as agreed with it
    pub drop_moving: Option<bool>,
    /// a drop from another app taken by a folder this frame (answered "done" only then (#119))
    pub drop_taken: bool,
    /// Strata running as root (Open as administrator)
    pub admin: bool,
    /// Settings: your own menu item being changed (its place), the command whose keys are
    /// being set (the next keys pressed)
    pub editing: Option<usize>,
    pub recording: Option<&'static str>,
    /// the copies and moves that ended this time, and whether their list is open (the status bar)
    pub finished: Vec<Finished>,
    pub jobs_open: bool,
    /// closes by itself once nothing is going on any more (asked while it worked)
    pub closing: bool,
    /// the progress window shown by itself (work on files that took more than a second), and the
    /// jobs it was closed away on (not shown again by itself for those)
    pub jobs_pop: bool,
    pub jobs_hid: std::collections::HashSet<u64>,
    /// the jobs it has a card for: the ones going on, and any just done whose card is closing
    pub jobs_cards: Vec<JobRef>,
    /// side by side: the other folder of the pane being drawn (where Copy to the other folder goes)
    pub other: Option<(PaneId, Place)>,
    /// how many closed tabs can be opened again
    pub closed: usize,
    /// the searches kept by name (the side bar's Searches)
    pub searches: Vec<search::Saved>,
    /// a window to be shown to others: no previews in it, whatever Settings says (`--present`)
    pub presenting: bool,
    pub searches_stamp: Option<std::time::SystemTime>,
    /// why they can't be read, when they can't
    pub searches_bad: Option<String>,
    /// the list of tabs open (to find one by its name), and what is typed in it
    pub tab_list: bool,
    pub tab_find: String,
}

impl Sh {
    /// the kept searches as the file has them now; not readable: the ones shown stay, and it is said
    fn read_searches(&mut self) {
        self.searches_stamp = search::saved_stamp();
        match search::saved() {
            Ok(all) => (self.searches, self.searches_bad) = (all, None),
            Err(e) => self.searches_bad = Some(e),
        }
    }

    pub fn act(&mut self, a: Action) {
        self.actions.push(a);
    }

    /// what the selection can be opened with and turned into
    pub fn menu_for(&mut self, sel: &[Entry]) -> &MenuCache {
        let key: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
        if self.menu.as_ref().is_none_or(|m| m.key != key || (!m.rar && crate::rar::here())) {
            let wallpaper = matches!(sel, [e] if !e.is_dir && crate::wallpaper::can(&e.path)) && crate::wallpaper::monolith().is_some();
            // (a file of no known type is any data: Open with still offered for it (#608))
            // (…or text, when that is what is in it: a few of them read, not a folder full)
            let few = sel.len() <= 20;
            let of = |e: &Entry| if e.is_dir { e.mime.clone() } else if few { open::type_of(&e.path, &e.mime) } else if e.mime.is_empty() { "application/octet-stream".to_string() } else { e.mime.clone() };
            let mime = sel.first().map(of).unwrap_or_default();
            let same = !mime.is_empty() && sel.iter().all(|e| of(e) == mime && !e.is_dir);
            self.menu = Some(MenuCache { key, targets: convert::targets_for(sel), apps: if same { open::apps_for(&mime) } else { Vec::new() }, mime: if same { mime } else { String::new() }, wallpaper, rar: crate::rar::here() });
        }
        self.menu.as_ref().unwrap()
    }

    /// what is inside the folders selected (None while it is being looked up)
    pub fn inside_of(&mut self, folders: &[PathBuf], ctx: &egui::Context) -> Option<&(Vec<(Kind, usize, Vec<String>)>, bool)> {
        // (looked at again after a few seconds, what was found shown meanwhile: a folder empty
        // when first looked at, with pictures put in since, still offered nothing (#134))
        let again = self.inside.as_ref().is_some_and(|i| i.key == folders && i.done && i.at.elapsed() > std::time::Duration::from_secs(3));
        if again || self.inside.as_ref().is_none_or(|i| i.key != folders) {
            let (tx, rx) = channel();
            let (f, ctx) = (folders.to_vec(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(convert::scan_inside(&f));
                ctx.request_repaint();
            });
            let found = if again { self.inside.take().and_then(|i| i.found) } else { None };
            self.inside = Some(Inside { key: folders.to_vec(), rx, found, at: std::time::Instant::now(), done: false });
        }
        let i = self.inside.as_mut().unwrap();
        if let Ok(v) = i.rx.try_recv() {
            i.found = Some(v);
            i.done = true;
            i.at = std::time::Instant::now();
        }
        i.found.as_ref()
    }
}

pub struct App {
    /// a job that, done, goes somewhere: an archive opened like a folder
    /// (the pane's uid, its `went` when asked, the archive)
    go_after: HashMap<u64, (u64, u64, PathBuf, bool)>,
    /// an archive Open is going into as a folder just now: to be put in Recent once it is (#990)
    archive_opened: Option<PathBuf>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub sh: Sh,
    pub dialog: Option<Dialog>,
    loader: dir::Loader,
    watcher: dir::Watcher,
    watch: theme::Watch,
    next_gen: u64,
    handled: HashSet<u64>,
    drives_rx: Option<Receiver<(Vec<Drive>, Option<Vec<crate::udisks::Pickable>>)>>,
    drives_at: f64,
    /// a drive came, went, was mounted or let go (places::watch_drives)
    drives_changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    drive_rx: Option<Receiver<DriveDone>>,
    /// the pane a drive was opened from (its uid, its `went`): gone to there only, if it is still
    /// there and went nowhere else meanwhile (#306); a server's the same (#307)
    drive_from: Option<(u64, u64)>,
    net_from: Option<(u64, u64)>,
    /// panes moved out of a drive or server being let go, to put back if it isn't (#305, #308)
    drive_moved: Vec<(u64, u64, Place)>,
    net_moved: Vec<(u64, u64, Place)>,
    net_req: u64,
    net_rx: Option<Receiver<NetDone>>,
    servers_rx: Option<Receiver<Vec<net::Server>>>,
    /// servers connected this time (shown while they are, kept or not)
    connected: Vec<String>,
    /// the quick look on show (Space)
    pub preview: Option<Preview>,
    /// when the dialog on show opened (it grows in)
    pub dialog_at: f64,
    pub dialog_shown: bool,
    font: String,
    title: String,
    first: bool,
    /// this frame's look: the pane it is for, the default, what was shown (look_in / look_out)
    frame_look: Option<(PaneId, Look, Look)>,
    /// the tabs as last kept (restore_tabs)
    tabs_kept: Option<marks::Kept>,
    /// kept tabs on a folder not there at the start (a drive not plugged in): kept on (#103)
    tabs_away: Vec<marks::Away>,
    /// picking for another app (the file chooser) (#116)
    pub pick: Option<Pick>,
    /// when folders' totals were last asked for, sorting by Size (#201)
    size_sort_at: f64,
    /// the last note of another window's moves read (#118)
    moves_seen: String,
    /// a drop from another app let go this frame, answered once the frame shows where it landed
    drop_answer: Option<crate::dragout::Answer>,
    /// this window keeps its tabs for next time: one opened on folders asked for (Super+E's home,
    /// a folder from another app) doesn't write over the kept ones (#101), nor one whose kept
    /// tabs couldn't be read (#645)
    keeps_tabs: bool,
    /// a failed save of the tabs: tried again from then (#644)
    tabs_retry: f64,
    /// files dragged out into other apps (Wayland)
    pub dragout: Option<crate::dragout::DragOut>,
    /// a drag handed to the compositor: its button's release never comes to us
    drag_out_sent: bool,
    /// that drag was let go over Strata's own window
    drag_own_dropped: bool,
    /// that drag was called off (Escape)
    drag_called_off: bool,
    /// a drag from outside is over the window (shown as one of Strata's own)
    drag_in: bool,
    /// the tab and its folders a drag was let go over, while its list is on the way
    drop_over: Option<(usize, Vec<Place>)>,
    /// the window's background in the shell's style (skin.rs)
    /// what floats over the window, coming and going
    pub pops: crate::pops::Pops,
    pub skin: crate::skin::Skin,
    /// text being put on the clipboard: whether it got there, the text, what to say
    /// (the last: what the clipboard has instead, when it didn't take the files copied)
    copy_rx: Option<Receiver<(Result<(), Option<String>>, String, String, Option<String>)>>,
    /// what an Undo or Redo running was taking back: put back in the list when it fails before
    /// doing anything (#85)
    undoing: HashMap<u64, Undo>,
    /// a pasted picture being saved: where, and how it went
    pub picture_rx: Option<Receiver<(PathBuf, Result<(), String>)>>,
    /// a job whose new files are shown in a pane when it ends (Copy to the other folder)
    reveal_jobs: HashMap<u64, PaneId>,
    /// a thing made from a template: the pane it is named in once made
    rename_jobs: HashMap<u64, (u64, u64)>,
    /// fonts being installed: the window's own fonts asked for again once they are (#675)
    font_jobs: HashSet<u64>,
    /// what Monolith says about a wallpaper
    wall_rx: Option<Receiver<Result<String, String>>>,
    /// Samba asked, away from the window: what for, and its answer with the list after it (#740)
    shares_rx: Option<Receiver<(ShareDid, Result<Vec<share::Share>, String>)>>,
    /// the tabs closed, the last one last (this window only; kept in memory)
    closed: Vec<Closed>,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Vec<Place>) -> App {
        let settings = Settings::load();
        let theme = theme::load(settings.colours, settings.corners());
        theme::apply(ctx, &theme);
        theme::install_fonts(ctx, &theme.font);
        let icons = Icons::new(&theme::icon_theme(), &theme);
        let font = theme.font.clone();
        let sh = Sh { settings, theme, icons, thumbs: Thumbs::new(ctx), clip: Clip::default(), actions: Vec::new(), spots: places::fixed(), bookmarks: places::bookmarks(), drives: Vec::new(), menu: None, inside: None, jobs: Vec::new(), undo: Vec::new(), toast: None, drive_busy: None, udisks: None, pickable: Vec::new(), stars: recent::starred(), stars_stamp: recent::starred_stamp(), collected: crate::gathered::all(), collected_stamp: crate::gathered::stamp(), servers: Vec::new(), net_busy: None, sizes: Sizes::new(ctx), redo: Vec::new(), marks: Marks::load(), folders: Folders::load(), customs: crate::actions::load(), repos: Repos::new(ctx), shares: Vec::new(), tree: Tree::new(), drop_ask: None, drag_secondary: false, drop_moving: None, drop_taken: false, admin: unsafe { libc::geteuid() } == 0, editing: None, recording: None, finished: Vec::new(), jobs_open: false, closing: false, jobs_pop: false, jobs_hid: std::collections::HashSet::new(), jobs_cards: Vec::new(), other: None, closed: 0, presenting: false, searches: Vec::new(), searches_stamp: None, searches_bad: None, tab_list: false, tab_find: String::new() };
        let mut app = App { go_after: HashMap::new(), archive_opened: None, tabs: Vec::new(), tab: 0, sh, dialog: None, loader: dir::Loader::new(), watcher: dir::Watcher::new(ctx), watch: theme::Watch::new(), next_gen: 1, handled: HashSet::new(), drives_rx: None, drives_at: -100.0, drives_changed: crate::places::watch_drives(ctx), drive_rx: None, drive_from: None, net_from: None, drive_moved: Vec::new(), net_moved: Vec::new(), net_req: 0, net_rx: None, servers_rx: None, connected: Vec::new(), preview: None, dialog_at: 0.0, dialog_shown: false, font, title: String::new(), first: true, frame_look: None, tabs_kept: None, tabs_away: Vec::new(), pick: None, size_sort_at: 0.0, moves_seen: String::new(), drop_answer: None, keeps_tabs: true, tabs_retry: 0.0, dragout: None, drag_out_sent: false, drag_own_dropped: false, drag_called_off: false, drag_in: false, drop_over: None, pops: Default::default(), skin: crate::skin::Skin::default(), copy_rx: None, undoing: HashMap::new(), picture_rx: None, reveal_jobs: HashMap::new(), rename_jobs: HashMap::new(), font_jobs: HashSet::new(), wall_rx: None, shares_rx: None, closed: Vec::new() };
        app.sh.read_searches();
        // (nothing asked for: the tabs open at the last close, when Settings says so)
        let mut front = 0;
        app.keeps_tabs = start.is_empty();
        let start: Vec<(Vec<Place>, usize, bool)> = if start.is_empty() && app.sh.settings.restore_tabs {
            let k = marks::load_tabs().unwrap_or_else(|| {
                app.keeps_tabs = false;
                marks::Kept::default()
            });
            let place_of = |k: &str| -> Place {
                match k {
                    "trash:" => Place::Trash,
                    "recent:" => Place::Recent,
                    "starred:" => Place::Starred,
                    "collection:" => Place::Collection,
                    // (an archive's copy: the copy of it as it is now (#642))
                    p => Place::Dir(crate::inside::fresh(Path::new(p))),
                }
            };
            let there = |pl: &Place| pl.dir().is_none_or(|d| util::dir_there(d) != Some(false));
            // (which come back, where, and which wait for their folder: tabs_from)
            let (tabs, f, away) = tabs_from(&k, |key| there(&place_of(key)));
            front = f;
            app.tabs_away = away;
            let cache = crate::inside::root();
            tabs.into_iter()
                .map(|(sides, mut active, pinned)| {
                    let mut places: Vec<Place> = sides.iter().map(|s| place_of(s)).collect();
                    // (a split tab with one side not there keeps it, to show once its drive is
                    // back (#914); but an archive's copy that was cleared away won't be: that
                    // side closed, as before)
                    if places.len() == 2 {
                        if let Some(gone) = places.iter().position(|p| !there(p) && p.dir().is_some_and(|d| d.starts_with(&cache))) {
                            places.remove(gone);
                            active = 0;
                        }
                    }
                    (places, active, pinned)
                })
                .collect()
        } else {
            start.into_iter().map(|p| (vec![p], 0, false)).collect()
        };
        let start = if start.is_empty() { vec![(vec![Place::Dir(util::home())], 0, false)] } else { start };
        for (places, active, pinned) in start {
            let panes: Vec<Pane> = places.into_iter().map(|p| {
                let mut pane = Pane::new(p);
                pane.look = app.folder_look(&pane.place);
                pane
            }).collect();
            let mut tab = Tab::new(panes, active);
            tab.pinned = pinned;
            app.tabs.push(tab);
        }
        app.tab = front.min(app.tabs.len() - 1);
        // (shared folders: only where Samba is)
        // (the other windows' moves, heard as they happen (#118))
        let _ = std::fs::create_dir_all(crate::moves::dir());
        let _ = crate::moves::heard(&mut app.moves_seen);
        // (asked away from the window: Samba slow to answer held up the start (#740))
        if share::missing().is_none() {
            app.ask_shares(ShareDid::Listed, ctx);
        }
        for t in 0..app.tabs.len() {
            for p in 0..app.tabs[t].panes.len() {
                app.load((t, p), ctx);
            }
        }
        // (keys in the settings that can't be read: said at the start, not just quietly unbound (#310))
        let bad: Vec<&str> = keys::COMMANDS.iter().filter(|(n, _, _)| !keys::unreadable(&app.sh.settings.keys, n).is_empty()).map(|(_, says, _)| tr(says)).collect();
        if !bad.is_empty() {
            app.toast(trf("Some keys set for “{}” aren't keys Strata knows: see Settings → Keys", &[&(bad.join("”, “"))]), true, ctx);
        }
        // (the tools are looked for now, not when the first menu opens)
        std::thread::spawn(|| {
            convert::tools();
            open::apps();
            // (and every hour after: a window open for days kept every copy it had made)
            loop {
                crate::inside::forget_old();
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        });
        app
    }

    /// files asked for on the command line: selected in their folder's tab (with their
    /// properties, if asked)
    pub fn reveal(&mut self, files: Vec<PathBuf>, props: bool) {
        for t in &mut self.tabs {
            let p = &mut t.panes[0];
            let mine: Vec<PathBuf> = files.iter().filter(|f| f.parent() == p.place.dir()).cloned().collect();
            if !mine.is_empty() {
                p.select_after = mine;
                p.props_after = props;
            }
        }
    }

    pub fn active(&self) -> PaneId {
        (self.tab, self.tabs[self.tab].active)
    }

    /// a folder's own look, when folders remember theirs
    fn folder_look(&self, place: &Place) -> Option<Look> {
        if !self.sh.settings.per_folder {
            return None;
        }
        place.dir().and_then(|d| self.sh.folders.get(d)).and_then(|f| f.look)
    }

    /// something done that can be taken back (what was undone can't be done again after it)
    fn did(&mut self, u: Undo) {
        self.sh.undo.push(u);
        ops::trim_undo(&mut self.sh.undo);
        self.sh.redo.clear();
    }

    /// things moved or renamed (from → to): their stars, marks and folders' ways go along
    fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        // (shown where it went at once, here and in the other windows (#118))
        self.patch_moved(pairs);
        crate::moves::tell(pairs);
        recent::starred_moved(pairs);
        self.sh.stars = recent::starred();
        crate::gathered::moved(pairs);
        self.sh.collected = crate::gathered::all();
        self.sh.marks.moved(pairs);
        self.sh.folders.moved(pairs);
        self.follow_moved(pairs);
    }

    /// a pane in a folder that was moved or renamed, or in a folder in it, goes with it, its Back
    /// and Forward too: it said "This folder is gone" (#635). Also for a move another window
    /// made: only the rows were put right there, Back and Forward still went to the old name
    /// (#917); and for the tabs closed a while ago, which opened again on the old name.
    /// The panes whose own folder it was are given back
    fn follow_moved(&mut self, pairs: &[(PathBuf, PathBuf)]) -> Vec<PaneId> {
        let mut went = Vec::new();
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            for (pi, p) in t.panes.iter_mut().enumerate() {
                if place_follows(&mut p.place, pairs) {
                    went.push((ti, pi));
                }
                for pl in p.back.iter_mut().chain(p.forward.iter_mut()) {
                    place_follows(pl, pairs);
                }
            }
        }
        for c in &mut self.closed {
            for p in &mut c.panes {
                place_follows(&mut p.place, pairs);
                for pl in p.back.iter_mut().chain(p.forward.iter_mut()) {
                    place_follows(pl, pairs);
                }
            }
        }
        went
    }

    /// the active pane's look put in the settings for this frame (the default kept aside, so
    /// saving keeps the default): what is drawn, the keys and the menus all go by it
    pub fn look_in(&mut self) {
        let id = self.active();
        let base = Look::of(&self.sh.settings);
        let mine = self.tabs[id.0].panes[id.1].look;
        if let Some(l) = mine {
            self.sh.settings.saved_look = Some(base);
            l.put(&mut self.sh.settings);
        }
        self.frame_look = Some((id, base, mine.unwrap_or(base)));
    }

    /// …and taken back out: a change made goes to the folder (when folders remember theirs),
    /// else to the default
    pub fn look_out(&mut self) {
        let Some((id, mut base, shown)) = self.frame_look.take() else { return };
        let now = Look::of(&self.sh.settings);
        let per = self.sh.settings.per_folder;
        if !per {
            for t in &mut self.tabs {
                for p in &mut t.panes {
                    p.look = None;
                }
            }
        }
        let settings_open = matches!(self.dialog, Some(Dialog::Settings));
        let dir = self.tabs.get(id.0).and_then(|t| t.panes.get(id.1)).and_then(|p| p.place.dir().map(Path::to_path_buf));
        let mut resort = false;
        if now != shown {
            resort = now.sort != shown.sort || now.descending != shown.descending;
            match dir {
                Some(d) if per && !settings_open => {
                    if let Some(p) = self.tabs.get_mut(id.0).and_then(|t| t.panes.get_mut(id.1)) {
                        p.look = Some(now);
                    }
                    self.sh.folders.edit(&d, |f| f.look = Some(now));
                }
                _ => {
                    base = now;
                    if let Some(p) = self.tabs.get_mut(id.0).and_then(|t| t.panes.get_mut(id.1)) {
                        if settings_open {
                            p.look = None;
                        }
                    }
                }
            }
        }
        base.put(&mut self.sh.settings);
        let had = self.sh.settings.saved_look.take().is_some();
        if now != shown || had {
            self.sh.settings.save();
        }
        if resort {
            let s = self.sh.settings.clone();
            for t in &mut self.tabs {
                for p in &mut t.panes {
                    p.refilter(&s);
                }
            }
        }
    }

    /// a drive plugged in: its photos to copy, or its program to run (`--import`, `--autorun`)
    pub fn ask_drive(&mut self, import: bool, at: PathBuf, ctx: &egui::Context) {
        if import {
            let from = ["DCIM", "dcim"].iter().map(|d| at.join(d)).find(|d| d.is_dir()).unwrap_or_else(|| at.join("DCIM"));
            let (tx, rx) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let (f, st, ctx) = (from.clone(), stop.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(count_files(&f, 100_000, &st));
                ctx.request_repaint();
            });
            let to = crate::places::user_dir("PICTURES", "Pictures").join(trf("Imported {}", &[&(&util::iso_time(util::now())[..10])])); // (not words)
            self.dialog = Some(Dialog::Import { from, to, n: 0, other: 0, more: false, counting: Some(Counting { rx, stop }) });
        } else if let Some(crate::udisks::On::Program(p)) = crate::udisks::what_is_on(&at) {
            self.dialog = Some(Dialog::Autorun { program: p });
        }
    }

    pub fn pane(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.tabs.get_mut(id.0).and_then(|t| t.panes.get_mut(id.1))
    }

    fn load(&mut self, id: PaneId, ctx: &egui::Context) {
        let generation = self.next_gen;
        self.next_gen += 1;
        let Some(p) = self.pane(id) else { return };
        p.generation = generation;
        p.loading = true;
        p.stale = false;
        let place = p.place.clone();
        // (an archive's copy shown: held while it is (#643))
        p.inside_hold = place.dir().and_then(crate::inside::using);
        self.loader.load(generation, place, ctx);
        self.rewatch();
    }

    fn reload_all(&mut self, ctx: &egui::Context) {
        for t in 0..self.tabs.len() {
            for p in 0..self.tabs[t].panes.len() {
                // (searching below: the search again, so what changed shows in it)
                if self.tabs[t].panes[p].search.is_some() {
                    self.tabs[t].panes[p].search_due = Some(ctx.input(|i| i.time));
                    continue;
                }
                self.load((t, p), ctx);
            }
        }
    }

    /// a pane, to be found again by itself: (uid, went)
    fn mark_of(&self, id: PaneId) -> Option<(u64, u64)> {
        self.tabs.get(id.0).and_then(|t| t.panes.get(id.1)).map(|p| (p.uid, p.went))
    }

    /// that pane, if it is still there and has gone nowhere since
    fn pane_marked(&self, mark: (u64, u64)) -> Option<PaneId> {
        self.tabs.iter().enumerate().find_map(|(ti, t)| t.panes.iter().position(|p| p.uid == mark.0 && p.went == mark.1).map(|pi| (ti, pi)))
    }

    /// the panes inside `at` sent home; what each showed, to put back
    fn move_out(&mut self, at: &Path, ctx: &egui::Context) -> Vec<(u64, u64, Place)> {
        let mut moved = Vec::new();
        for t in 0..self.tabs.len() {
            for p in 0..self.tabs[t].panes.len() {
                let was = self.tabs[t].panes[p].place.clone();
                if was.dir().is_some_and(|d| d.starts_with(at)) {
                    self.go((t, p), Place::Dir(util::home()), ctx, true);
                    if let Some((uid, went)) = self.mark_of((t, p)) {
                        moved.push((uid, went, was));
                    }
                }
            }
        }
        self.rewatch();
        moved
    }

    /// …and put back, the ones that are still at home since
    fn move_back(&mut self, moved: Vec<(u64, u64, Place)>, ctx: &egui::Context) {
        for (uid, went, place) in moved {
            if let Some(id) = self.pane_marked((uid, went)) {
                self.go(id, place, ctx, false);
            }
        }
    }

    fn rewatch(&mut self) {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for t in &self.tabs {
            for p in &t.panes {
                let d = p.watched();
                if !dirs.contains(&d) {
                    dirs.push(d.clone());
                }
                // (searching below: the folders inside where things were found too, a few hundred
                // at most: a file found there renamed or deleted from another app stayed in the
                // list (#173))
                if p.search.is_some() {
                    let mut below = HashSet::new();
                    for e in &p.entries {
                        if below.len() >= 256 {
                            break;
                        }
                        if let Some(parent) = e.path.parent().filter(|x| *x != d && x.starts_with(&d)) {
                            if below.insert(parent.to_path_buf()) && !dirs.iter().any(|x| x == parent) {
                                dirs.push(parent.to_path_buf());
                            }
                        }
                    }
                }
            }
        }
        dirs.push(crate::moves::dir());
        self.watcher.set(&dirs);
    }

    /// moved or renamed (was, now): the rows put right where they are shown, at once, before the
    /// folders are read again (that read, counting what is in each folder, made a move slow to
    /// show (#118))
    fn patch_moved(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        if pairs.is_empty() || pairs.len() > 500 {
            return;
        }
        let s = self.sh.settings.clone();
        let mut fresh: HashMap<PathBuf, Option<Entry>> = HashMap::new();
        for t in &mut self.tabs {
            for p in &mut t.panes {
                if p.search.is_some() || p.loading {
                    continue;
                }
                let Some(d) = p.place.dir().map(Path::to_path_buf) else { continue };
                let before = p.entries.len();
                p.entries.retain(|e| !pairs.iter().any(|(was, _)| e.path == *was));
                let mut changed = p.entries.len() != before;
                for (_, now) in pairs {
                    if now.parent() == Some(d.as_path()) && !p.entries.iter().any(|e| e.path == *now) {
                        if let Some(e) = fresh.entry(now.clone()).or_insert_with(|| dir::entry_of(now)).clone() {
                            p.entries.push(e);
                            changed = true;
                        }
                    }
                }
                if changed {
                    p.refilter(&s);
                }
            }
        }
    }

    fn go(&mut self, id: PaneId, place: Place, ctx: &egui::Context, history: bool) {
        let Some(p) = self.pane(id) else { return };
        if p.place == place {
            self.load(id, ctx);
            return;
        }
        if history {
            let was = p.place.clone();
            p.back.push(was);
            // (the last 200 places: a window open for days kept every one it had ever shown)
            if p.back.len() > 200 {
                let over = p.back.len() - 200;
                p.back.drain(..over);
            }
            p.forward.clear();
        }
        p.place = place;
        p.went += 1;
        // (letters typed to pick a name are of the folder left (#314))
        p.typed.clear();
        p.typed_at = 0.0;
        p.entries.clear();
        p.shown.clear();
        p.selected.clear();
        p.cursor = None;
        p.anchor = None;
        p.error = None;
        p.filter.clear();
        p.filters = search::Filters::default();
        p.filtering = false;
        p.search = None;
        p.search_due = None;
        p.rename = None;
        p.edit_path = None;
        p.to_top = true;
        p.arrived = ctx.input(|i| i.time);
        let place = p.place.clone();
        let look = self.folder_look(&place);
        if let Some(p) = self.pane(id) {
            p.look = look;
        }
        self.load(id, ctx);
    }

    /// sorted by Size with folder sizes on: every folder's total asked for (some hundreds at a
    /// time), not only the ones drawn, and the list sorted again as they come in (#201)
    fn size_sorting(&mut self, ctx: &egui::Context) {
        let s = &self.sh.settings;
        if !s.folder_sizes {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now < self.size_sort_at {
            // (totals that come meanwhile are sorted in once the wait is over)
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.size_sort_at - now));
            return;
        }
        self.size_sort_at = now + 0.4;
        let mut any = false;
        for t in &self.tabs {
            for p in &t.panes {
                if p.place != Place::Trash && p.look_in(s).sort == dir::SortBy::Size {
                    any = true;
                    self.sh.sizes.ask(p.entries.iter().filter(|e| e.is_dir).map(|e| (e.path.as_path(), e.mtime)));
                }
            }
        }
        if any && self.sh.sizes.fresh() {
            let s = self.sh.settings.clone();
            for t in &mut self.tabs {
                for p in &mut t.panes {
                    if p.place != Place::Trash && p.look_in(&s).sort == dir::SortBy::Size {
                        p.refilter(&s);
                    }
                }
            }
        }
    }

    /// the button: what is selected (or, saving, the name typed in the folder shown) picked
    pub fn pick_accept(&mut self, ctx: &egui::Context) {
        let id = self.active();
        let Some(p) = self.pane(id) else { return };
        let here = p.place.dir().map(Path::to_path_buf);
        let trash = p.place == Place::Trash;
        let sel = p.selection();
        let Some(pk) = &mut self.pick else { return };
        // (files can be picked from Recent, Starred and the Collection too; a place to save in, or a
        // folder, can't)
        let here = match here {
            Some(h) => h,
            None if !pk.ask.save && !pk.ask.directory && !trash => PathBuf::new(),
            None => {
                pk.said = Some(tr("Go to a folder first").into());
                return;
            }
        };
        if pk.ask.save {
            let name = pk.name.trim().to_string();
            if let Some(t) = Pick::trouble(&here, &name) {
                pk.said = Some(t);
                pk.replace = None;
                return;
            }
            let to = here.join(&name);
            // (one there already (a link that leads nowhere too): asked, and saved over only with
            // the Replace button, which a double click on Save can't hit)
            if std::fs::symlink_metadata(&to).is_ok() {
                match &pk.replace {
                    Some((was, at)) if *was == to => {
                        if at.elapsed() < std::time::Duration::from_millis(700) {
                            return;
                        }
                    }
                    _ => {
                        pk.said = Some(trf("“{}” is there already. Replace it with the new one?", &[&name]));
                        pk.replace = Some((to, std::time::Instant::now()));
                        return;
                    }
                }
            }
            self.pick_give(vec![to], ctx);
        } else if pk.ask.directory {
            let dirs: Vec<PathBuf> = sel.iter().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
            self.pick_give(if dirs.is_empty() { vec![here] } else { dirs }, ctx);
        } else {
            let files: Vec<PathBuf> = sel.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect();
            if files.is_empty() {
                pk.said = Some(if pk.ask.multiple { tr("Pick one or more files").into() } else { tr("Pick a file").into() });
                return;
            }
            self.pick_give(files, ctx);
        }
    }

    /// these picked: told to the app, and the window closes
    fn pick_give(&mut self, mut paths: Vec<PathBuf>, ctx: &egui::Context) {
        let Some(pk) = &mut self.pick else { return };
        if !pk.ask.multiple {
            paths.truncate(1);
        }
        let uris: Vec<String> = paths.iter().map(|p| util::uri_of(p)).collect();
        match crate::chooser::answer(&pk.ask.answer, &uris, pk.filter, &pk.choices) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => pk.said = Some(trf("Couldn't tell the app: {}", &[&e])),
        }
    }

    /// the filter of the pick, on every pane (new tabs too)
    fn pick_panes(&mut self) {
        let Some(pk) = &self.pick else { return };
        let want = Some((pk.filter.and_then(|i| pk.ask.filters.get(i).cloned()), pk.ask.directory));
        let s = self.sh.settings.clone();
        for t in &mut self.tabs {
            for p in &mut t.panes {
                if p.pick_rule != want {
                    p.pick_rule = want.clone();
                    p.refilter(&s);
                }
            }
        }
    }

    /// one file's properties open and the file changed (replaced, written to): all read again,
    /// on the same tab; its dates, size and photo date were from different versions of it (#486)
    fn props_again(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(Dialog::Properties(p)) = &mut self.dialog else { return };
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if now - p.checked < 1.0 {
            return;
        }
        p.checked = now;
        // (gone, or not to be reached: said, and nothing can be done to it from here until it is
        // back; it went on showing the last look as if it were there (#869))
        let look: Vec<std::io::Error> = p.entries.iter().take(64).filter_map(|e| std::fs::symlink_metadata(&e.path).err()).collect();
        p.away = look.first().map(|first| {
            let gone = look.iter().all(|e| e.kind() == std::io::ErrorKind::NotFound);
            match (p.entries.len(), gone) {
                (1, true) => tr("It isn't there any more: it was moved, renamed or deleted. This is how it was.").to_string(),
                (1, false) => trf("It can't be looked at just now ({}). This is how it was; it is tried again.", &[&first]),
                (_, true) => trf(if look.len() == 1 { "{} of them isn't there any more: moved, renamed or deleted. This is how they were." } else { "{} of them aren't there any more: moved, renamed or deleted. This is how they were." }, &[&look.len()]),
                (_, false) => trf("{} of them can't be looked at just now ({}). This is how they were; they are tried again.", &[&(look.len()), &first]),
            }
        });
        if p.away.is_some() || p.entries.len() != 1 || p.entries[0].is_dir {
            return;
        }
        let old = &p.entries[0];
        let Some(e) = crate::dir::entry_of(&old.path) else { return };
        if e.stamp == old.stamp && e.size == old.size && e.mtime == old.mtime {
            return;
        }
        // (what was typed into it stays: tags not saved yet, a checksum to compare, the icon
        // looked for (#866))
        let (tab, tags) = (p.tab, p.tags.take());
        let (picking, pasted) = (p.picking.take(), std::mem::take(&mut p.pasted));
        p.stop.store(true, Ordering::Relaxed);
        self.perform(Action::Properties(vec![e]), ctx);
        if let Some(Dialog::Properties(p)) = &mut self.dialog {
            (p.tab, p.picking, p.pasted) = (tab, picking, pasted);
            if let Some(Ok(form)) = tags {
                p.tags = Some(Ok(form));
                p.tags_again = true;
            }
        }
    }

    /// Samba asked on a thread: a change (if any), then the list
    fn ask_shares(&mut self, did: ShareDid, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let did = match did {
                ShareDid::Add(s) => match share::add(&s) {
                    Ok(name) => ShareDid::Added(name),
                    Err(e) => ShareDid::Failed(e),
                },
                ShareDid::Remove(n) => match share::remove(&n) {
                    Ok(()) => ShareDid::Removed(n),
                    Err(e) => ShareDid::Failed(e),
                },
                d => d,
            };
            let _ = tx.send((did, share::list()));
            ctx2.request_repaint();
        });
        self.shares_rx = Some(rx);
    }

    /// …and its answer
    fn shares_answered(&mut self, ctx: &egui::Context) {
        let Some(Ok((did, list))) = self.shares_rx.as_ref().map(|r| r.try_recv()) else { return };
        self.shares_rx = None;
        let listed = list.as_ref().err().cloned();
        if let Ok(v) = list {
            self.sh.shares = v;
        }
        match did {
            ShareDid::Listed | ShareDid::Add(_) | ShareDid::Remove(_) => {}
            ShareDid::Asked(path) => {
                if let Some(Dialog::Share { share, shared, error, busy }) = &mut self.dialog {
                    if share.path == path {
                        *busy = false;
                        match self.sh.shares.iter().find(|s| s.path == path) {
                            Some(s) if !*shared => {
                                *share = s.clone();
                                *shared = true;
                            }
                            None if *shared => *shared = false,
                            _ => {}
                        }
                        *error = listed.map(|e| trf("Couldn't ask Samba what is shared: {}", &[&e]));
                    }
                }
            }
            // (said with the name it has: "Family.Photos" is shared as Family_Photos (#741))
            ShareDid::Added(name) => {
                if matches!(self.dialog, Some(Dialog::Share { .. })) {
                    self.dialog = None;
                }
                self.toast(trf("“{}” is shared: {}", &[&name, &format!("smb://{}/{name}", util::hostname())]), false, ctx);
            }
            ShareDid::Removed(name) => {
                if matches!(self.dialog, Some(Dialog::Share { .. })) {
                    self.dialog = None;
                }
                self.toast(trf("“{}” isn't shared any more", &[&name]), false, ctx);
            }
            ShareDid::Failed(e) => {
                if let Some(Dialog::Share { error, busy, .. }) = &mut self.dialog {
                    *error = Some(e);
                    *busy = false;
                } else {
                    self.toast(e, true, ctx);
                }
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, error: bool, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.sh.toast = Some(Toast { text: text.into(), error, until: now + if error { 7.0 } else { 4.0 }, undo: false, at: now });
    }

    fn job(&mut self, j: JobRef) {
        self.sh.jobs.push(j);
    }

    fn transfer(&mut self, sources: Vec<PathBuf>, dest: PathBuf, moving: bool, policy: Conflict, ctx: &egui::Context) {
        let j = ops::transfer(ctx, sources, dest, policy, moving);
        self.job(j);
    }

    /// a copy or move, with the question first when names are there already; `reveal`: the pane
    /// that shows what came in, once it's done
    fn ask_transfer(&mut self, sources: Vec<PathBuf>, dest: PathBuf, moving: bool, reveal: Option<PaneId>, ctx: &egui::Context) {
        let sources: Vec<PathBuf> = sources.into_iter().filter(|s| !(moving && s.parent() == Some(dest.as_path())) && *s != dest).collect();
        if sources.is_empty() {
            return;
        }
        let found = ops::clashes(&sources, &dest);
        if found.is_empty() {
            let j = ops::transfer(ctx, sources, dest, Conflict::KeepBoth, moving);
            if let Some(to) = reveal {
                self.reveal_jobs.insert(j.id, to);
            }
            self.job(j);
        } else {
            let mut given = HashSet::new();
            let clashes = found.into_iter().map(|(from, there)| {
                let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // (two coming with one name, from different folders: each its own number)
                let folder = util::is_folder(&from);
                let mut both = util::unique_of(&dest, name.as_ref(), folder);
                let mut n = 1;
                while !given.insert(both.clone()) {
                    n += 1;
                    both = Some(dest.join(util::numbered_of(name.as_ref(), n, folder))).filter(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or(both);
                }
                let both_name = both.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Clash { from: dir::entry_of(&from), there: dir::entry_of(&there), trash: ops::has_trash(&there), path: from, choice: Conflict::KeepBoth, both_name }
            }).collect();
            self.dialog = Some(Dialog::Conflict { sources, dest, moving, clashes, reveal });
        }
    }

    /// a tab moved, the one in front staying in front
    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let pins: Vec<bool> = self.tabs.iter().map(|t| t.pinned).collect();
        let to = tab_slot(&pins, from, to);
        if to == from {
            return;
        }
        let front = self.tab;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.tab = if front == from {
            to
        } else if from < front && to >= front {
            front - 1
        } else if from > front && to <= front {
            front + 1
        } else {
            front
        };
    }

    /// a tab's state kept as it closes, to be opened again
    fn remember_tab(&mut self, t: usize) {
        let Some(tab) = self.tabs.get(t) else { return };
        let panes = tab.panes.iter().map(|p| ClosedPane { place: p.place.clone(), selected: p.selection().into_iter().map(|e| e.path).collect(), scroll: p.scroll, back: p.back.clone(), forward: p.forward.clone() }).collect();
        self.closed.push(Closed { at: t, active: tab.active, pinned: tab.pinned, panes });
        // (the last 25 are enough)
        if self.closed.len() > 25 {
            self.closed.remove(0);
        }
        self.sh.closed = self.closed.len();
    }

    /// text copied with egui's own copy (a field's Ctrl+C, a checksum's Copy) sent to the desktop's
    /// clipboard too: without it, it stayed inside this window, and another app (or another Strata
    /// window) pasted something older (#113)
    pub fn forward_copies(&mut self, ctx: &egui::Context) {
        let copied: Vec<String> = ctx.output(|o| o.commands.iter().filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        }).collect());
        if let Some(text) = copied.into_iter().last() {
            self.perform(Action::CopyText(text, String::new()), ctx);
        }
    }

    /// what the drawing asked for, done
    pub fn perform(&mut self, a: Action, ctx: &egui::Context) {
        match a {
            Action::Go(id, place) => {
                // (a path typed that is a file: its folder, with the file selected)
                if let Place::Dir(p) = &place {
                    // (not known in a moment: gone to all the same, and the loading says what's wrong)
                    if util::dir_there(p) == Some(false) {
                        if p.exists() {
                            if let Some(parent) = p.parent() {
                                let (parent, file) = (parent.to_path_buf(), p.clone());
                                // (a search or a filter in that folder ended first: the file
                                // asked for is shown, and selected; the search's result threw
                                // the selection away (#637))
                                if let Some(pn) = self.pane(id) {
                                    pn.show_all();
                                }
                                self.go(id, Place::Dir(parent), ctx, true);
                                if let Some(pn) = self.pane(id) {
                                    pn.select_after = vec![file];
                                }
                            }
                        } else {
                            self.toast(trf("There is no “{}”", &[&(util::tilde(p))]), true, ctx);
                        }
                        return;
                    }
                }
                self.go(id, place, ctx, true);
            }
            Action::Back(id) => {
                let Some(p) = self.pane(id) else { return };
                if let Some(to) = p.back.pop() {
                    let was = p.place.clone();
                    p.forward.push(was.clone());
                    self.go(id, to, ctx, false);
                    if let (Some(p), Place::Dir(d)) = (self.pane(id), was) {
                        p.select_after = vec![d];
                    }
                }
            }
            Action::Forward(id) => {
                let Some(p) = self.pane(id) else { return };
                if let Some(to) = p.forward.pop() {
                    let was = p.place.clone();
                    p.back.push(was);
                    self.go(id, to, ctx, false);
                }
            }
            Action::Up(id) => {
                let Some(p) = self.pane(id) else { return };
                let here = p.place.clone();
                match &here {
                    Place::Dir(d) => {
                        // (at the top of an archive opened like a folder: up to where the archive is)
                        let (d, up) = match crate::inside::source_of(d) {
                            Some((archive, top)) if top == *d => (archive.clone(), archive.parent().map(Path::to_path_buf)),
                            _ => (d.clone(), d.parent().map(Path::to_path_buf)),
                        };
                        if let Some(up) = up {
                            let (up, from) = (up, d.clone());
                            self.go(id, Place::Dir(up), ctx, true);
                            if let Some(p) = self.pane(id) {
                                p.select_after = vec![from];
                            }
                        }
                    }
                    Place::Trash | Place::Recent | Place::Starred | Place::Collection => self.go(id, Place::Dir(util::home()), ctx, true),
                }
            }
            // (F5: folder sizes counted again too: a file grown inside one doesn't change its date (#204))
            Action::Reload => {
                self.sh.sizes.forget();
                self.sh.tree.refresh_open(ctx);
                self.sh.thumbs.retry_failed();
                self.reload_all(ctx);
            }
            Action::Focus(id) => {
                if id.0 < self.tabs.len() && id.1 < self.tabs[id.0].panes.len() {
                    self.tab = id.0;
                    self.tabs[id.0].active = id.1;
                }
            }
            Action::Open(id, entries) => {
                // (picking for another app: a file opened is the one picked; a folder is gone
                // into as always (#116))
                let entries = match &mut self.pick {
                    Some(pk) => {
                        let files: Vec<PathBuf> = entries.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect();
                        if !files.is_empty() && !pk.ask.directory {
                            if pk.ask.save {
                                pk.name = files[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                self.pick_accept(ctx);
                            } else {
                                self.pick_give(files, ctx);
                            }
                            return;
                        }
                        entries.into_iter().filter(|e| e.is_dir).take(1).collect()
                    }
                    None => entries,
                };
                let trash = self.pane(id).is_some_and(|p| p.place == Place::Trash);
                if trash {
                    if !entries.is_empty() {
                        self.perform(Action::Properties(entries), ctx);
                    }
                    return;
                }
                let mut first_dir = true;
                let (mut opened, mut left) = (0, 0);
                let token = if entries.iter().any(|e| !e.is_dir) { self.token() } else { None };
                // (in Recent: the files that were started, once they were. Put in before the try,
                // one that never opened was there too (#988); and they were the first twenty of
                // the selection, so an archive gone into as a folder took the last file's place (#990))
                let mut started: Vec<PathBuf> = Vec::new();
                let mut failed: Option<String> = None;
                // (files no app is known for: asked about, the ones of the first one's type)
                let mut asked: (String, Vec<PathBuf>) = Default::default();
                for e in entries {
                    if e.is_dir {
                        if first_dir {
                            first_dir = false;
                            self.go(id, Place::Dir(e.path), ctx, true);
                        } else {
                            let mut pane = Pane::new(Place::Dir(e.path));
                            pane.look = self.folder_look(&pane.place);
                            self.tabs.push(Tab::new(vec![pane], 0));
                            let t = self.tabs.len() - 1;
                            self.load((t, 0), ctx);
                        }
                    } else if e.kind == Kind::Archive && self.sh.settings.archives_as_folders && first_dir {
                        // (an archive opens like a folder, in place of the first folder)
                        first_dir = false;
                        // (in Recent once it is gone into (#990))
                        self.archive_opened = Some(e.path.clone());
                        self.perform(Action::OpenArchive(id, e.path.clone()), ctx);
                        self.archive_opened = None;
                    } else if opened < 20 {
                        let mime = open::type_of(&e.path, &e.mime);
                        let app = open::opener(&mime);
                        if app.is_none() && (asked.1.is_empty() || asked.0 == mime) {
                            asked.0 = mime;
                            asked.1.push(e.path);
                            continue;
                        }
                        opened += 1;
                        let go = || match app {
                            Some(app) => open::open_with(app, std::slice::from_ref(&e.path)).1.map_or(Ok(()), Err),
                            None => open::open(&e.path),
                        };
                        match open::with_token(token.clone(), go) {
                            Ok(()) => started.push(e.path),
                            Err(err) => {
                                failed.get_or_insert(err);
                            }
                        }
                    } else {
                        left += 1;
                    }
                }
                // (twenty at most at once, so a slip of the keys can't flood the screen: the rest
                // said, not left unopened without a word (#640); only the ones that did open
                // counted as opened (#988))
                if let Some((said, error)) = open::opened_text(started.len(), opened - started.len(), left, failed.as_deref()) {
                    self.toast(said, error, ctx);
                }
                if !started.is_empty() {
                    std::thread::spawn(move || recent::add(&started));
                }
                if !asked.1.is_empty() {
                    self.dialog = Some(Dialog::OpenWith { paths: asked.1, mime: asked.0, filter: String::new(), always: true, none: true });
                }
            }
            Action::OpenWithAlways(app_id, paths, mime) => {
                // (a default that couldn't be set is said, and the file still opened: it closed the
                // chooser and opened nothing (#614); the menu asked again, with the new one first (#613))
                if let Some(app) = open::apps().iter().find(|a| a.id == app_id) {
                    if let Err(e) = open::set_default(app, &mime) {
                        self.toast(e, true, ctx);
                    }
                }
                self.sh.menu = None;
                self.perform(Action::OpenWith(app_id, paths), ctx);
            }
            Action::OpenWith(app_id, paths) => {
                if let Some(app) = open::apps().iter().find(|a| a.id == app_id) {
                    // (in Recent only once opened (#136): the ones the app was started with, also
                    // when it couldn't be started for a later one (#989))
                    let (n, err) = open::with_token(self.token(), || open::open_with(app, &paths));
                    if let Some(e) = err {
                        let e = match paths.get(n).and_then(|p| p.file_name()) {
                            Some(name) if n > 0 => match paths.len() - n - 1 {
                                0 => trf("{} (“{}” wasn't opened)", &[&e, &(name.to_string_lossy())]),
                                after => trf("{} (“{}” and the {} after it weren't opened)", &[&e, &(name.to_string_lossy()), &after]),
                            },
                            _ => e,
                        };
                        self.toast(e, true, ctx);
                    }
                    let started: Vec<PathBuf> = paths.into_iter().take(n).collect();
                    if !started.is_empty() {
                        std::thread::spawn(move || recent::add(&started));
                    }
                }
            }
            Action::OpenWithAsk(paths, mime) => self.dialog = Some(Dialog::OpenWith { paths, mime, filter: String::new(), always: true, none: false }),
            Action::Run(path) => {
                if let Err(e) = open::with_token(self.token(), || open::run(&path)) {
                    self.toast(e, true, ctx);
                }
            }
            Action::NewTab(place) => {
                let mut pane = Pane::new(place);
                pane.look = self.folder_look(&pane.place);
                self.tabs.push(Tab::new(vec![pane], 0));
                self.tab = self.tabs.len() - 1;
                self.load((self.tab, 0), ctx);
            }
            Action::CloseTab(t) => {
                if self.tabs.len() > 1 && t < self.tabs.len() {
                    self.remember_tab(t);
                    self.tabs.remove(t);
                    if self.tab >= t && self.tab > 0 {
                        self.tab -= 1;
                    }
                    self.tab = self.tab.min(self.tabs.len() - 1);
                    self.rewatch();
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::SwitchTab(t) => self.tab = t.min(self.tabs.len() - 1),
            Action::MoveTab(from, to) => self.move_tab(from, to),
            Action::TrashCopies(groups) => {
                let j = ops::trash_copies(ctx, groups);
                self.job(j);
            }
            Action::Pin(t, on) => {
                if let Some(tab) = self.tabs.get_mut(t) {
                    tab.pinned = on;
                    // (pinned: to the end of the pinned ones; unpinned: just after them)
                    let pins = self.tabs.iter().filter(|x| x.pinned).count();
                    self.move_tab(t, if on { pins - 1 } else { pins });
                }
            }
            Action::TabWindow(t) => {
                let Some(tab) = self.tabs.get(t) else { return };
                let Some(Place::Dir(d)) = tab.panes.get(tab.active).map(|p| p.place.clone()) else {
                    self.toast(tr("Only a folder's tab can go in a window of its own"), true, ctx);
                    return;
                };
                let started = util::own_exe().map_err(|e| e.to_string()).and_then(|exe| util::spawn_detached(std::process::Command::new(exe).arg(util::uri_of(&d))).map(|_| ()).map_err(|e| e.to_string()));
                if let Err(e) = started {
                    self.toast(trf("Couldn't open a window: {}", &[&e]), true, ctx);
                }
            }
            Action::Split => {
                let t = self.tab;
                if self.tabs[t].panes.len() == 1 {
                    let place = self.tabs[t].panes[0].place.clone();
                    // (the folder's own look, as a new tab gets it (#211))
                    let mut pane = Pane::new(place);
                    pane.look = self.folder_look(&pane.place);
                    self.tabs[t].panes.push(pane);
                    self.tabs[t].active = 1;
                    self.load((t, 1), ctx);
                } else {
                    let keep = self.tabs[t].active;
                    let mut p = self.tabs[t].panes.remove(keep);
                    p.diffs.clear();
                    self.tabs[t].panes = vec![p];
                    self.tabs[t].active = 0;
                    self.tabs[t].compare = None;
                    self.rewatch();
                }
            }
            Action::Present => {
                if let Ok(exe) = util::own_exe() {
                    let _ = util::spawn_detached(std::process::Command::new(exe).arg("--present"));
                }
            }
            Action::NewWindow => {
                if let Ok(exe) = util::own_exe() {
                    let mut c = std::process::Command::new(exe);
                    let id = self.active();
                    if let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) {
                        // (its address: a name with a space at its end was read without it)
                        c.arg(util::uri_of(&d));
                    }
                    let _ = util::spawn_detached(&mut c);
                }
            }
            Action::Copy(paths, cut) => {
                if !paths.is_empty() {
                    let n = paths.len();
                    let offer = self.sh.clip.set(paths, cut);
                    let said = match (cut, n) {
                        (true, 1) => tr("Cut 1 thing").to_string(),
                        (true, n) => trf("Cut {} things", &[&n]),
                        (false, 1) => tr("Copied 1 thing").to_string(),
                        (false, n) => trf("Copied {} things", &[&n]),
                    };
                    // (said once the desktop has them: other windows and apps paste from there (#114))
                    let (tx, rx) = channel();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        let r = crate::clip::put("text/uri-list", &offer);
                        // (not taken: what it has now is remembered, so that they paste here all the
                        // same until something else is copied. Not known: that isn't promised (#1262))
                        let there = if let Err(Some(_)) = &r { crate::clip::list_now() } else { None };
                        let r = r.map_err(|e| e.map(|why| if there.is_some() { trf("{} (they still paste in this window)", &[&why]) } else { why }));
                        let _ = tx.send((r, String::new(), said, there));
                        ctx2.request_repaint();
                    });
                    self.copy_rx = Some(rx);
                }
            }
            Action::Paste(dest) => {
                // (a picture copied last, a screenshot say, and no files: saved as a new file here)
                if let Some(bytes) = crate::clip::image() {
                    // (within the limits every picture is read with: one made to unpack to
                    // gigabytes took all the memory there was (#58))
                    match crate::thumbs::decode(&bytes).ok_or(tr("it is too big, or not a picture")) {
                        Ok(img) => {
                            let img = Arc::new(img.to_rgba8());
                            // (the preview at most 1024 across: a big screenshot needn't be whole)
                            let small = if img.width().max(img.height()) > 1024 { image::imageops::thumbnail(&*img, (1024 * img.width() / img.width().max(img.height())).max(1), (1024 * img.height() / img.width().max(img.height())).max(1)) } else { (*img).clone() };
                            let tex = ctx.load_texture("pasted-picture", egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw()), egui::TextureOptions::LINEAR);
                            let name = util::unique(&dest, &format!("{}.png", trf("Pasted picture {}", &[&util::iso_time(util::now()).replace('T', " ").replace(':', ".")]))).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            self.dialog = Some(Dialog::PastePicture { dest, img, tex, name, webp: false, fresh: true });
                        }
                        Err(e) => self.toast(trf("The picture on the clipboard couldn't be read: {}", &[&e]), true, ctx),
                    }
                    return;
                }
                let crate::clip::Pasted { paths, cut, left } = match self.sh.clip.get() {
                    Ok(p) => p,
                    Err(why) => return self.toast(why, true, ctx),
                };
                // (addresses that aren't files on this computer: said, the rest is pasted (#1233))
                if let Some(first) = left.first() {
                    let first = crate::clip::address_shown(first);
                    let say = if paths.is_empty() {
                        trf("{} isn't a file on this computer, so it can't be pasted. Open its folder here first (Network → Connect…) and copy it from there", &[&first])
                    } else {
                        trf("Left out, as they aren't files on this computer: {} ({} in all)", &[&first, &left.len()])
                    };
                    self.toast(say, true, ctx);
                }
                if paths.is_empty() {
                    return;
                }
                // (a cut stays cut until the move is done: a paste called off with Cancel can be
                // tried again as a move (#95))
                self.perform(Action::Transfer { sources: paths, dest, moving: cut }, ctx);
            }
            Action::Transfer { sources, dest, moving } => self.ask_transfer(sources, dest, moving, None, ctx),
            Action::SendOver(from, moving) => {
                let Some(p) = self.pane(from) else { return };
                let sources: Vec<PathBuf> = p.selection().into_iter().map(|e| e.path).collect();
                let here = p.place.clone();
                if sources.is_empty() || here == Place::Trash {
                    return;
                }
                if self.tabs.get(from.0).is_some_and(|t| t.panes.len() < 2) {
                    let k = keys::hint(&self.sh.settings.keys, "split");
                    self.toast(if k.is_empty() { tr("Show two folders side by side first").to_string() } else { trf("Show two folders side by side first ({})", &[&k]) }, true, ctx);
                    return;
                }
                match over_to(&self.tabs, from, &here, &sources) {
                    Ok((to, dest)) => self.dialog = Some(Dialog::SendOver { sources, dest, moving, to }),
                    Err(why) => self.toast(why, true, ctx),
                }
            }
            Action::ShowMade(dest, made) => {
                let id = self.active();
                self.go(id, Place::Dir(dest), ctx, true);
                if let Some(p) = self.pane(id) {
                    p.select_after = made;
                }
            }
            Action::ReopenTab => {
                let Some(c) = self.closed.pop() else { return };
                self.sh.closed = self.closed.len();
                let at = c.at.min(self.tabs.len());
                let mut panes = Vec::new();
                for cp in c.panes {
                    let mut pane = Pane::new(cp.place);
                    pane.look = self.folder_look(&pane.place);
                    // (what was selected and still is there is selected again; scrolled back to where it was)
                    pane.select_after = cp.selected;
                    pane.scroll_to = Some(cp.scroll);
                    pane.back = cp.back;
                    pane.forward = cp.forward;
                    panes.push(pane);
                }
                let active = c.active.min(panes.len().saturating_sub(1));
                let mut tab = Tab::new(panes, active);
                tab.pinned = c.pinned;
                // (among the pinned if it was one, after them if not)
                let pins = self.tabs.iter().filter(|t| t.pinned).count();
                let at = if c.pinned { at.min(pins) } else { at.max(pins) };
                self.tabs.insert(at, tab);
                self.tab = at;
                for p in 0..self.tabs[at].panes.len() {
                    self.load((at, p), ctx);
                }
            }
            Action::ForgetClosed => {
                self.closed.clear();
                self.sh.closed = 0;
            }
            Action::SaveSearchAsk(id) => {
                let Some(p) = self.pane(id) else { return };
                let Some(dir) = p.place.dir() else { return };
                let what = search::describe(&p.filter, &p.filters);
                let name = if what.is_empty() { String::new() } else { trf("{} in {}", &[&what, &dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())]) };
                self.dialog = Some(Dialog::SaveSearch { id, name, fresh: true });
            }
            Action::SaveSearch(id, name) => {
                let below = self.sh.settings.deep_search;
                let Some(p) = self.pane(id) else { return };
                let Some(dir) = p.place.dir().map(Path::to_path_buf) else { return };
                let s = search::Saved { name: name.trim().to_string(), dir, text: p.filter.trim().to_string(), filters: p.filters, below: p.below.unwrap_or(below) };
                // (the side bar only once it's written: one that couldn't be kept was in it, and
                // written with the next one (#884))
                match search::change(&s.name, Some(&s)) {
                    Ok(all) => {
                        self.sh.searches = all;
                        self.toast(trf("Kept “{}” in the side bar", &[&s.name]), false, ctx);
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
            Action::RunSearch(id, i) => {
                let Some(s) = self.sh.searches.get(i).cloned() else { return };
                if util::dir_there(&s.dir) == Some(false) {
                    self.toast(trf("“{}” isn't there any more", &[&(util::tilde(&s.dir))]), true, ctx);
                    return;
                }
                self.go(id, Place::Dir(s.dir.clone()), ctx, true);
                if let Some(p) = self.pane(id) {
                    p.filter = s.text.clone();
                    p.filters = s.filters;
                    p.filtering = true;
                    // (where it looks is this search's own: your setting stays as it is (#885))
                    p.below = Some(s.below);
                    // (searched again, even when it was the folder on show)
                    p.search = None;
                    p.search_due = None;
                }
            }
            Action::ForgetSearch(i) => {
                if let Some(name) = self.sh.searches.get(i).map(|x| x.name.clone()) {
                    match search::change(&name, None) {
                        Ok(all) => self.sh.searches = all,
                        Err(e) => self.toast(e, true, ctx),
                    }
                }
            }
            Action::Compare(on, inside) => {
                let t = self.tab;
                let tab = &mut self.tabs[t];
                if on && tab.panes.len() == 2 {
                    // (worked out again in compare_sides)
                    tab.compare = Some(crate::compare::Comparing { key: Vec::new(), inside, check: None });
                } else {
                    tab.compare = None;
                    for p in &mut tab.panes {
                        p.diffs.clear();
                    }
                }
            }
            Action::ClearSearch(id) => {
                let s = self.sh.settings.clone();
                if let Some(p) = self.pane(id) {
                    p.filter.clear();
                    p.filters = search::Filters::default();
                    p.filtering = false;
                    p.refilter(&s);
                }
            }
            Action::Trash(paths) => {
                if !paths.is_empty() {
                    let j = ops::trash(ctx, paths);
                    self.job(j);
                }
            }
            Action::DeleteAsk(paths) => {
                if !paths.is_empty() {
                    let same = paths.iter().map(|p| ops::Same::of(p)).collect();
                    self.dialog = Some(Dialog::Delete(paths, same));
                }
            }
            Action::Restore(entries) => {
                let items: Vec<ops::Binned> = entries.into_iter().filter_map(|e| Some(ops::Binned::listed(e.path, e.info?, e.origin?, e.mtime))).collect();
                if !items.is_empty() {
                    let j = ops::restore(ctx, items);
                    self.job(j);
                }
            }
            Action::PurgeAsk(entries) => {
                if !entries.is_empty() {
                    let same = entries.iter().map(|e| ops::Same::of(&e.path)).collect();
                    self.dialog = Some(Dialog::Purge(entries, same));
                }
            }
            Action::EmptyTrashAsk => {
                let items = ops::trash_list().into_iter().filter_map(|e| Some((e.path.clone(), e.info?, ops::Same::of(&e.path)))).collect();
                self.dialog = Some(Dialog::EmptyTrash(items));
            }
            Action::Rename(id, path) => {
                if let Some(p) = self.pane(id) {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    p.rename = Some(Rename { path, text: name, fresh: true });
                }
            }
            Action::RenameDone(id, path, name) => {
                if let Some(p) = self.pane(id) {
                    p.rename = None;
                }
                match ops::rename(&path, &name) {
                    Ok(to) => {
                        if to != path {
                            self.moved(&[(path.clone(), to.clone())]);
                            self.did(Undo::Moved(vec![(to.clone(), path)]));
                            if let Some(p) = self.pane(id) {
                                p.select_after = vec![to];
                            }
                            self.reload_all(ctx);
                        }
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
            Action::NewFolder(id) | Action::NewFile(id) => {
                let folder = matches!(a, Action::NewFolder(_));
                let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) else { return };
                let made = if folder { ops::new_folder(&d, tr("New folder")) } else { ops::new_file(&d, &format!("{}.txt", tr("New file"))) };
                match made {
                    Ok(p) => {
                        self.did(Undo::made(vec![p.clone()]));
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if let Some(pn) = self.pane(id) {
                            pn.select_after = vec![p.clone()];
                            // (named right away: the new thing opens ready to be typed over)
                            pn.rename = Some(Rename { path: p, text: name, fresh: true });
                            // (a filter or search left on hid it, and its naming was let go (#638))
                            pn.show_all();
                        }
                        self.load(id, ctx);
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
            Action::FindCopies(dir) => {
                let hunt = crate::tidy::hunt(dir.clone(), ctx.clone());
                self.dialog = Some(Dialog::Copies { dir, hunt, ticked: HashSet::new(), ticked_once: false });
            }
            Action::WhatFills(pane, dir) => {
                let survey = crate::tidy::survey(dir.clone(), ctx.clone());
                self.dialog = Some(Dialog::Fills { pane, dir, survey, into: Vec::new() });
            }
            Action::OpenArchive(id, archive) => {
                // (opened like a file, by Open: in Recent once it is gone into (#990))
                let note = self.archive_opened.take().is_some_and(|a| a == archive);
                if let Some(place) = crate::inside::ready(&archive) {
                    self.go(id, Place::Dir(place), ctx, true);
                    if note {
                        std::thread::spawn(move || recent::add(&[archive]));
                    }
                } else {
                    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let a = archive.clone();
                    let j = ops::spawn(trf("Opening “{}”", &[&name]), ctx, move |job| crate::inside::unpack(job, &a).map(|_| ()));
                    *j.what.lock().unwrap() = Some(ops::What::said(&trf("Opening “{}”", &[&name]), None));
                    if let Some(p) = self.pane(id) {
                        // (an archive asked for before in this pane: not gone to once this one is (#235))
                        p.went += 1;
                        let (uid, went) = (p.uid, p.went);
                        self.go_after.insert(j.id, (uid, went, archive, note));
                    }
                    self.sh.jobs.push(j);
                }
            }
            Action::TrimAsk(path, target) => {
                // (measured away from the window: ffprobe on a slow share froze it (#522))
                let (tx, rx) = channel();
                let (p, ctx2) = (path.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(convert::length_of(&p));
                    ctx2.request_repaint();
                });
                self.dialog = Some(Dialog::Trim { path, target, from: "0:00".into(), to: String::new(), len: None, measuring: Some(rx) });
            }
            Action::Convert(paths, target, dest) => {
                let j = convert::start(ctx, paths, target, self.sh.settings.quality, dest);
                self.job(j);
            }
            Action::CompressAsk(entries, dest) => {
                let of = |k: Kind| entries.iter().filter(|e| e.kind == k).count();
                let want = self.sh.settings.smaller;
                self.dialog = Some(Dialog::Compress {
                    bytes: entries.iter().map(|e| e.size).sum(),
                    kinds: [of(Kind::Video), of(Kind::Audio), of(Kind::Image)],
                    turns: crate::smaller::turns(&entries),
                    paths: entries.into_iter().map(|e| e.path).collect(),
                    mb: crate::smaller::mb_text(want.mb),
                    dest,
                    want,
                });
            }
            Action::Compress(paths, want, dest) => {
                self.sh.settings.smaller = want;
                self.perform(Action::Save, ctx);
                let j = convert::start(ctx, paths, crate::smaller::target(want), self.sh.settings.quality, dest);
                self.job(j);
            }
            Action::ConvertInside(folders, kind, target) => {
                let j = convert::start_inside(ctx, folders, kind, target, self.sh.settings.quality, self.sh.settings.rest);
                self.job(j);
            }
            Action::Extract(paths, dest) => {
                let j = convert::extract(ctx, paths, dest);
                self.job(j);
            }
            Action::InstallFonts(paths) => {
                let j = crate::fonts::install(ctx, paths);
                self.font_jobs.insert(j.id);
                self.job(j);
            }
            Action::Wallpaper(path) => {
                // (on a thread: Monolith answers once it's on)
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::wallpaper::set(&path));
                    ctx2.request_repaint();
                });
                self.wall_rx = Some(rx);
            }
            Action::RarAsk => self.dialog = Some(Dialog::Rar),
            Action::RarGet(command) => {
                if let Err(e) = open::terminal_ask(&command) {
                    self.toast(e, true, ctx);
                }
            }
            Action::Bookmark(path, add) => {
                let r = if add { places::add_bookmark(&path) } else { places::remove_bookmark(&path) };
                if let Err(e) = r {
                    self.toast(e, true, ctx);
                }
                self.sh.bookmarks = places::bookmarks();
            }
            Action::Mount(device) => {
                if self.sh.drive_busy.is_some() {
                    self.toast(tr("Wait a moment: another drive is being opened or let go"), true, ctx);
                    return;
                }
                self.drive_from = self.mark_of(self.active());
                self.sh.drive_busy = Some(device.clone());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(DriveDone::Mounted(places::mount(&device)));
                    ctx2.request_repaint();
                });
                self.drive_rx = Some(rx);
            }
            Action::Unmount(device) => {
                // (busy with another drive: nothing moved, nothing done (#304))
                if self.sh.drive_busy.is_some() {
                    self.toast(tr("Wait a moment: another drive is being opened or let go"), true, ctx);
                    return;
                }
                // (nothing of ours may stay inside a drive being let go; put back if it isn't (#305))
                let at = self.sh.drives.iter().find(|d| d.device == device).and_then(|d| d.mount.clone());
                self.drive_moved = match &at {
                    Some(at) => self.move_out(at, ctx),
                    None => Vec::new(),
                };
                self.sh.drive_busy = Some(device.clone());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    // (let go: whether the rest of the same drive is too, before saying it can go (#320))
                    let r = places::unmount(&device).map(|()| if places::is_phone(&device) { Some(Vec::new()) } else { places::still_mounted_with(&device) });
                    let _ = tx.send(DriveDone::Unmounted(r));
                    ctx2.request_repaint();
                });
                self.drive_rx = Some(rx);
            }
            Action::Remove(device) => {
                if self.sh.drive_busy.is_some() {
                    self.toast(tr("Wait a moment: another drive is being opened or let go"), true, ctx);
                    return;
                }
                // (nothing of ours may stay inside any part of the drive: this one's and the others')
                let mut inside: Vec<PathBuf> = self.sh.drives.iter().find(|d| d.device == device).and_then(|d| d.mount.clone()).into_iter().collect();
                inside.extend(places::still_mounted_with(&device).unwrap_or_default());
                let mut moved = Vec::new();
                for at in &inside {
                    moved.extend(self.move_out(at, ctx));
                }
                self.drive_moved = moved;
                self.sh.drive_busy = Some(device.clone());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(DriveDone::Removed(crate::udisks::remove(&device)));
                    ctx2.request_repaint();
                });
                self.drive_rx = Some(rx);
            }
            Action::WindowAt(dir) => {
                if let Ok(exe) = util::own_exe() {
                    let mut c = std::process::Command::new(exe);
                    c.arg(util::uri_of(&dir));
                    let _ = util::spawn_detached(&mut c);
                }
            }
            Action::Terminal(dir) => {
                if let Err(e) = open::terminal_here(&dir) {
                    self.toast(e, true, ctx);
                }
            }
            Action::Properties(entries) => {
                let (size, done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
                let paths: Vec<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
                let (s2, d2, st2, ctx2) = (size.clone(), done.clone(), stop.clone(), ctx.clone());
                let taken = Arc::new(std::sync::OnceLock::new());
                let (t2, photo) = (taken.clone(), (entries.len() == 1 && entries[0].kind == crate::mime::Kind::Image).then(|| entries[0].path.clone()));
                std::thread::spawn(move || {
                    let _ = t2.set(photo.and_then(|p| crate::exif::taken(&p)));
                    ctx2.request_repaint();
                    s2.store(ops::total_size(&paths, &st2), Ordering::Relaxed);
                    d2.store(true, Ordering::Relaxed);
                    ctx2.request_repaint();
                });
                self.dialog = Some(Dialog::Properties(Props { entries, size, done, stop, tab: 0, tags: None, tags_rx: None, tags_again: false, away: None, picking: None, sums: None, pasted: String::new(), taken, checked: ctx.input(|i| i.time), rights: Default::default(), rights_asked: false }));
            }
            Action::CopyText(text, said) => {
                // (on a thread: the clipboard tool may take a moment, and it says whether it worked)
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let r = crate::clip::put_text(&text);
                    let _ = tx.send((r, text, said, None));
                    ctx2.request_repaint();
                });
                self.copy_rx = Some(rx);
            }
            Action::Undo => {
                if let Some(u) = self.sh.undo.pop() {
                    let j = ops::undo(ctx, u.clone());
                    self.undoing.insert(j.id, u);
                    // (taking something back: what it did goes to Redo)
                    self.handled.insert(j.id | (1 << 63));
                    self.job(j);
                }
            }
            Action::Redo => {
                if let Some(u) = self.sh.redo.pop() {
                    let j = ops::undo(ctx, u.clone());
                    self.undoing.insert(j.id, u);
                    self.handled.insert(j.id | (1 << 62));
                    self.job(j);
                }
            }
            Action::MakeLinks(sources, dest) => {
                let (made, err) = ops::make_links(&sources, &dest);
                if !made.is_empty() {
                    let n = made.len();
                    self.did(Undo::made(made.clone()));
                    for t in &mut self.tabs {
                        for p in &mut t.panes {
                            if p.place.dir() == Some(dest.as_path()) {
                                p.select_after = made.clone();
                            }
                        }
                    }
                    if err.is_none() {
                        self.toast(if n == 1 { tr("Made a link").to_string() } else { trf("Made {} links", &[&n]) }, false, ctx);
                        if let Some(t) = &mut self.sh.toast {
                            t.undo = true;
                        }
                    }
                    self.reload_all(ctx);
                }
                if let Some(e) = err {
                    self.toast(if made.is_empty() { e } else { trf("{} (the {} made before it can be undone)", &[&e, &(made.len())]) }, true, ctx);
                }
            }
            Action::FromTemplate(id, template) => {
                let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) else { return };
                // (copied as a job; named once it is there (#452))
                let j = ops::from_template(ctx, template, d);
                if let Some(m) = self.mark_of(id) {
                    self.rename_jobs.insert(j.id, m);
                }
                self.job(j);
            }
            Action::Invert(id) => {
                if let Some(p) = self.pane(id) {
                    let all: HashSet<PathBuf> = p.shown.iter().map(|&i| p.entries[i].path.clone()).collect();
                    p.selected = all.difference(&p.selected).cloned().collect();
                }
            }
            Action::SelectPatternAsk(id) => self.dialog = Some(Dialog::SelectPattern { id, pattern: String::new(), case: false, fresh: true }),
            Action::SelectPattern(id, pattern, case) => {
                let pats: Vec<String> = pattern.split([';', ',']).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).map(|p| if p.contains(['*', '?', '[']) { p } else { format!("*{p}*") }).collect();
                let Some(p) = self.pane(id) else { return };
                p.selected = p.shown.iter().map(|&i| &p.entries[i]).filter(|e| pats.iter().any(|pt| util::glob_match(pt, &e.name, case))).map(|e| e.path.clone()).collect();
                let first = (0..p.shown.len()).find(|&i| p.selected.contains(&p.entry(i).path));
                p.cursor = first;
                p.anchor = first;
                p.reveal = first;
                let n = p.selected.len();
                self.toast(if n == 0 { tr("Nothing here matches").to_string() } else { trf("{} selected", &[&n]) }, false, ctx);
            }
            Action::Highlight(paths, colour) => {
                if let Err(e) = self.sh.marks.change(&paths, |m| m.colour = colour.clone()) {
                    self.toast(e, true, ctx);
                }
            }
            Action::SendMail(paths) => {
                let mut c = std::process::Command::new("xdg-email");
                for p in &paths {
                    c.arg("--attach").arg(p);
                }
                if let Err(e) = open::with_token(self.token(), || open::start(&mut c)) {
                    self.toast(trf("Couldn't start the mail app: {}", &[&e]), true, ctx);
                }
            }
            Action::SendBluetooth(paths) => {
                let tool = ["blueman-sendto", "bluetooth-sendto"].into_iter().find(|t| util::has(t));
                match tool {
                    Some(t) => {
                        if let Err(e) = util::spawn_detached(std::process::Command::new(t).args(&paths)) {
                            self.toast(trf("Couldn't start {}: {}", &[&t, &e]), true, ctx);
                        }
                    }
                    None => self.toast(tr("Sending by Bluetooth needs Blueman or GNOME Bluetooth"), true, ctx),
                }
            }
            Action::Custom(i, paths, here) => {
                if let Some(c) = self.sh.customs.get(i).cloned() {
                    if let Err(e) = c.run(&paths, &here, ctx) {
                        self.toast(e, true, ctx);
                    }
                }
            }
            Action::ChangeRights(changes, seen, things) => {
                let j = ops::change_each(ctx, changes, move || {
                    *seen.lock().unwrap() = Some(look_at_rights(&things));
                });
                self.job(j);
            }
            Action::SetRights(paths, files, dirs, keep_run) => {
                let j = ops::set_rights(ctx, paths, files, dirs, keep_run);
                self.job(j);
            }
            Action::WriteTags(path, values, told) => {
                let j = ops::spawn(tr("Changing the tags"), ctx, move |job| {
                    job.check_stop()?;
                    // (Stop heard before the new file takes the song's place (#348))
                    crate::tags::write(&path, &values, &|| job.stopped())?;
                    if let Some(t) = told {
                        t.store(true, Ordering::SeqCst);
                    }
                    Ok(())
                });
                self.job(j);
            }
            Action::Git(root, cmd) => {
                let j = git::start(ctx, root, cmd);
                self.job(j);
            }
            // (the whole repo read afresh from its top: opened in a folder inside it, what was
            // read was only that folder's (#258))
            Action::GitCommitAsk(root) => {
                let since = self.sh.repos.ask_now(&root);
                self.dialog = Some(Dialog::GitCommit { root, message: String::new(), all: true, since });
            }
            Action::GitRestoreAsk(root, paths) => self.dialog = Some(Dialog::GitRestore { root, paths }),
            Action::GitTerminal(root, args) => {
                if let Err(e) = git::in_terminal(&root, &args) {
                    self.toast(e, true, ctx);
                }
            }
            Action::ShareAsk(path) => {
                let have = self.sh.shares.iter().find(|s| s.path == path).cloned();
                let shared = have.is_some();
                let share = have.unwrap_or_else(|| share::Share { name: share::clean_name(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), path: path.clone(), comment: String::new(), writable: false, guests: false });
                // (the list asked again as it opens: another window may have shared it or stopped (#739))
                let busy = share::missing().is_none();
                self.dialog = Some(Dialog::Share { share, shared, error: None, busy });
                if busy {
                    self.ask_shares(ShareDid::Asked(path), ctx);
                }
            }
            Action::Share(sh) => {
                if let Some(Dialog::Share { busy, error, .. }) = &mut self.dialog {
                    *busy = true;
                    *error = None;
                }
                self.ask_shares(ShareDid::Add(sh), ctx);
            }
            Action::Unshare(name) => {
                if let Some(Dialog::Share { busy, .. }) = &mut self.dialog {
                    *busy = true;
                }
                self.ask_shares(ShareDid::Remove(name), ctx);
            }
            Action::NearbyAsk => {
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(lan::look());
                    ctx2.request_repaint();
                });
                self.dialog = Some(Dialog::Nearby { rx: Some(rx), found: Vec::new(), error: None });
            }
            Action::OpenAsAdmin(dir) => {
                if !util::has("pkexec") {
                    self.toast(tr("Opening as administrator needs pkexec (polkit)"), true, ctx);
                    return;
                }
                let Ok(exe) = util::own_exe() else { return };
                let mut c = std::process::Command::new("pkexec");
                c.arg("env");
                // (the window shows on this desktop: its display and runtime folder go along)
                for k in ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XAUTHORITY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "XCURSOR_THEME", "XCURSOR_SIZE"] {
                    if let Ok(v) = std::env::var(k) {
                        c.arg(format!("{k}={v}"));
                    }
                }
                c.arg(exe).arg(util::uri_of(&dir));
                if let Err(e) = util::spawn_detached(&mut c) {
                    self.toast(trf("Couldn't ask for the password: {}", &[&e]), true, ctx);
                }
            }
            Action::Arrange(dir, on) => self.sh.folders.edit(&dir, |f| f.free = on),
            Action::LineUp(dir) => self.sh.folders.edit(&dir, |f| f.at.clear()),
            Action::Place(dir, at) => self.sh.folders.edit(&dir, |f| {
                for (n, xy) in at {
                    f.at.insert(n, xy);
                }
            }),
            Action::Resort => {
                let s = self.sh.settings.clone();
                for t in &mut self.tabs {
                    for p in &mut t.panes {
                        p.refilter(&s);
                    }
                }
                self.sh.settings.save();
            }
            Action::Colours(c) => {
                self.sh.settings.colours = c;
                self.sh.settings.save();
                self.retheme(ctx);
            }
            Action::Corners(follow, own) => {
                self.sh.settings.round_follow = follow;
                self.sh.settings.roundness = own.clamp(0.0, theme::ROUND_MAX);
                self.sh.settings.save();
                self.retheme(ctx);
            }
            Action::Save => self.sh.settings.save(),
            Action::About => self.dialog = Some(Dialog::About),
            Action::Settings => {
                if self.sh.udisks.is_none() {
                    self.sh.udisks = Some(crate::udisks::available());
                }
                if self.sh.udisks == Some(true) {
                    self.sh.pickable = crate::udisks::pickable();
                }
                // (a key left waiting for when Settings closed last time: not any more (#316))
                self.sh.recording = None;
                self.dialog = Some(Dialog::Settings);
            }
            Action::Automount => {
                self.sh.settings.save();
                crate::udisks::sync(&self.sh.settings);
            }
            Action::Toast(t) => self.toast(t, true, ctx),
            Action::Duplicate(paths) => {
                if !paths.is_empty() {
                    let j = ops::duplicate(ctx, paths);
                    self.job(j);
                }
            }
            Action::Star(paths, on) => match recent::star(&paths, on) {
                Ok(v) => {
                    self.sh.stars = v;
                    let n = paths.len();
                    self.toast(format!("{} {}", if on { tr("Starred") } else { tr("Unstarred") }, if n == 1 { paths[0].file_name().map(|x| format!("“{}”", x.to_string_lossy())).unwrap_or_default() } else { trf("{} things", &[&n]) }), false, ctx);
                    self.reload_places(Place::Starred, ctx);
                }
                Err(e) => self.toast(e, true, ctx),
            },
            Action::Collect(paths, on) => {
                let had = self.sh.collected.len();
                match crate::gathered::put(&paths, on) {
                    Ok(v) => {
                        let n = had.abs_diff(v.len());
                        self.sh.collected = v;
                        self.sh.collected_stamp = crate::gathered::stamp();
                        let what = if n == 1 && paths.len() == 1 { format!("“{}”", paths[0].file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()) } else { crate::i18n::count(n, "{} thing", "{} things") };
                        self.toast(match (n, on) {
                            (0, true) => tr("In the collection already").to_string(),
                            (_, true) => trf("{} put in the collection ({} in it)", &[&what, &(self.sh.collected.len())]),
                            (_, false) => trf("{} taken out of the collection", &[&what]),
                        }, false, ctx);
                        self.reload_places(Place::Collection, ctx);
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
            Action::CollectionTidy => {
                let gone: Vec<PathBuf> = self.sh.collected.iter().filter(|p| crate::gathered::gone(p)).cloned().collect();
                // (out of reach, not gone: kept, and looked for again)
                if gone.is_empty() {
                    self.reload_places(Place::Collection, ctx);
                    return;
                }
                self.perform(Action::Collect(gone, false), ctx);
            }
            Action::EmptyCollectionAsk => self.dialog = Some(Dialog::EmptyCollection),
            Action::CollectionAsk(pack) => self.collection_ask(pack, ctx),
            Action::ForgetRecent(paths) => {
                if let Err(e) = recent::forget(Some(&paths)) {
                    self.toast(e, true, ctx);
                }
                self.reload_places(Place::Recent, ctx);
            }
            Action::ClearRecentAsk => self.dialog = Some(Dialog::ClearRecent),
            Action::RenameMany(id, paths) => {
                let names: Vec<String> = paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
                // (the name they share is where numbering starts from)
                let mut rule = rename::Rule::default();
                if let Some(first) = names.first() {
                    let stem = util::split_ext(first).0.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_' || c == '-' || c == ' ').to_string();
                    if !stem.is_empty() {
                        rule.template = format!("{stem} #");
                    }
                }
                self.dialog = Some(Dialog::RenameMany(RenameMany { id, paths, names, rule, made: None }));
            }
            Action::RenameManyDone(id, paths, names) => match rename::apply_partly(&paths, &names) {
                (done, None) => {
                    if !done.is_empty() {
                        let moved: Vec<(PathBuf, PathBuf)> = done.iter().map(|(now, was)| (was.clone(), now.clone())).collect();
                        self.moved(&moved);
                        let n = done.len();
                        if let Some(p) = self.pane(id) {
                            p.select_after = done.iter().map(|d| d.0.clone()).collect();
                        }
                        self.did(Undo::Renamed(done));
                        self.toast(crate::i18n::count(n, "Renamed {} thing", "Renamed {} things"), false, ctx);
                        if let Some(t) = &mut self.sh.toast {
                            t.undo = true;
                        }
                    }
                    self.reload_all(ctx);
                }
                (done, Some(e)) => {
                    // (what was renamed before it failed can still be taken back (#97))
                    let some = !done.is_empty();
                    if some {
                        let moved: Vec<(PathBuf, PathBuf)> = done.iter().map(|(now, was)| (was.clone(), now.clone())).collect();
                        self.moved(&moved);
                        self.did(Undo::Renamed(done));
                    }
                    self.toast(e, true, ctx);
                    if let (Some(t), true) = (&mut self.sh.toast, some) {
                        t.undo = true;
                    }
                    self.reload_all(ctx);
                }
            },
            Action::Look(id) => {
                let now = ctx.input(|i| i.time);
                let Some(p) = self.pane(id) else { return };
                let at = p.cursor.filter(|c| p.shown.get(*c).is_some_and(|&i| p.selected.contains(&p.entries[i].path))).or_else(|| (0..p.shown.len()).find(|&i| p.selected.contains(&p.entry(i).path)));
                if let Some(i) = at {
                    p.cursor = Some(i);
                    let e = p.entry(i).clone();
                    // (more than one selected: the arrows go through those, the selection kept)
                    let within: Vec<PathBuf> = if p.selected.len() > 1 { p.selection().into_iter().map(|e| e.path).collect() } else { Vec::new() };
                    let mut pv = Preview::new(e, now, self.sh.settings.hidden, ctx);
                    pv.within = within;
                    self.preview = Some(pv);
                }
            }
            Action::Reveal(id, path) => {
                if let Some(parent) = path.parent() {
                    self.go(id, Place::Dir(parent.to_path_buf()), ctx, true);
                    if let Some(p) = self.pane(id) {
                        p.select_after = vec![path];
                    }
                }
            }
            Action::ConnectAsk(url) => {
                self.dialog = Some(Dialog::Connect(Connect { url, password: String::new(), keep: true, error: None, busy: false, fresh: true, req: None }));
            }
            Action::Connect { url, password, keep } => {
                if self.sh.net_busy.is_some() {
                    return;
                }
                let addr = match net::Addr::parse(&url) {
                    Ok(a) => a,
                    Err(e) => {
                        if let Some(Dialog::Connect(c)) = &mut self.dialog {
                            c.error = Some(e);
                        }
                        return;
                    }
                };
                self.net_req += 1;
                let req = self.net_req;
                if let Some(Dialog::Connect(c)) = &mut self.dialog {
                    c.busy = true;
                    c.error = None;
                    c.req = Some(req);
                }
                self.net_from = self.mark_of(self.active());
                self.sh.net_busy = Some(addr.url());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let r = net::connect(&addr, &password);
                    let _ = tx.send(NetDone::Connected { url: addr.url(), keep, req, r });
                    ctx2.request_repaint();
                });
                self.net_rx = Some(rx);
            }
            Action::Disconnect(url) => {
                let Ok(addr) = net::Addr::parse(&url) else { return };
                if self.sh.net_busy.is_some() {
                    return;
                }
                // (nothing of ours may stay inside it; put back if it isn't let go (#308))
                self.net_moved = match self.sh.servers.iter().find(|s| s.url == url).and_then(|s| s.mount.clone()) {
                    Some(at) => self.move_out(&at, ctx),
                    None => Vec::new(),
                };
                self.sh.net_busy = Some(url);
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(NetDone::Disconnected(net::disconnect(&addr)));
                    ctx2.request_repaint();
                });
                self.net_rx = Some(rx);
            }
            Action::KeepServer(url, on) => {
                if let Err(e) = net::keep(&url, on) {
                    self.toast(e, true, ctx);
                }
                self.drives_at = -100.0;
            }
        }
    }

    /// the tab's two sides compared, when asked: the marks worked out again as what they show
    /// changes, and the same-size files looked into when that is asked too
    fn compare_sides(&mut self, ctx: &egui::Context) {
        let tab = &mut self.tabs[self.tab];
        let Some(c) = &mut tab.compare else { return };
        if tab.panes.len() != 2 {
            tab.compare = None;
            return;
        }
        let key: Vec<u64> = tab.panes.iter().flat_map(|p| [p.generation, p.shown_rev, p.shown.len() as u64, p.entries.len() as u64, p.loading as u64]).chain([c.inside as u64]).collect();
        if key != c.key {
            let (l, r) = (&tab.panes[0], &tab.panes[1]);
            let left: Vec<&Entry> = l.shown.iter().map(|&i| &l.entries[i]).collect();
            let right: Vec<&Entry> = r.shown.iter().map(|&i| &r.entries[i]).collect();
            let roots = l.place.dir().zip(r.place.dir());
            let (a, b, same) = crate::compare::diffs(&left, &right, roots);
            tab.panes[0].diffs = a;
            tab.panes[1].diffs = b;
            c.key = key;
            c.stop();
            c.check = (c.inside && !same.is_empty()).then(|| crate::compare::check(same, ctx));
        }
        // (what the look inside found so far: marked on both sides)
        if let Some(ch) = &c.check {
            for (a, b, why) in ch.differ.lock().unwrap().iter() {
                let d = if why.is_some() { crate::compare::Diff::Unsure } else { crate::compare::Diff::Inside };
                for (p, path) in tab.panes.iter_mut().zip([a, b]) {
                    if !p.diffs.contains_key(path) {
                        p.diffs.insert(path.clone(), d);
                    }
                }
            }
        }
    }

    /// the panes showing one of the lists (Recent, Starred) read again
    /// the question of where the collection goes (only what is still there)
    fn collection_ask(&mut self, pack: bool, ctx: &egui::Context) {
        let here = crate::gathered::list();
        if here.is_empty() {
            self.toast(tr("Nothing in the collection is there any more"), true, ctx);
            return;
        }
        let kinds: Vec<Target> = convert::archives();
        let Some(at) = kinds.iter().position(|k| k.missing.is_none()).or((!pack).then_some(0)) else {
            self.toast(tr("Nothing to make an archive with: install 7z, zip or tar"), true, ctx);
            return;
        };
        // (into the folder looked at before it, side by side the one beside it)
        let id = self.active();
        let beside = self.tabs[id.0].panes.iter().find_map(|p| p.place.dir().map(Path::to_path_buf));
        let before = self.pane(id).and_then(|p| p.back.iter().rev().find_map(|b| b.dir().map(Path::to_path_buf)));
        let dest = beside.or(before).filter(|d| d.is_dir()).unwrap_or_else(util::home);
        // (places to pick with a click: the folders open, then the side bar's)
        let mut near: Vec<(String, PathBuf)> = Vec::new();
        let open = self.tabs.iter().flat_map(|t| t.panes.iter()).filter_map(|p| p.place.dir().map(|_| p.place.clone()));
        for pl in std::iter::once(Place::Dir(dest.clone())).chain(open).chain(self.sh.spots.iter().chain(self.sh.bookmarks.iter()).map(|s| s.place.clone())) {
            if let Place::Dir(d) = &pl {
                if near.len() < 12 && !near.iter().any(|(_, x)| x == d) {
                    near.push((pl.title(), d.clone()));
                }
            }
        }
        self.dialog = Some(Dialog::Collection {
            bytes: here.iter().filter(|e| !e.is_dir).map(|e| e.size).sum(),
            folders: here.iter().filter(|e| e.is_dir).count(),
            items: here.into_iter().map(|e| e.path).collect(),
            dest: util::tilde(&dest),
            near,
            pack: pack.then(|| (kinds, at, tr("Collection").to_string())),
            same: Vec::new(),
            same_for: None,
            fresh: true,
        });
    }

    fn reload_places(&mut self, place: Place, ctx: &egui::Context) {
        for t in 0..self.tabs.len() {
            for p in 0..self.tabs[t].panes.len() {
                if self.tabs[t].panes[p].place == place {
                    self.load((t, p), ctx);
                }
            }
        }
    }

    /// the colours, the font and the icon set as the desktop has them now
    fn retheme(&mut self, ctx: &egui::Context) {
        let t = theme::load(self.sh.settings.colours, self.sh.settings.corners());
        if t != self.sh.theme {
            theme::apply(ctx, &t);
            self.sh.icons.set_colours(&t);
            if t.font != self.font {
                theme::install_fonts(ctx, &t.font);
                self.font = t.font.clone();
            }
            self.sh.theme = t;
        }
        self.sh.icons.set_theme(&theme::icon_theme());
    }

    /// what happens by itself: folders that were read, changes seen, jobs ending, the theme
    pub fn housekeeping(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.first {
            self.first = false;
            theme::apply(ctx, &self.sh.theme);
        }
        if self.watch.changed() {
            // (Monolith's language may be another now)
            crate::i18n::refresh();
            self.sh.spots = places::fixed();
            self.retheme(ctx);
        }
        util::DATE_STYLE.store(self.sh.settings.date_style, Ordering::Relaxed);
        self.sh.icons.set_tint(self.sh.settings.icon_tint);
        self.sh.repos.poll();
        if let Some(Dialog::Nearby { rx, found, error }) = &mut self.dialog {
            if let Some(r) = rx.as_ref().and_then(|r| r.try_recv().ok()) {
                *rx = None;
                match r {
                    Ok(v) => *found = v,
                    Err(e) => *error = Some(e),
                }
            }
        }
        // (folders' views and places that couldn't be kept: said (#390))
        if let Some(e) = self.sh.folders.failed.take() {
            self.toast(e, true, ctx);
        }
        // (highlights and badges that couldn't be kept after a move, or a damaged file: said, and
        // the save tried again until it goes through (#968, #971))
        if let Some(e) = self.sh.marks.failed.take() {
            self.toast(e, true, ctx);
        }
        if let Some(wait) = self.sh.marks.retry() {
            ctx.request_repaint_after(wait);
        }
        // (a menu item of yours that failed: said (#448))
        for e in crate::actions::failed() {
            self.toast(e, true, ctx);
        }
        // (settings that couldn't be kept: said (#209))
        if let Some(e) = crate::settings::save_failed() {
            self.toast(e, true, ctx);
        }
        // (the tabs, kept as they change, to come back next time)
        if self.sh.settings.restore_tabs && self.keeps_tabs && ctx.input(|i| i.time) >= self.tabs_retry {
            let key = |p: &Place| match p {
                Place::Dir(d) => d.to_string_lossy().into_owned(),
                Place::Trash => "trash:".into(),
                Place::Recent => "recent:".into(),
                Place::Starred => "starred:".into(),
                Place::Collection => "collection:".into(),
            };
            let now = marks::Kept {
                tabs: self.tabs.iter().map(|t| key(&t.panes[t.active].place)).collect(),
                front: self.tab,
                pinned: self.tabs.iter().filter(|t| t.pinned).count(),
                splits: self.tabs.iter().map(|t| (t.panes.len() == 2).then(|| (key(&t.panes[0].place), key(&t.panes[1].place), t.active))).collect(),
                away: self.tabs_away.clone(),
            };
            if self.tabs_kept.as_ref() != Some(&now) {
                // (not written: kept as still to save, tried again in a while (#644))
                match marks::save_tabs(&now) {
                    Ok(()) => self.tabs_kept = Some(now),
                    Err(_) => {
                        self.tabs_retry = ctx.input(|i| i.time) + 10.0;
                        ctx.request_repaint_after(std::time::Duration::from_secs(10));
                    }
                }
            }
        }
        while let Ok((generation, place, result)) = self.loader.rx.try_recv() {
            let s = self.sh.settings.clone();
            let mut again = None;
            let mut props = None;
            for (ti, t) in self.tabs.iter_mut().enumerate() {
                for (pi, p) in t.panes.iter_mut().enumerate() {
                    if p.generation != generation || p.place != place {
                        continue;
                    }
                    p.loading = false;
                    // (searching below: what was found stays on show)
                    if p.search.is_some() {
                        continue;
                    }
                    if let (Ok(_), Place::Dir(d)) = (&result, &place) {
                        self.sh.repos.ask(d, true);
                    }
                    match &result {
                        Ok(v) => {
                            // (somewhere new: what is in it glides in as it comes)
                            if p.entries.is_empty() {
                                p.arrived = now;
                            }
                            p.set_entries(v.clone(), &s);
                            p.error = None;
                            let have: HashSet<&PathBuf> = p.entries.iter().map(|e| &e.path).collect();
                            p.selected.retain(|x| have.contains(x));
                            if !p.select_after.is_empty() {
                                let want = std::mem::take(&mut p.select_after);
                                // (Properties asked for with these: with these only, found or not:
                                // a folder made later doesn't open them (#317))
                                let props_too = std::mem::take(&mut p.props_after);
                                let found: Vec<PathBuf> = want.into_iter().filter(|w| p.index_of(w).is_some()).collect();
                                if let Some(first) = found.first() {
                                    let at = p.index_of(first);
                                    // (a tab opened again: scrolled to where it was, not to the selection)
                                    if p.scroll_to.is_none() {
                                        p.reveal = at;
                                    }
                                    p.cursor = at;
                                    p.anchor = at;
                                    p.selected = found.into_iter().collect();
                                    if props_too {
                                        props = Some(p.selection());
                                    }
                                }
                            }
                            if p.rename.as_ref().is_some_and(|r| p.index_of(&r.path).is_none()) {
                                p.rename = None;
                            }
                        }
                        Err(e) => {
                            p.entries.clear();
                            p.shown.clear();
                            p.selected.clear();
                            p.error = Some(e.clone());
                        }
                    }
                    if p.stale {
                        again = Some((ti, pi));
                    }
                }
            }
            if let Some(id) = again {
                self.load(id, ctx);
            }
            if let Some(entries) = props {
                self.perform(Action::Properties(entries), ctx);
            }
        }
        for changed in self.watcher.changed() {
            // (another window moved something: its rows put right here at once (#118))
            if changed == crate::moves::dir() {
                if let Some(pairs) = crate::moves::heard(&mut self.moves_seen) {
                    self.patch_moved(&pairs);
                    // (and the panes in a folder renamed there go with it, Back and Forward
                    // too, as in the window that did it; not told on again (#917))
                    for id in self.follow_moved(&pairs) {
                        self.load(id, ctx);
                    }
                    ctx.request_repaint();
                }
                continue;
            }
            self.sh.tree.forget(&changed);
            let mut todo = Vec::new();
            for (ti, t) in self.tabs.iter_mut().enumerate() {
                for (pi, p) in t.panes.iter_mut().enumerate() {
                    // (searching below: a change in a folder inside, where something was found,
                    // looks again too; only the folder itself was heeded (#173))
                    if p.search.is_some() && changed.starts_with(p.watched()) {
                        if p.search_due.is_none() {
                            p.search_due = Some(now + 0.5);
                        }
                    } else if p.watched() == changed {
                        if p.search.is_some() {
                            p.search_due = Some(now + 0.5);
                        } else if p.loading {
                            p.stale = true;
                        } else {
                            todo.push((ti, pi));
                        }
                    }
                }
            }
            for id in todo {
                self.load(id, ctx);
            }
        }
        self.searches(ctx, now);
        self.compare_sides(ctx);
        if let Some(pv) = &mut self.preview {
            pv.poll(ctx);
        }
        self.shares_answered(ctx);
        self.pick_panes();
        self.size_sorting(ctx);
        self.props_again(ctx);
        // a server connected (go there) or let go
        if let Some(rx) = &self.net_rx {
            if let Ok(done) = rx.try_recv() {
                self.net_rx = None;
                let was = self.sh.net_busy.take();
                self.drives_at = -100.0;
                match done {
                    NetDone::Connected { url, keep, req, r: Ok(at) } => {
                        if !self.connected.contains(&url) {
                            self.connected.push(url.clone());
                        }
                        // (its own dialog still open: done as asked; called off meanwhile: only
                        // said, nothing saved or opened (#321, #322))
                        if matches!(&self.dialog, Some(Dialog::Connect(c)) if c.req == Some(req)) {
                            self.dialog = None;
                            if keep {
                                // (not kept: said, still connected (#324))
                                if let Err(e) = net::keep(&url, true) {
                                    self.toast(e, true, ctx);
                                }
                            }
                            match self.net_from.take().and_then(|m| self.pane_marked(m)) {
                                Some(id) => self.go(id, Place::Dir(at), ctx, true),
                                None => self.toast(trf("Connected: {}", &[&(util::tilde(&at))]), false, ctx),
                            }
                        } else {
                            self.toast(trf("Connected to {} after all (it is in the side bar)", &[&url]), false, ctx);
                        }
                    }
                    NetDone::Connected { req, r: Err(e), .. } => match &mut self.dialog {
                        Some(Dialog::Connect(c)) if c.req == Some(req) => {
                            c.busy = false;
                            c.error = Some(e);
                        }
                        Some(Dialog::Connect(_)) => {}
                        _ => self.toast(e, true, ctx),
                    },
                    NetDone::Disconnected(Ok(())) => {
                        self.net_moved.clear();
                        // (one not kept, let go: not looked for again on every side bar refresh (#735))
                        if let Some(url) = was {
                            let same = |u: &str| net::Addr::parse(u).map(|a| a.url()).ok();
                            let gone = same(&url);
                            self.connected.retain(|u| *u != url && (gone.is_none() || same(u) != gone));
                        }
                        self.toast(tr("Disconnected"), false, ctx);
                    }
                    NetDone::Disconnected(Err(e)) => {
                        let moved = std::mem::take(&mut self.net_moved);
                        self.move_back(moved, ctx);
                        self.toast(e, true, ctx);
                    }
                }
            }
        }
        if let Some(rx) = &self.servers_rx {
            if let Ok(v) = rx.try_recv() {
                self.sh.servers = v;
                self.servers_rx = None;
            }
        }
        // text put on the clipboard: said only once it's there
        if let Some(rx) = &self.copy_rx {
            if let Ok((r, text, said, there)) = rx.try_recv() {
                self.copy_rx = None;
                if let Some(there) = there {
                    self.sh.clip.not_taken(there);
                }
                match r {
                    // (text copied in a field says nothing when it worked)
                    Ok(()) if said.is_empty() => {}
                    Ok(()) => self.toast(said, false, ctx),
                    Err(None) => {
                        // (no wl-copy or xclip: the window's own clipboard (files: Strata's own))
                        if !said.is_empty() {
                            if !text.is_empty() {
                                ctx.copy_text(text);
                            }
                            self.toast(said, false, ctx);
                        }
                    }
                    Err(Some(why)) => self.toast(trf("Couldn't copy: {}", &[&why]), true, ctx),
                }
            }
        }
        if let Some(rx) = &self.wall_rx {
            if let Ok(r) = rx.try_recv() {
                self.wall_rx = None;
                match r {
                    Ok(said) => self.toast(said, false, ctx),
                    Err(why) => self.toast(why, true, ctx),
                }
            }
        }
        // a pasted picture saved: said, and selected where it is shown
        if let Some(rx) = &self.picture_rx {
            if let Ok((to, r)) = rx.try_recv() {
                self.picture_rx = None;
                match r {
                    Ok(()) => {
                        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.toast(trf("Saved “{}”", &[&name]), false, ctx);
                        let here = to.parent().map(Path::to_path_buf);
                        for tab in &mut self.tabs {
                            for p in &mut tab.panes {
                                if p.place.dir().map(Path::to_path_buf) == here {
                                    p.select_after = vec![to.clone()];
                                }
                            }
                        }
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
        }
        // (work on files that has taken more than a second: its progress shown by itself, how
        // fast it goes looked at as the window draws; a rename within a drive is over before)
        for j in &self.sh.jobs {
            j.look();
        }
        if self.sh.jobs.iter().any(|j| !j.finished.load(Ordering::SeqCst) && j.started.elapsed().as_secs_f64() >= 1.0 && !self.sh.jobs_hid.contains(&j.id) && j.what.lock().unwrap().is_some()) {
            self.sh.jobs_pop = true;
        }
        // jobs that ended
        // (split once: one that finished between two looks was taken out unhandled, its error
        // and its Undo lost (#233))
        let (ended, going): (Vec<JobRef>, Vec<JobRef>) = std::mem::take(&mut self.sh.jobs).into_iter().partition(|j| j.finished.load(Ordering::SeqCst));
        self.sh.jobs = going;
        // (closed while it worked: once all of it is done, or what was stopped has tidied up)
        // (one that failed: the window stays to say so)
        if ended.iter().any(|j| j.error.lock().unwrap().is_some()) {
            self.sh.closing = false;
        }
        if self.sh.closing && self.sh.jobs.is_empty() && self.dialog.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // (the last of the work done: the progress window goes by itself)
        if self.sh.jobs.is_empty() {
            self.sh.jobs_pop = false;
            self.sh.jobs_hid.clear();
        } else if !self.sh.jobs_hid.is_empty() {
            // (only of jobs still going: one that never ends kept every other one's number)
            let going: HashSet<u64> = self.sh.jobs.iter().map(|j| j.id).collect();
            self.sh.jobs_hid.retain(|id| going.contains(id));
        }
        if !ended.is_empty() {
            for j in ended {
                if let Some((uid, went, archive, note)) = self.go_after.remove(&j.id) {
                    if j.error.lock().unwrap().is_none() && !j.stopped() {
                        // (the pane it was opened from, found by itself (#234); not if it went
                        // somewhere else meanwhile (#235))
                        let at = self.tabs.iter().enumerate().find_map(|(ti, t)| t.panes.iter().position(|p| p.uid == uid && p.went == went).map(|pi| (ti, pi)));
                        if let (Some(id), Some(place)) = (at, crate::inside::ready(&archive)) {
                            self.go(id, Place::Dir(place), ctx, true);
                            // (opened by Open: in Recent now that it is gone into (#990))
                            if note {
                                std::thread::spawn(move || recent::add(&[archive]));
                            }
                        } else if at.is_some() {
                            // (moved, renamed or changed while it was unpacked: the pane still
                            // waits, and it is said; nothing at all happened (#952))
                            let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            self.toast(trf(if std::fs::symlink_metadata(&archive).is_ok() { "“{}” changed while it was being opened: open it again" } else { "“{}” was moved or renamed while it was being opened: open it again" }, &[&name]), true, ctx);
                        }
                        continue;
                    }
                }
                let made = j.made.lock().unwrap().clone();
                let joined = std::mem::take(&mut *j.joined.lock().unwrap());
                if !joined.is_empty() {
                    self.moved(&joined);
                }
                // (deleted for good: what was set on them goes too, so that nothing put there
                // later wears their highlight or badges (#972))
                let gone = std::mem::take(&mut *j.gone.lock().unwrap());
                if !gone.is_empty() {
                    self.sh.marks.gone(&gone);
                }
                let undoing = self.handled.remove(&(j.id | (1 << 63)));
                let redoing = self.handled.remove(&(j.id | (1 << 62)));
                let mut can_undo = false;
                let u = j.undo.lock().unwrap().take();
                let was = self.undoing.remove(&j.id);
                // (an Undo (or Redo) that failed before doing anything: still there to try again (#85))
                if let (None, Some(was), true) = (&u, was, j.error.lock().unwrap().is_some() || j.stopped()) {
                    if undoing {
                        self.sh.undo.push(was);
                    } else if redoing {
                        self.sh.redo.push(was);
                    }
                }
                if let Some(u) = u {
                    // (a starred or marked thing moved: its star and marks go with it)
                    if let Undo::Moved(pairs) | Undo::Renamed(pairs) = &u {
                        let pairs: Vec<(PathBuf, PathBuf)> = pairs.iter().map(|(now, was)| (was.clone(), now.clone())).collect();
                        self.moved(&pairs);
                    }
                    if undoing {
                        // (what an undo did can be done again)
                        self.sh.redo.push(u);
                        ops::trim_undo(&mut self.sh.redo);
                    } else {
                        self.sh.undo.push(u);
                        ops::trim_undo(&mut self.sh.undo);
                        if !redoing {
                            self.sh.redo.clear();
                        }
                        can_undo = true;
                    }
                }
                let err = j.error.lock().unwrap().clone();
                // (a copy or move: kept for the list of this time's copies, to show or try again)
                if let Some(route) = j.route.lock().unwrap().clone() {
                    // (what was cut, moved: not cut any more (#95))
                    if route.moving && err.is_none() && !j.stopped() && self.sh.clip.cut && self.sh.clip.paths == route.sources {
                        self.sh.clip.done();
                    }
                    if route.moving && err.is_none() && !j.stopped() {
                        crate::clip::moved_away(&route.sources);
                    }
                    let error = err.clone().or_else(|| j.stopped().then(|| tr("Stopped").to_string()));
                    let left = if error.is_some() { j.left.lock().unwrap().clone() } else { Vec::new() };
                    self.sh.finished.push(Finished { title: j.title.clone(), route, error, made: made.clone(), left });
                    if self.sh.finished.len() > 50 {
                        self.sh.finished.remove(0);
                    }
                }
                // (sent to the other folder: shown there, wherever the keys are)
                // (the theme's font, missing before, maybe there now: the fallback stayed (#675))
                if self.font_jobs.remove(&j.id) {
                    theme::install_fonts(ctx, &self.font.clone());
                }
                if let (Some(mark), Some(p), None, false) = (self.rename_jobs.remove(&j.id), made.first().cloned(), &err, j.stopped()) {
                    if let Some(pn) = self.pane_marked(mark).and_then(|id| self.pane(id)) {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        pn.select_after = vec![p.clone()];
                        pn.rename = Some(Rename { path: p, text: name, fresh: true });
                        pn.show_all();
                    }
                }
                if let Some(to) = self.reveal_jobs.remove(&j.id) {
                    let dest = made.first().and_then(|m| m.parent()).map(Path::to_path_buf);
                    if let Some(p) = self.pane(to).filter(|p| dest.is_some() && p.place.dir() == dest.as_deref()) {
                        p.select_after = made.clone();
                    }
                }
                let id = self.active();
                if let Some(p) = self.pane(id) {
                    if !made.is_empty() && made.iter().any(|m| m.parent() == p.place.dir()) {
                        p.select_after = made;
                    }
                }
                match err {
                    Some(e) => self.toast(e, true, ctx),
                    None if j.stopped() => self.toast(trf("Stopped: {}", &[&j.title]), false, ctx),
                    None => {
                        let said = j.said.lock().unwrap().take();
                        self.toast(said.unwrap_or_else(|| done_text(&j.title)), false, ctx);
                        if let Some(t) = &mut self.sh.toast {
                            t.undo = can_undo;
                        }
                    }
                }
            }
            self.sh.sizes.forget();
            self.reload_all(ctx);
        }
        // a drive mounted (go there) or let go
        if let Some(rx) = &self.drive_rx {
            // (its worker gone without a word: the next drive isn't kept waiting for it (#1224))
            let done = rx.try_recv().or_else(|e| match e {
                std::sync::mpsc::TryRecvError::Empty => Err(e),
                std::sync::mpsc::TryRecvError::Disconnected => Ok(DriveDone::Mounted(Err(tr("Something went wrong with that drive: try it again").into()))),
            });
            if let Ok(done) = done {
                self.drive_rx = None;
                let device = self.sh.drive_busy.take().unwrap_or_default();
                if matches!(done, DriveDone::Unmounted(Ok(_)) | DriveDone::Removed(Ok(_))) {
                    self.drive_moved.clear();
                }
                self.drives_at = -100.0;
                match done {
                    DriveDone::Mounted(Ok(at)) => {
                        match self.drive_from.take().and_then(|m| self.pane_marked(m)) {
                            Some(id) => self.go(id, Place::Dir(at.clone()), ctx, true),
                            None => self.toast(trf("The drive is open at {}", &[&(util::tilde(&at))]), false, ctx),
                        }
                        // (a phone or camera opened from the side bar: its photos offered too, as
                        // for a card the drive helper mounts (#415))
                        let s = &self.sh.settings;
                        if places::is_phone(&device) && s.automount && s.autorun_photos && self.dialog.is_none() {
                            let has_dcim = |d: &Path| ["DCIM", "dcim"].iter().any(|n| d.join(n).is_dir());
                            let root = if has_dcim(&at) { Some(at.clone()) } else { std::fs::read_dir(&at).ok().and_then(|rd| rd.flatten().map(|e| e.path()).find(|d| has_dcim(d))) };
                            if let Some(root) = root {
                                self.ask_drive(true, root, ctx);
                            }
                        }
                    }
                    DriveDone::Unmounted(Ok(Some(others))) if others.is_empty() => self.toast(tr("The drive can be taken out"), false, ctx),
                    DriveDone::Unmounted(Ok(Some(others))) => self.toast(trf("Let go, but another part of the same drive is still in use ({}): let go of it too before taking the drive out", &[&others.iter().map(|p| util::tilde(p)).collect::<Vec<_>>().join(", ")]), true, ctx),
                    DriveDone::Unmounted(Ok(None)) => self.toast(tr("Let go. (Whether other parts of the same drive are in use can't be told here)"), false, ctx),
                    DriveDone::Removed(Ok(true)) => self.toast(tr("Switched off: the drive can be taken out"), false, ctx),
                    DriveDone::Removed(Ok(false)) => self.toast(tr("The drive can be taken out"), false, ctx),
                    DriveDone::Mounted(Err(e)) | DriveDone::Unmounted(Err(e)) | DriveDone::Removed(Err(e)) => {
                        let moved = std::mem::take(&mut self.drive_moved);
                        self.move_back(moved, ctx);
                        if e != tr("Cancelled") {
                            self.toast(e, true, ctx);
                        }
                    }
                }
            }
        }
        // the drives, looked at again every few seconds while the side bar shows them
        if let Some(rx) = &self.drives_rx {
            if let Ok((d, p)) = rx.try_recv() {
                // (a drive came or went: a pane whose folder wasn't there is read again, so the
                // side of a split tab kept for a drive not plugged in shows once it is (#914))
                let again = d != self.sh.drives;
                self.sh.drives = d;
                if let Some(p) = p {
                    self.sh.pickable = p;
                }
                self.drives_rx = None;
                if again {
                    let gone: Vec<PaneId> = self.tabs.iter().enumerate().flat_map(|(ti, t)| t.panes.iter().enumerate().filter(|(_, p)| p.error.is_some() && !p.loading && matches!(p.place, Place::Dir(_))).map(move |(pi, _)| (ti, pi))).collect();
                    for id in gone {
                        self.load(id, ctx);
                    }
                }
            }
        }
        let picking = matches!(self.dialog, Some(Dialog::Settings)) && self.sh.udisks == Some(true);
        // (said by the watcher at once; looked at anyway now and then, in case it can't see one)
        let told = self.drives_changed.load(std::sync::atomic::Ordering::Relaxed);
        if (self.sh.settings.sidebar_shown || picking) && self.drives_rx.is_none() && (told || now - self.drives_at > 30.0) {
            self.drives_changed.store(false, std::sync::atomic::Ordering::Relaxed);
            self.drives_at = now;
            self.sh.bookmarks = places::bookmarks();
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send((places::drives(), picking.then(crate::udisks::pickable)));
                ctx2.request_repaint();
            });
            self.drives_rx = Some(rx);
            if self.servers_rx.is_none() {
                let (tx, rx) = channel();
                let (ctx2, also) = (ctx.clone(), self.connected.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(net::servers(&also));
                    ctx2.request_repaint();
                });
                self.servers_rx = Some(rx);
            }
        }
        if self.sh.toast.as_ref().is_some_and(|t| now > t.until) {
            self.sh.toast = None;
        }
        // (picking for another app: what that app calls it)
        let title = match &self.pick {
            Some(pk) => pk.by.as_ref().map_or_else(|| pk.ask.title.clone(), |by| format!("{} — {by}", pk.ask.title)),
            None => trf("{} — Strata", &[&(self.tabs[self.tab].panes[self.tabs[self.tab].active].place.title())]),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        // (stars put on or taken off in another window (#583))
        let stamp = recent::starred_stamp();
        if stamp != self.sh.stars_stamp {
            self.sh.stars_stamp = stamp;
            self.sh.stars = recent::starred();
        }
        // (searches kept or forgotten in another window (#882))
        if search::saved_stamp() != self.sh.searches_stamp {
            self.sh.read_searches();
        }
        let stamp = crate::gathered::stamp();
        if stamp != self.sh.collected_stamp {
            self.sh.collected_stamp = stamp;
            self.sh.collected = crate::gathered::all();
            self.reload_places(Place::Collection, ctx);
        }
        // (a second for the theme and drives; faster while something is being worked on)
        ctx.request_repaint_after(std::time::Duration::from_millis(if self.sh.jobs.is_empty() { 1000 } else { 100 }));
    }

    /// the filters that look in the folders inside: started a moment after the typing stops,
    /// stopped when the filter is cleared; what they find shown as it comes
    fn searches(&mut self, ctx: &egui::Context, now: f64) {
        let s = self.sh.settings.clone();
        let mut reload = Vec::new();
        let mut watch_again = false;
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            for (pi, p) in t.panes.iter_mut().enumerate() {
                // (the kept search is over: the next one looks where the setting says)
                if !p.filtering && p.filter.is_empty() && !p.filters.any() {
                    p.below = None;
                }
                let deep = p.below.unwrap_or(s.deep_search) && p.place.dir().is_some() && (!p.filter.trim().is_empty() || p.filters.any());
                if !deep {
                    if p.end_search() {
                        reload.push((ti, pi));
                    }
                    continue;
                }
                // (hidden things shown or hidden again: looked for again, with or without hidden
                // folders (#171))
                if p.search_due.is_none() && p.search.as_ref().is_none_or(|x| x.query != p.filter || x.filters != p.filters || x.hidden != s.hidden) {
                    p.search_due = Some(now + 0.22);
                }
                if let Some(due) = p.search_due {
                    if now >= due {
                        p.search_due = None;
                        let root = p.place.dir().map(Path::to_path_buf).unwrap_or_default();
                        let fresh_entries = p.search.is_none();
                        p.search = Some(Search::start(root, p.filter.clone(), p.filters, s.hidden, ctx));
                        if fresh_entries {
                            p.to_top = true;
                        }
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
                    }
                }
                let Some(sr) = p.search.as_mut() else { continue };
                let was_done = sr.done;
                let got = sr.take();
                let done = sr.done;
                // (looked through: the folders where things were found watched (#173))
                watch_again |= done && !was_done;
                if got.is_empty() && !(sr.fresh && sr.done) && !(sr.done && !was_done) {
                    continue;
                }
                if sr.fresh {
                    sr.fresh = false;
                    p.entries = got;
                } else {
                    p.entries.extend(got);
                }
                // (what was selected kept until the search is over: what comes in a later batch
                // stays selected (#172))
                if sr.done {
                    let have: HashSet<PathBuf> = p.entries.iter().map(|e| e.path.clone()).collect();
                    p.selected.retain(|x| have.contains(x));
                }
                p.refilter(&s);
                // (Enter pressed while it was still looking: the first found, selected then (#639))
                if p.pick_first.as_ref().is_some_and(|q| *q == p.filter) {
                    if !p.shown.is_empty() {
                        p.pick_first = None;
                        if p.selected.is_empty() {
                            p.select_only(0);
                            p.reveal = Some(0);
                        }
                    } else if done {
                        p.pick_first = None;
                    }
                } else {
                    p.pick_first = None;
                }
            }
        }
        for id in reload {
            self.load(id, ctx);
        }
        if watch_again {
            self.rewatch();
        }
    }

    /// the keys, when nothing is being typed into and no question is open
    pub fn keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        if self.preview.is_some() {
            self.preview_keys(ctx);
            return;
        }
        let id = self.active();
        // (the selection and the key table only on a frame with a key pressed: they were made each
        // frame, every selected file copied, 8 ms a frame with 50 000 selected)
        let pressed = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
        let sel = if pressed { self.pane(id).map(|p| p.selection()).unwrap_or_default() } else { Vec::new() };
        let paths = |v: &[Entry]| v.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
        let place = self.pane(id).map(|p| p.place.clone()).unwrap_or(Place::Trash);
        let dir = place.dir().map(|d| d.to_path_buf());
        let trash = place == Place::Trash;
        // (a name being typed to jump to it: a space is part of it)
        let typing = self.pane(id).is_some_and(|p| !p.typed.is_empty() && ctx.input(|i| i.time) - p.typed_at < 1.0);
        // the command whose keys were pressed (Settings → Keys can change them)
        let table = if pressed { keys::table(&self.sh.settings.keys) } else { Default::default() };
        let mut cmd: Option<&'static str> = None;
        ctx.input_mut(|i| {
            for ((m, k), name) in &table {
                if *name == "look" && (typing || sel.is_empty()) {
                    continue;
                }
                // (on a letter, Shift and Alt as set, exactly: Ctrl+Shift+Z isn't Ctrl+Z when Redo
                // has no key (#315). Not on "+" and such, typed with Shift on many keyboards)
                let letter = k.name().len() == 1 && k.name().chars().all(|c| c.is_ascii_alphabetic());
                if (!letter || (i.modifiers.shift == m.shift && i.modifiers.alt == m.alt)) && i.consume_key(*m, *k) {
                    cmd = Some(name);
                    break;
                }
            }
        });
        let setting = |s: &mut Settings, f: &dyn Fn(&mut Settings)| {
            f(s);
            s.save();
        };
        match cmd {
            Some("look") => self.perform(Action::Look(id), ctx),
            Some("duplicate") if !trash => self.perform(Action::Duplicate(paths(&sel)), ctx),
            // (all of them in it: taken out; else put in)
            Some("collect") if !trash && !sel.is_empty() => {
                let p = paths(&sel);
                let inside: HashSet<&PathBuf> = self.sh.collected.iter().collect();
                let all = p.iter().all(|x| inside.contains(x));
                self.perform(Action::Collect(p, !all), ctx);
            }
            Some("link") if !trash && !sel.is_empty() => {
                for (d, group) in beside_each(&paths(&sel)) {
                    self.perform(Action::MakeLinks(group, d), ctx);
                }
            }
            Some("copy_path") => {
                let text: Vec<String> = if sel.is_empty() { dir.iter().map(|d| d.to_string_lossy().into_owned()).collect() } else { sel.iter().map(|e| e.path.to_string_lossy().into_owned()).collect() };
                if !text.is_empty() {
                    let n = text.len();
                    self.perform(Action::CopyText(text.join("\n"), paths_said(n)), ctx);
                }
            }
            Some("new_folder") => self.perform(Action::NewFolder(id), ctx),
            Some("new_window") => self.perform(Action::NewWindow, ctx),
            Some("new_tab") => self.perform(Action::NewTab(place.clone()), ctx),
            Some("close_tab") => self.perform(Action::CloseTab(self.tab), ctx),
            Some("quit") => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some("prev_tab") => self.tab = (self.tab + self.tabs.len() - 1) % self.tabs.len(),
            Some("next_tab") => self.tab = (self.tab + 1) % self.tabs.len(),
            Some("other_pane") => {
                let t = &mut self.tabs[self.tab];
                t.active = (t.active + 1) % t.panes.len();
            }
            Some("split") => self.perform(Action::Split, ctx),
            Some("copy_over") if !trash && !sel.is_empty() => self.perform(Action::SendOver(id, false), ctx),
            Some("move_over") if !trash && !sel.is_empty() => self.perform(Action::SendOver(id, true), ctx),
            Some("reopen_tab") => self.perform(Action::ReopenTab, ctx),
            Some("find_tab") => {
                self.sh.tab_list = !self.sh.tab_list;
                self.sh.tab_find.clear();
            }
            Some("terminal") => {
                if let Some(d) = dir.clone() {
                    self.perform(Action::Terminal(d), ctx);
                }
            }
            Some("reload") => self.perform(Action::Reload, ctx),
            Some("sidebar") => setting(&mut self.sh.settings, &|s| s.sidebar_shown = !s.sidebar_shown),
            Some("details") => setting(&mut self.sh.settings, &|s| s.info = !s.info),
            Some("settings") => self.perform(Action::Settings, ctx),
            Some("hidden") => {
                self.sh.settings.hidden = !self.sh.settings.hidden;
                self.perform(Action::Resort, ctx);
            }
            Some("location") => {
                if let Some(p) = self.pane(id) {
                    p.edit_path = Some((match &p.place { Place::Dir(d) => d.to_string_lossy().into_owned(), _ => String::new() }, true));
                }
            }
            Some("find") => {
                if let Some(p) = self.pane(id) {
                    p.filtering = true;
                    p.focus_filter = true;
                }
            }
            Some("select_all") => {
                if let Some(p) = self.pane(id) {
                    p.select_all();
                }
            }
            Some("select_pattern") => self.perform(Action::SelectPatternAsk(id), ctx),
            Some("invert") => self.perform(Action::Invert(id), ctx),
            Some("copy") => self.perform(Action::Copy(paths(&sel), false), ctx),
            Some("cut") if !trash => self.perform(Action::Copy(paths(&sel), true), ctx),
            Some("paste") => {
                if let Some(d) = dir.clone() {
                    self.perform(Action::Paste(d), ctx);
                }
            }
            Some("undo") => self.perform(Action::Undo, ctx),
            Some("redo") => self.perform(Action::Redo, ctx),
            Some("icons") => setting(&mut self.sh.settings, &|s| s.view = View::Icons),
            Some("list") => setting(&mut self.sh.settings, &|s| s.view = View::List),
            Some("compact") => setting(&mut self.sh.settings, &|s| s.view = View::Compact),
            Some("zoom_in") => self.zoom(16.0),
            Some("zoom_out") => self.zoom(-16.0),
            Some("delete") => {
                if trash { self.perform(Action::PurgeAsk(sel.clone()), ctx) } else { self.perform(Action::DeleteAsk(paths(&sel)), ctx) }
            }
            Some("trash") => {
                if trash { self.perform(Action::PurgeAsk(sel.clone()), ctx) } else { self.perform(Action::Trash(paths(&sel)), ctx) }
            }
            Some("rename") => match (sel.as_slice(), trash) {
                ([one], false) => self.perform(Action::Rename(id, one.path.clone()), ctx),
                (more, false) if more.len() > 1 => self.perform(Action::RenameMany(id, paths(&sel)), ctx),
                _ => {}
            },
            Some("properties") => self.perform(Action::Properties(sel.clone()), ctx),
            Some("open") => {
                if !sel.is_empty() {
                    self.perform(Action::Open(id, sel.clone()), ctx);
                }
            }
            Some("back") => self.perform(Action::Back(id), ctx),
            Some("forward") => self.perform(Action::Forward(id), ctx),
            Some("up") => self.perform(Action::Up(id), ctx),
            Some("home") => self.perform(Action::Go(id, Place::Dir(util::home())), ctx),
            Some(_) => {}
            None => {
                if self.sh.jobs_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    self.sh.jobs_open = false;
                } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    let picking = self.pick.is_some();
                    if let Some(p) = self.pane(id) {
                        if p.filtering || !p.filter.is_empty() || p.filters.any() {
                            p.filtering = false;
                            p.filter.clear();
                            p.filters = search::Filters::default();
                            let s = self.sh.settings.clone();
                            if let Some(p) = self.pane(id) {
                                p.refilter(&s);
                            }
                        } else if p.selected.is_empty() && picking {
                            // (nothing left to let go of: the picker is called off)
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            p.selected.clear();
                        }
                    }
                } else {
                    self.move_keys(ctx, id);
                }
            }
        }
        // Ctrl + wheel: the icons' size
        let z = ctx.input(|i| i.zoom_delta());
        if (z - 1.0).abs() > 0.001 {
            self.zoom((z - 1.0) * 160.0);
        }
        // the mouse's back and forward buttons
        let (b, f) = ctx.input(|i| (i.pointer.button_pressed(egui::PointerButton::Extra1), i.pointer.button_pressed(egui::PointerButton::Extra2)));
        if b {
            self.perform(Action::Back(id), ctx);
        }
        if f {
            self.perform(Action::Forward(id), ctx);
        }
    }

    /// the keys while a quick look is open: the arrows go through the things (the selection
    /// follows), Space or Escape close it, Enter opens what it shows
    fn preview_keys(&mut self, ctx: &egui::Context) {
        let hit = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(Key::Escape) || hit(Key::Space) {
            self.preview = None;
            return;
        }
        let id = self.active();
        if hit(Key::Enter) {
            if let Some(e) = self.preview.take().map(|p| p.entry) {
                self.perform(Action::Open(id, vec![e]), ctx);
            }
            return;
        }
        // (a picture: 0 fits it in, 1 its own pixels, + and − zoom, B the checks behind it)
        let picture = self.preview.as_ref().is_some_and(|p| matches!(p.shown, crate::preview::Shown::Picture { .. }));
        if picture {
            let plus = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Plus) || i.consume_key(Modifiers::NONE, Key::Equals) || i.consume_key(Modifiers::SHIFT, Key::Equals));
            let minus = hit(Key::Minus);
            let (fit, one, checks) = (hit(Key::Num0), hit(Key::Num1), hit(Key::B));
            if let Some(pv) = &mut self.preview {
                let scale = pv.zoom.unwrap_or(pv.fit);
                if fit {
                    pv.zoom = None;
                    pv.pan = egui::Vec2::ZERO;
                } else if one {
                    pv.zoom = Some(1.0);
                    pv.pan = egui::Vec2::ZERO;
                } else if plus || minus {
                    // (the picture moves only by as much as it grew: at the biggest, not at all (#933))
                    let (to, pan) = crate::preview::zoom_step(scale, pv.fit, if plus { 1.25 } else { 1.0 / 1.25 }, pv.pan);
                    pv.zoom = Some(to);
                    pv.pan = pan;
                }
            }
            if checks {
                self.sh.settings.look_checker = !self.sh.settings.look_checker;
                self.sh.settings.save();
            }
        }
        // (going through the ones selected: up and down are back and on too)
        let grid = self.sh.settings.view == View::Icons && self.preview.as_ref().is_none_or(|p| p.within.len() < 2);
        let step: i64 = if hit(Key::ArrowRight) {
            1
        } else if hit(Key::ArrowLeft) {
            -1
        } else if hit(Key::ArrowDown) {
            self.pane(id).map_or(1, |p| if grid { p.cols.max(1) as i64 } else { 1 })
        } else if hit(Key::ArrowUp) {
            -self.pane(id).map_or(1, |p| if grid { p.cols.max(1) as i64 } else { 1 })
        } else {
            0
        };
        if step != 0 {
            self.look_step(id, step, ctx);
        }
    }

    /// the quick look moved on by `step` things (the arrows, its side buttons): through the things
    /// shown (the selection follows), or through the ones selected when it opened on several
    pub fn look_step(&mut self, id: PaneId, step: i64, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let keep_zoom = self.sh.settings.look_keep_zoom;
        let want = self.preview.as_ref().map(|p| p.entry.path.clone());
        let within = self.preview.as_ref().map(|p| p.within.clone()).unwrap_or_default();
        let Some(p) = self.pane(id) else { return };
        let e = if within.len() > 1 {
            // (only those still shown)
            let list: Vec<usize> = within.iter().filter_map(|w| p.index_of(w)).collect();
            let n = list.len() as i64;
            if n == 0 {
                return;
            }
            let here = want.and_then(|w| p.index_of(&w)).and_then(|i| list.iter().position(|&x| x == i)).unwrap_or(0) as i64;
            let to = (here + step).clamp(0, n - 1);
            if to == here {
                return;
            }
            let i = list[to as usize];
            p.cursor = Some(i);
            p.reveal = Some(i);
            p.entry(i).clone()
        } else {
            let n = p.shown.len() as i64;
            if n == 0 {
                return;
            }
            let at = want.and_then(|w| p.index_of(&w)).or(p.cursor).unwrap_or(0) as i64;
            let to = (at + step).clamp(0, n - 1) as usize;
            if to as i64 == at {
                return;
            }
            p.select_only(to);
            p.reveal = Some(to);
            p.entry(to).clone()
        };
        if let Some(pv) = &mut self.preview {
            pv.load(e, now, ctx);
            if !keep_zoom {
                pv.zoom = None;
            }
        }
    }

    fn zoom(&mut self, by: f32) {
        let z = (self.sh.settings.zoom + by).clamp(32.0, 256.0);
        if z != self.sh.settings.zoom {
            self.sh.settings.zoom = z;
            self.sh.settings.save();
        }
    }

    /// the arrows, Home/End, the page keys, and typing a name to jump to it
    fn move_keys(&mut self, ctx: &egui::Context, id: PaneId) {
        let view = self.sh.settings.view;
        let grid = view == View::Icons;
        let compact = view == View::Compact;
        let Some(p) = self.pane(id) else { return };
        let n = p.shown.len();
        if n == 0 {
            return;
        }
        let (cols, page) = (if grid { p.cols.max(1) } else { 1 }, p.page.max(1));
        let rows = p.rows.max(1);
        let mut to: Option<usize> = None;
        let mut extend = false;
        ctx.input_mut(|i| {
            let at = p.cursor;
            let mut step = |i: &mut egui::InputState, key: Key, f: &dyn Fn(usize) -> usize| {
                // (Shift first: the plain key takes Shift+key too, and the selection was replaced,
                // not made longer (#311))
                for m in [Modifiers::SHIFT, Modifiers::NONE] {
                    if i.consume_key(m, key) {
                        extend = m == Modifiers::SHIFT;
                        // (no cursor yet: End goes to the end, all else to the first (#312))
                        to = Some(match at {
                            Some(a) => f(a),
                            None if key == Key::End => n - 1,
                            None => 0,
                        });
                    }
                }
            };
            // (arranged freely: the nearest that way, not the next in the list, which could be
            // anywhere (#386))
            let slots = if grid && p.slots.len() == n { p.slots.as_slice() } else { &[] };
            if !slots.is_empty() {
                for (key, dir) in [(Key::ArrowDown, egui::vec2(0.0, 1.0)), (Key::ArrowUp, egui::vec2(0.0, -1.0)), (Key::ArrowRight, egui::vec2(1.0, 0.0)), (Key::ArrowLeft, egui::vec2(-1.0, 0.0))] {
                    step(i, key, &|a| nearest_toward(slots, a, dir));
                }
            }
            step(i, Key::ArrowDown, &|a| if a + cols < n { a + cols } else { a });
            step(i, Key::ArrowUp, &|a| if a >= cols { a - cols } else { a });
            if grid {
                step(i, Key::ArrowRight, &|a| (a + 1).min(n - 1));
                step(i, Key::ArrowLeft, &|a| a.saturating_sub(1));
            } else if compact {
                // (the names go down in columns: across is a column over)
                step(i, Key::ArrowRight, &|a| (a + rows).min(n - 1));
                step(i, Key::ArrowLeft, &|a| a.saturating_sub(rows));
            }
            step(i, Key::PageDown, &|a| (a + page * cols).min(n - 1));
            step(i, Key::PageUp, &|a| a.saturating_sub(page * cols));
            step(i, Key::Home, &|_| 0);
            step(i, Key::End, &|_| n - 1);
        });
        if let Some(t) = to {
            if extend { p.range_to(t) } else { p.select_only(t) }
            p.reveal = Some(t);
            return;
        }
        // typing: the first name that starts with what was typed
        let (typed, now, mods) = ctx.input(|i| {
            let t: String = i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
            (t, i.time, i.modifiers)
        });
        if !typed.is_empty() && !mods.command && !mods.alt {
            if now - p.typed_at > 1.0 {
                p.typed.clear();
            }
            p.typed.push_str(&typed.to_lowercase());
            p.typed_at = now;
            let want = p.typed.clone();
            if let Some(i) = (0..n).find(|&i| p.entry(i).name.to_lowercase().starts_with(&want)) {
                p.select_only(i);
                p.reveal = Some(i);
            }
        }
    }

    /// a token for the apps about to be started (dragout.rs: for your last click or key here)
    fn token(&self) -> Option<String> {
        self.dragout.as_ref().and_then(|d| d.token())
    }

    /// files dragged in from outside (another Strata window, another file manager): carried as a
    /// drag of Strata's own, so the folder under the pointer lights up and takes them when let go
    fn drop_in(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.sh.drop_moving = None;
        let Some(d) = &self.dragout else { return };
        let z = ctx.zoom_factor().max(0.1);
        let at = |p: (f64, f64)| egui::pos2(p.0 as f32 / z, p.1 as f32 / z);
        // (Escape while its own drag is out: called off here, before the window's parts take the
        // key for themselves. Some compositors go on with the drag till the button's let go:
        // what still comes of it is passed over)
        if self.drag_out_sent && d.active() && raw.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, .. })) {
            d.cancel();
            self.drag_called_off = true;
            egui::DragAndDrop::clear_payload(ctx);
        }
        if self.drag_called_off {
            match d.incoming() {
                crate::dragout::In::Hover(..) | crate::dragout::In::Waiting => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                // (let go, gone, or never over the window: that drag is over)
                _ => self.drag_called_off = false,
            }
            return;
        }
        // (its own drag, come back over its own window: it goes on as before it was handed over)
        let own = self.drag_out_sent && d.active();
        // (where it was let go: another folder opened before a slow app sent its list got the files)
        let over = self.tabs.get(self.tab).map(|t| (self.tab, t.panes.iter().map(|p| p.place.clone()).collect::<Vec<_>>()));
        if d.let_go() {
            if self.drop_over.is_none() {
                self.drop_over = over.clone();
            }
        } else {
            self.drop_over = None;
        }
        let elsewhere = self.drop_over.is_some() && self.drop_over != over;
        match d.incoming() {
            crate::dragout::In::Drop(_, _, _, answer) if elsewhere => {
                drop(answer);
                self.drop_over = None;
                self.drag_in = false;
                egui::DragAndDrop::clear_payload(ctx);
                raw.events.push(egui::Event::PointerGone);
                ctx.request_repaint();
            }
            crate::dragout::In::None => {}
            crate::dragout::In::Waiting => ctx.request_repaint_after(std::time::Duration::from_millis(16)),
            crate::dragout::In::Hover(files, p) => {
                if !egui::DragAndDrop::payload::<crate::ui::DragFiles>(ctx).is_some_and(|x| x.0 == files) {
                    egui::DragAndDrop::set_payload(ctx, crate::ui::DragFiles(files));
                }
                self.sh.drag_secondary = false;
                raw.events.push(egui::Event::PointerMoved(at(p)));
                self.drag_in = true;
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            crate::dragout::In::Drop(files, p, moving, answer) => {
                self.sh.drop_taken = false;
                self.drop_answer = Some(answer);
                egui::DragAndDrop::set_payload(ctx, crate::ui::DragFiles(files));
                self.sh.drag_secondary = false;
                // (its own: moved, copied or linked by its own keys, not as another app's drop)
                self.sh.drop_moving = if own { None } else { Some(moving) };
                self.drag_own_dropped = own;
                let pos = at(p);
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
                self.drag_in = false;
                ctx.request_repaint();
            }
            crate::dragout::In::Left => {
                if self.drag_in {
                    egui::DragAndDrop::clear_payload(ctx);
                    raw.events.push(egui::Event::PointerGone);
                    self.drag_in = false;
                }
            }
        }
    }

    /// Ctrl+C/X/V while a name or path is being typed are the text's, not the files'
    /// files dragged past the window's edge: on into other apps
    pub fn drag_out(&mut self, ctx: &egui::Context) {
        // (a drop from another app: taken by a folder this frame, or not (#119))
        if let Some(a) = self.drop_answer.take() {
            a.give(std::mem::take(&mut self.sh.drop_taken));
        }
        let Some(d) = &self.dragout else { return };
        d.pump();
        if self.drag_out_sent {
            // (The button let go here, as egui saw it: the compositor never took the drag, so no
            // word of its end would come; called off too, or the next ones were never handed over)
            let down = ctx.input(|i| i.pointer.primary_down());
            if d.active() && !down && !self.drag_own_dropped {
                d.cancel();
            }
            // (the other app asks for the files while it's out: frames keep coming to answer)
            if d.active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                ctx.request_repaint();
            }
            return;
        }
        let Some(files) = egui::DragAndDrop::payload::<crate::ui::DragFiles>(ctx) else { return };
        // (Handed to the compositor as soon as the drag starts, not only past the window's edge:
        // a menu, a panel or another window lying over Strata's is inside that edge, so files
        // could never be dragged onto it. Over Strata's own window it comes back as a drag in and
        // goes on as its own (drop_in), with its own keys and rules)
        let down = ctx.input(|i| i.pointer.primary_down());
        if down && !self.sh.drag_secondary && d.start(files.0.clone()) {
            self.drag_out_sent = true;
            self.drag_own_dropped = false;
        }
    }

    pub fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.drop_in(ctx, raw);
        // (files the desktop hands over as dropped (X11): let go where the pointer is, as a drag of
        // Strata's own, so the pane and folder under it take them (and nothing does outside one);
        // they all went into the active pane's folder (#689))
        let dropped: Vec<PathBuf> = std::mem::take(&mut raw.dropped_files).into_iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_absolute()).collect();
        if !dropped.is_empty() {
            let pos = raw.events.iter().rev().find_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).or_else(|| ctx.input(|i| i.pointer.latest_pos()));
            if let Some(pos) = pos {
                egui::DragAndDrop::set_payload(ctx, crate::ui::DragFiles(dropped));
                self.sh.drag_secondary = false;
                self.sh.drop_moving = Some(false);
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
                ctx.request_repaint();
            }
        }
        // (a drag out over: the button let go, as the compositor kept that release)
        if self.drag_out_sent && !self.dragout.as_ref().is_some_and(|d| d.active()) {
            self.drag_out_sent = false;
            // (let go over Strata's own window: that release was already given, there)
            if !std::mem::take(&mut self.drag_own_dropped) {
                // (nothing of it is left to drop here: the release below is only egui's)
                egui::DragAndDrop::clear_payload(ctx);
                self.drag_in = false;
                let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
                raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
                raw.events.push(egui::Event::PointerGone);
            }
        }
        // the path being typed: Tab completes a folder, Escape goes back to the steps as they were
        // (egui would move the focus on with Tab, and Escape cleared the selection too)
        if let Some(f) = ctx.memory(|m| m.focused()) {
            for (ti, t) in self.tabs.iter_mut().enumerate() {
                for (pi, p) in t.panes.iter_mut().enumerate() {
                    if p.edit_path.is_none() || f != egui::Id::unique(("path", (ti, pi))) {
                        continue;
                    }
                    raw.events.retain(|e| match e {
                        egui::Event::Key { key: Key::Tab, pressed, modifiers, .. } if !modifiers.any() => {
                            if *pressed {
                                p.complete = true;
                            }
                            false
                        }
                        egui::Event::Key { key: Key::Escape, pressed: true, .. } => {
                            p.edit_path = None;
                            p.completions.clear();
                            false
                        }
                        _ => true,
                    });
                }
            }
        }
        if !ctx.text_edit_focused() {
            return;
        }
        let mut out = Vec::with_capacity(raw.events.len());
        for e in raw.events.drain(..) {
            match &e {
                egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.command && !modifiers.alt && !modifiers.shift => match key {
                    Key::C => out.push(egui::Event::Copy),
                    Key::X => out.push(egui::Event::Cut),
                    Key::V => {
                        if let Some(t) = crate::clip::text() {
                            out.push(egui::Event::Paste(t.replace("\r\n", "\n").lines().next().unwrap_or("").to_string()));
                        }
                    }
                    _ => out.push(e),
                },
                _ => out.push(e),
            }
        }
        raw.events = out;
    }

    /// asked to close while copies or other work go on: a question first. They ended with the window,
    /// and a file cut off in the middle stayed where it was copied to
    pub fn closing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || !self.sh.jobs.iter().any(|j| !j.finished.load(Ordering::SeqCst)) {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.dialog = Some(Dialog::Closing);
        ctx.request_repaint();
    }

    /// a question answered
    pub fn answer(&mut self, ctx: &egui::Context, yes: Option<Conflict>) {
        match self.dialog.take() {
            Some(Dialog::Closing) => match yes {
                Some(Conflict::KeepBoth) => self.sh.closing = true,
                Some(_) => {
                    for j in &self.sh.jobs {
                        j.cancel.store(true, Ordering::SeqCst);
                    }
                    self.sh.closing = true;
                }
                None => {}
            },
            Some(Dialog::Delete(paths, same)) => {
                if yes.is_some() {
                    let j = ops::delete(ctx, paths.into_iter().zip(same).collect());
                    self.job(j);
                }
            }
            Some(Dialog::Purge(entries, same)) => {
                if yes.is_some() {
                    let j = ops::purge(ctx, entries.into_iter().zip(same).filter_map(|(e, w)| Some((e.path, e.info?, w))).collect(), 0);
                    self.job(j);
                }
            }
            Some(Dialog::EmptyTrash(items)) => {
                if yes.is_some() {
                    let j = ops::purge(ctx, items, ops::trash_list_counted().1);
                    self.job(j);
                }
            }
            Some(Dialog::Conflict { sources, dest, moving, clashes, reveal }) => {
                if yes.is_some() {
                    // (each name its own answer; anything else that turned up meanwhile is kept beside)
                    let each: HashMap<PathBuf, Conflict> = clashes.into_iter().map(|c| (c.path, c.choice)).collect();
                    let j = ops::transfer_each(ctx, sources, dest, Conflict::KeepBoth, each, moving);
                    if let Some(to) = reveal {
                        self.reveal_jobs.insert(j.id, to);
                    }
                    self.job(j);
                }
            }
            Some(Dialog::SendOver { sources, dest, moving, to }) => {
                if yes.is_some() {
                    self.ask_transfer(sources, dest, moving, Some(to), ctx);
                }
            }
            Some(Dialog::PastePicture { dest, img, name, webp, .. }) => {
                if yes.is_some() {
                    let to = dest.join(format!("{}.{}", name.trim(), if webp { "webp" } else { "png" }));
                    let (tx, rx) = channel();
                    let ctx = ctx.clone();
                    // (made and written on a thread: a big screenshot takes a moment)
                    std::thread::spawn(move || {
                        let r = crate::clip::write_picture(&img, &to, webp);
                        let _ = tx.send((to, r));
                        ctx.request_repaint();
                    });
                    self.picture_rx = Some(rx);
                }
            }
            Some(Dialog::Copies { hunt, .. }) => hunt.stop.store(true, Ordering::Relaxed),
            Some(Dialog::Fills { survey, .. }) => survey.stop.store(true, Ordering::Relaxed),
            Some(Dialog::Properties(p)) => {
                p.stop.store(true, Ordering::Relaxed);
                if let Some(s) = &p.sums {
                    s.stop.store(true, Ordering::Relaxed);
                }
            }
            Some(Dialog::Import { from, to, .. }) => {
                if yes.is_some() {
                    // (the card can't be read now (taken out?): said, nothing made, not a "done"
                    // copy of nothing (#417))
                    let sources: Result<Vec<PathBuf>, std::io::Error> = std::fs::read_dir(&from).and_then(|rd| rd.map(|e| e.map(|e| e.path())).collect());
                    let sources = match sources {
                        Ok(v) if !v.is_empty() => v,
                        Ok(_) => {
                            self.toast(trf("{} is empty now: nothing was copied", &[&(util::tilde(&from))]), true, ctx);
                            return;
                        }
                        Err(e) => {
                            self.toast(trf("Couldn't read {}: {}. Nothing was copied", &[&(util::tilde(&from)), &e]), true, ctx);
                            return;
                        }
                    };
                    if let Err(e) = std::fs::create_dir_all(&to) {
                        self.toast(trf("Couldn't make {}: {}", &[&(util::tilde(&to)), &e]), true, ctx);
                        return;
                    }
                    self.transfer(sources, to.clone(), false, Conflict::KeepBoth, ctx);
                    let id = self.active();
                    self.go(id, Place::Dir(to), ctx, true);
                }
            }
            Some(Dialog::Autorun { program }) => {
                if yes.is_some() {
                    let dir = program.parent().map(Path::to_path_buf).unwrap_or_default();
                    let mut c = if open::is_executable(&program) { std::process::Command::new(&program) } else {
                        let mut c = std::process::Command::new("sh");
                        c.arg(&program);
                        c
                    };
                    c.current_dir(&dir);
                    if let Err(e) = util::spawn_detached(&mut c) {
                        self.toast(trf("Couldn't run it: {}", &[&e]), true, ctx);
                    }
                }
            }
            Some(Dialog::GitRestore { root, paths }) => {
                if yes.is_some() {
                    self.perform(Action::Git(root, git::Cmd::Restore(paths)), ctx);
                }
            }
            Some(Dialog::EmptyCollection) => {
                if yes.is_some() {
                    match crate::gathered::clear() {
                        Ok(v) => self.sh.collected = v,
                        Err(e) => self.toast(e, true, ctx),
                    }
                    self.reload_places(Place::Collection, ctx);
                }
            }
            Some(Dialog::Collection { items, dest, pack, .. }) => {
                if yes.is_some() {
                    let to = util::absolute_in(&util::home(), &util::expand(dest.trim()));
                    if let Err(e) = std::fs::create_dir_all(&to) {
                        self.toast(trf("Couldn't make {}: {}", &[&(util::tilde(&to)), &e]), true, ctx);
                        return;
                    }
                    match pack {
                        Some((kinds, at, name)) => {
                            let j = convert::start_named(ctx, items, kinds[at].clone(), self.sh.settings.quality, to, Some(name.trim().to_string()));
                            self.job(j);
                        }
                        None => self.ask_transfer(items, to, false, None, ctx),
                    }
                }
            }
            Some(Dialog::ClearRecent) => {
                if yes.is_some() {
                    if let Err(e) = recent::forget(None) {
                        self.toast(e, true, ctx);
                    }
                    self.reload_places(Place::Recent, ctx);
                }
            }
            _ => {}
        }
    }
}

/// where Copy (or Move) to the other folder goes from this pane: the other pane of its tab, and
/// its folder; Err says why it can't (one folder shown, the other isn't a folder, the same one)
pub fn over_to(tabs: &[Tab], from: PaneId, here: &Place, sources: &[PathBuf]) -> Result<(PaneId, PathBuf), String> {
    let tab = tabs.get(from.0).ok_or(tr("No such tab"))?;
    if tab.panes.len() < 2 {
        return Err(tr("Show two folders side by side first").into());
    }
    let to = (from.0, 1 - from.1.min(1));
    let Place::Dir(dest) = &tab.panes[to.1].place else { return Err(tr("The other side isn't a folder").into()) };
    if here.dir() == Some(dest.as_path()) || sources.iter().all(|s| s.parent() == Some(dest.as_path())) {
        return Err(tr("The other side is this same folder").into());
    }
    Ok((to, dest.clone()))
}

/// how many files are in a folder, all the way down (stops at `most`)
/// (photos and videos, other files, whether it stopped at `most`)
fn count_files(dir: &Path, most: usize, stop: &AtomicBool) -> (usize, usize, bool) {
    let (mut n, mut other) = (0, 0);
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            return (n, other, true);
        }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(e.path()),
                Ok(t) if t.is_file() => {
                    let kind = crate::mime::kind_of(crate::mime::db().of_name(&e.file_name().to_string_lossy()));
                    if matches!(kind, Kind::Image | Kind::Video) {
                        n += 1;
                    } else {
                        other += 1;
                    }
                }
                _ => {}
            }
            if n + other >= most {
                return (n, other, true);
            }
        }
    }
    (n, other, false)
}

/// seconds as a clock: "3:07", "1:02:03", "0:04.5" (tenths when there are any)
pub fn clock(secs: f64) -> String {
    // (rounded as a whole: 12.98 s was 0:12, its .98 dropped (#521))
    let tenths = (secs.max(0.0) * 10.0).round() as u64;
    let (whole, tenth) = (tenths / 10, tenths % 10);
    let (h, m, sec) = (whole / 3600, whole % 3600 / 60, whole % 60);
    let base = if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") };
    if tenth > 0 { format!("{base}.{tenth}") } else { base }
}

/// a clock as typed ("1:05", "65.5", "1:02:03") in seconds
pub fn unclock(text: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in text.trim().split(':') {
        let v: f64 = part.trim().replace(',', ".").parse().ok()?;
        if v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    Some(total)
}

#[cfg(test)]
mod tab_tests {
    use super::*;

    #[test]
    fn pinned_tabs_stay_in_front() {
        let pins = [true, true, false, false, false];
        assert_eq!(tab_slot(&pins, 0, 4), 1, "a pinned one goes no further than the pinned");
        assert_eq!(tab_slot(&pins, 4, 0), 2, "an unpinned one no nearer than after them");
        assert_eq!(tab_slot(&pins, 3, 4), 4);
        assert_eq!(tab_slot(&pins, 2, 9), 4);
        assert_eq!(tab_slot(&[false, false], 0, 1), 1);
        let w = search::words("pic hol");
        assert!(tab_matches(&w, "Holiday", "~/Pictures/Holiday"));
        assert!(!tab_matches(&w, "Music", "~/Music"));
        assert!(tab_matches(&search::words("music"), "Music", "~/Music"));
    }

    /// a start from the tabs kept, with only the places in `there` to be found: the tabs it
    /// opens, the one in front, and what it keeps for the start after
    fn start(k: &marks::Kept, there: &[&str]) -> (Vec<(Vec<String>, usize, bool)>, usize, marks::Kept) {
        let (tabs, front, away) = tabs_from(k, |p| there.contains(&p));
        let kept = marks::Kept {
            tabs: tabs.iter().map(|(sides, active, _)| sides[*active].clone()).collect(),
            front,
            pinned: tabs.iter().filter(|t| t.2).count(),
            splits: tabs.iter().map(|(sides, active, _)| (sides.len() == 2).then(|| (sides[0].clone(), sides[1].clone(), *active))).collect(),
            away,
        };
        (tabs, front, kept)
    }

    fn plain(places: &[&str], front: usize, pinned: usize) -> marks::Kept {
        marks::Kept { tabs: places.iter().map(|p| p.to_string()).collect(), front, pinned, splits: vec![None; places.len()], away: Vec::new() }
    }

    fn names(tabs: &[(Vec<String>, usize, bool)]) -> Vec<&str> {
        tabs.iter().map(|t| t.0[t.1].as_str()).collect()
    }

    /// tabs whose drives were out come back where they were, side by side or apart (#916)
    #[test]
    fn tabs_that_were_away_come_back_in_their_order() {
        for (all, here) in [(vec!["/h", "/usb/a", "/usb/b", "/pics"], vec!["/h", "/pics"]), (vec!["/h", "/usb/a", "/pics", "/usb/b", "/docs"], vec!["/h", "/pics", "/docs"]), (vec!["/usb/a", "/usb/b", "/h"], vec!["/h"]), (vec!["/h", "/usb/a", "/usb/b"], vec!["/h"])] {
            let front = all.iter().position(|p| *p == "/h").unwrap();
            let (tabs, f, kept) = start(&plain(&all, front, 0), &here);
            assert_eq!(names(&tabs), here);
            assert_eq!(tabs[f].0[0], "/h", "the same tab in front");
            // (still out at the next start: nothing lost, nothing turned round)
            let (tabs, _, kept) = start(&kept, &here);
            assert_eq!(names(&tabs), here);
            let (tabs, f, kept) = start(&kept, &all);
            assert_eq!(names(&tabs), all);
            assert_eq!(tabs[f].0[0], "/h");
            assert!(kept.away.is_empty());
        }
        // (kept by a Strata of before, which counted the same way: both at 1)
        let mut old = plain(&["/h", "/pics"], 0, 0);
        old.away = vec![marks::Away { at: 1, place: "/usb/a".into(), ..Default::default() }, marks::Away { at: 1, place: "/usb/b".into(), ..Default::default() }];
        assert_eq!(names(&start(&old, &["/h", "/usb/a", "/usb/b", "/pics"]).0), ["/h", "/usb/a", "/usb/b", "/pics"]);
    }

    /// a pinned tab whose drive was out is pinned when it comes back, among the pinned (#915)
    #[test]
    fn a_pinned_tab_that_was_away_comes_back_pinned() {
        let all = ["/usb/work", "/h", "/docs"];
        let (tabs, front, kept) = start(&plain(&all, 2, 2), &["/h", "/docs"]);
        assert_eq!(tabs, [(vec!["/h".to_string()], 0, true), (vec!["/docs".to_string()], 0, false)]);
        assert_eq!((front, kept.pinned), (1, 1));
        assert!(kept.away[0].pinned);
        let (tabs, front, kept) = start(&kept, &all);
        assert_eq!(names(&tabs), all);
        assert_eq!(tabs.iter().map(|t| t.2).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!((front, kept.pinned), (2, 2));
        // (one that wasn't pinned never lands among the pinned)
        let mut k = plain(&["/h", "/docs"], 0, 1);
        k.away = vec![marks::Away { at: 0, place: "/usb/a".into(), ..Default::default() }];
        let (tabs, _, _) = start(&k, &["/h", "/docs", "/usb/a"]);
        assert_eq!(tabs.iter().map(|t| (t.0[0].as_str(), t.2)).collect::<Vec<_>>(), [("/h", true), ("/usb/a", false), ("/docs", false)]);
    }

    /// a split tab with one side on a drive that is out stays split, both sides kept (#914)
    #[test]
    fn a_split_tab_keeps_both_sides_when_one_is_away() {
        let mut k = plain(&["/h", "/docs"], 0, 0);
        k.splits[0] = Some(("/h".into(), "/usb/x".into(), 0));
        let (tabs, _, kept) = start(&k, &["/h", "/docs"]);
        assert_eq!(tabs[0], (vec!["/h".to_string(), "/usb/x".to_string()], 0, false));
        assert_eq!(kept.splits, k.splits, "kept as it was for the next start");
        assert!(kept.away.is_empty());
        // (the side in front is the one that is out: still both, the same one in front)
        k.tabs[0] = "/usb/x".into();
        k.splits[0] = Some(("/h".into(), "/usb/x".into(), 1));
        assert_eq!(start(&k, &["/h", "/docs"]).0[0], (vec!["/h".to_string(), "/usb/x".to_string()], 1, false));
        // (neither side there: kept whole for when they are)
        k.splits[0] = Some(("/usb/y".into(), "/usb/x".into(), 1));
        let (tabs, _, kept) = start(&k, &["/h", "/docs"]);
        assert_eq!(names(&tabs), ["/docs"]);
        let (tabs, _, _) = start(&kept, &["/docs", "/usb/x", "/usb/y"]);
        assert_eq!(tabs[0], (vec!["/usb/y".to_string(), "/usb/x".to_string()], 1, false));
    }

    /// a place in a renamed folder goes with it, whichever window renamed it (#917)
    #[test]
    fn places_follow_a_renamed_folder() {
        let pairs = [(PathBuf::from("/a/old"), PathBuf::from("/a/new"))];
        let mut pl = Place::Dir(PathBuf::from("/a/old/sub"));
        assert!(place_follows(&mut pl, &pairs));
        assert_eq!(pl, Place::Dir(PathBuf::from("/a/new/sub")));
        let mut pl = Place::Dir(PathBuf::from("/a/old"));
        assert!(place_follows(&mut pl, &pairs));
        assert_eq!(pl, Place::Dir(PathBuf::from("/a/new")));
        // (only what is in it: a name that begins the same stays, and so does what isn't a folder)
        let mut pl = Place::Dir(PathBuf::from("/a/older"));
        assert!(!place_follows(&mut pl, &pairs));
        assert_eq!(pl, Place::Dir(PathBuf::from("/a/older")));
        assert!(!place_follows(&mut Place::Trash, &pairs));
    }

    #[test]
    fn arrows_go_to_the_nearest_that_way() {
        // (put freely: 0 at the left, 1 far right, 2 just right of 0 but a little lower (#386))
        let r = |x: f32, y: f32| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(80.0, 90.0));
        let slots = [r(0.0, 0.0), r(600.0, 0.0), r(100.0, 20.0), r(0.0, 200.0)];
        assert_eq!(nearest_toward(&slots, 0, egui::vec2(1.0, 0.0)), 2);
        assert_eq!(nearest_toward(&slots, 2, egui::vec2(-1.0, 0.0)), 0);
        assert_eq!(nearest_toward(&slots, 0, egui::vec2(0.0, 1.0)), 3);
        assert_eq!(nearest_toward(&slots, 0, egui::vec2(-1.0, 0.0)), 0, "none that way: stays");
        let (a, b) = (PathBuf::from("/x/a/1"), PathBuf::from("/x/b/2"));
        let g = beside_each(&[a.clone(), b.clone(), PathBuf::from("/x/a/3")]);
        assert_eq!(g.len(), 2, "a link beside each one (#454)");
        assert_eq!(g[0], (PathBuf::from("/x/a"), vec![a, PathBuf::from("/x/a/3")]));
        assert_eq!(g[1], (PathBuf::from("/x/b"), vec![b]));
    }
}

#[cfg(test)]
mod over_tests {
    use super::*;

    #[test]
    fn the_other_side_is_where_things_go() {
        let tab = |a: Place, b: Option<Place>| Tab::new(std::iter::once(a).chain(b).map(Pane::new).collect(), 0);
        let (pics, music) = (PathBuf::from("/x/Pictures"), PathBuf::from("/x/Music"));
        let sel = vec![pics.join("a.jpg")];
        // (one folder shown: nowhere to send to)
        let tabs = vec![tab(Place::Dir(pics.clone()), None)];
        assert!(over_to(&tabs, (0, 0), &Place::Dir(pics.clone()), &sel).is_err());
        // (side by side: from the left into the right, and back)
        let tabs = vec![tab(Place::Dir(pics.clone()), Some(Place::Dir(music.clone())))];
        assert_eq!(over_to(&tabs, (0, 0), &Place::Dir(pics.clone()), &sel), Ok(((0, 1), music.clone())));
        assert_eq!(over_to(&tabs, (0, 1), &Place::Dir(music.clone()), &[music.join("s.mp3")]), Ok(((0, 0), pics.clone())));
        // (the same folder on both sides, or the other side not a folder: refused)
        let tabs = vec![tab(Place::Dir(pics.clone()), Some(Place::Dir(pics.clone())))];
        assert!(over_to(&tabs, (0, 0), &Place::Dir(pics.clone()), &sel).is_err());
        let tabs = vec![tab(Place::Dir(pics.clone()), Some(Place::Trash))];
        assert!(over_to(&tabs, (0, 0), &Place::Dir(pics.clone()), &sel).is_err());
    }
}

#[cfg(test)]
mod clock_tests {
    #[test]
    fn clocks_both_ways() {
        assert_eq!(super::clock(187.0), "3:07");
        assert_eq!(super::clock(3723.0), "1:02:03");
        assert_eq!(super::clock(12.98), "0:13", "the tenths carried into the seconds (#521)");
        assert_eq!(super::clock(59.96), "1:00");
        assert_eq!(super::clock(4.5), "0:04.5");
        assert_eq!(super::unclock("1:05"), Some(65.0));
        assert_eq!(super::unclock("65,5"), Some(65.5));
        assert_eq!(super::unclock("1:02:03"), Some(3723.0));
        assert_eq!(super::unclock("x"), None);
    }
}
