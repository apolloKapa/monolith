//! The window's state, and everything it does: going places, selecting, the work started from
//! menus and keys. What is drawn is in ui.rs; it only ever asks for things by adding an `Action`.

use std::collections::HashSet;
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

/// (tab, pane in it)
pub type PaneId = (usize, usize);

/// "Moving 3 things" once it is over: "Moved 3 things"
fn done_text(title: &str) -> String {
    for (doing, done) in [("Moving", "Moved"), ("Copying", "Copied"), ("Deleting", "Deleted"), ("Converting", "Converted"), ("Extracting", "Extracted"), ("Installing", "Installed"), ("Restoring", "Put back"), ("Emptying", "Emptied"), ("Undoing", "Undone"), ("Making", "Made")] {
        if let Some(rest) = title.strip_prefix(doing) {
            return format!("{done}{rest}");
        }
    }
    format!("Done: {title}")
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
    pub filtering: bool,
    pub focus_filter: bool,
    /// bring this one into view
    pub reveal: Option<usize>,
    pub select_after: Vec<PathBuf>,
    /// …and their properties shown once they are
    pub props_after: bool,
    pub rename: Option<Rename>,
    pub edit_path: Option<(String, bool)>,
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
    /// this folder's own way of being shown (Settings: each folder remembers it)
    pub look: Option<Look>,
    /// the compact view: how many go down a column (the arrows across move by that)
    pub rows: usize,
}

impl Pane {
    pub fn new(place: Place) -> Pane {
        Pane {
            place,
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
            filtering: false,
            focus_filter: false,
            reveal: None,
            select_after: Vec::new(),
            props_after: false,
            rename: None,
            edit_path: None,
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
            look: None,
            rows: 1,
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
        self.entries = entries;
        self.shown.clear();
        self.cursor = None;
        self.refilter(s);
        self.cursor = at.and_then(|p| self.index_of(&p));
        self.anchor = self.cursor;
    }

    pub fn refilter(&mut self, s: &Settings) {
        let at = self.cursor.and_then(|c| self.shown.get(c)).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        let look = self.look_in(s);
        dir::sort(&mut self.entries, look.sort, look.descending, s.folders_first);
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
        let trash = self.place == Place::Trash;
        self.shown = (0..self.entries.len()).filter(|&i| {
            let e = &self.entries[i];
            (s.hidden || trash || !e.hidden) && (words.is_empty() || search::matches(&e.name, &words))
        }).collect();
        self.cursor = at.and_then(|p| self.index_of(&p));
        self.anchor = self.cursor;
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

    /// things from all over (Recent, Starred, a search below): each says where it is
    pub fn mixed(&self) -> bool {
        matches!(self.place, Place::Recent | Place::Starred) || self.search.is_some()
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
            Place::Starred => util::config_dir().join("strata"),
        }
    }
}

pub struct Tab {
    pub panes: Vec<Pane>,
    pub active: usize,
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
    OpenWithAsk(Vec<PathBuf>, String),
    Run(PathBuf),
    NewTab(Place),
    CloseTab(usize),
    SwitchTab(usize),
    Split,
    NewWindow,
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
    ConvertInside(Vec<PathBuf>, Kind, Target),
    Extract(Vec<PathBuf>, PathBuf),
    /// .ttf / .otf files put in your fonts folder
    InstallFonts(Vec<PathBuf>),
    Bookmark(PathBuf, bool),
    Mount(String),
    Unmount(String),
    Terminal(PathBuf),
    Properties(Vec<Entry>),
    CopyText(String),
    Undo,
    Resort,
    Colours(Colours),
    Save,
    About,
    Settings,
    /// the drive switches changed: the helper started or stopped
    Automount,
    Toast(String),
    Duplicate(Vec<PathBuf>),
    Star(Vec<PathBuf>, bool),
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
    WriteTags(PathBuf, Vec<String>),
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
    /// a folder arranged freely (or lined up again: its places forgotten)
    Arrange(PathBuf, bool),
    LineUp(PathBuf),
    /// things placed freely: (name, where)
    Place(PathBuf, Vec<(String, (f32, f32))>),
}

pub struct RenameMany {
    pub id: PaneId,
    pub paths: Vec<PathBuf>,
    pub names: Vec<String>,
    pub rule: rename::Rule,
}

pub struct Connect {
    pub url: String,
    pub password: String,
    pub keep: bool,
    pub error: Option<String>,
    pub busy: bool,
    /// where the address field puts its cursor the first time
    pub fresh: bool,
}

pub struct Props {
    pub entries: Vec<Entry>,
    pub size: Arc<AtomicU64>,
    pub done: Arc<AtomicBool>,
    pub stop: Arc<AtomicBool>,
    /// 0 about it, 1 rights, 2 emblems, 3 the song's tags
    pub tab: u8,
    /// the song's tags, as read (and being changed)
    pub tags: Option<Result<Vec<String>, String>>,
    /// picking an icon of its own: the words looked for
    pub picking: Option<String>,
}

pub enum Dialog {
    Delete(Vec<PathBuf>),
    Purge(Vec<Entry>),
    EmptyTrash,
    Conflict { sources: Vec<PathBuf>, dest: PathBuf, moving: bool, names: Vec<String> },
    Properties(Props),
    OpenWith { paths: Vec<PathBuf>, mime: String, filter: String, always: bool },
    About,
    Settings,
    RenameMany(RenameMany),
    Connect(Connect),
    ClearRecent,
    SelectPattern { id: PaneId, pattern: String, case: bool, fresh: bool },
    GitCommit { root: PathBuf, message: String, all: bool },
    GitRestore { root: PathBuf, paths: Vec<PathBuf> },
    Share { share: share::Share, shared: bool, error: Option<String> },
    Nearby { rx: Option<Receiver<Result<Vec<lan::Found>, String>>>, found: Vec<lan::Found>, error: Option<String> },
    /// a camera's photos: copied from `from` (DCIM) into `to`?
    Import { from: PathBuf, to: PathBuf, n: usize },
    /// a drive's own program: run it?
    Autorun { program: PathBuf },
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
    Unmounted(Result<(), String>),
}

/// a server connected or let go (in the background)
pub enum NetDone {
    Connected { url: String, keep: bool, r: Result<PathBuf, String> },
    Disconnected(Result<(), String>),
}

/// what a menu on the selection offers, worked out once when the selection changes
pub struct MenuCache {
    pub key: Vec<PathBuf>,
    pub targets: Vec<Target>,
    pub apps: Vec<&'static open::App>,
    pub mime: String,
}

/// what the folders selected hold, looked up on a thread when their menu opens
pub struct Inside {
    pub key: Vec<PathBuf>,
    pub rx: Receiver<Vec<(Kind, usize, Vec<String>)>>,
    pub found: Option<Vec<(Kind, usize, Vec<String>)>>,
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
    /// Strata running as root (Open as administrator)
    pub admin: bool,
    /// Settings: your own menu item being changed (its place), the command whose keys are
    /// being set (the next keys pressed)
    pub editing: Option<usize>,
    pub recording: Option<&'static str>,
}

impl Sh {
    pub fn act(&mut self, a: Action) {
        self.actions.push(a);
    }

    /// what the selection can be opened with and turned into
    pub fn menu_for(&mut self, sel: &[Entry]) -> &MenuCache {
        let key: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
        if self.menu.as_ref().is_none_or(|m| m.key != key) {
            let mime = sel.first().map(|e| e.mime.clone()).unwrap_or_default();
            let same = !mime.is_empty() && sel.iter().all(|e| e.mime == mime && !e.is_dir);
            self.menu = Some(MenuCache { key, targets: convert::targets_for(sel), apps: if same { open::apps_for(&mime) } else { Vec::new() }, mime: if same { mime } else { String::new() } });
        }
        self.menu.as_ref().unwrap()
    }

    /// what is inside the folders selected (None while it is being looked up)
    pub fn inside_of(&mut self, folders: &[PathBuf], ctx: &egui::Context) -> Option<&Vec<(Kind, usize, Vec<String>)>> {
        if self.inside.as_ref().is_none_or(|i| i.key != folders) {
            let (tx, rx) = channel();
            let (f, ctx) = (folders.to_vec(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(convert::scan_inside(&f));
                ctx.request_repaint();
            });
            self.inside = Some(Inside { key: folders.to_vec(), rx, found: None });
        }
        let i = self.inside.as_mut().unwrap();
        if i.found.is_none() {
            if let Ok(v) = i.rx.try_recv() {
                i.found = Some(v);
            }
        }
        i.found.as_ref()
    }
}

pub struct App {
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
    tabs_kept: Vec<String>,
    /// files dragged out into other apps (Wayland)
    pub dragout: Option<crate::dragout::DragOut>,
    /// a drag handed to the compositor: its button's release never comes to us
    drag_out_sent: bool,
    /// the window's background in the shell's style (skin.rs)
    pub skin: crate::skin::Skin,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Vec<Place>) -> App {
        let settings = Settings::load();
        let theme = theme::load(settings.colours);
        theme::apply(ctx, &theme);
        theme::install_fonts(ctx, &theme.font);
        let icons = Icons::new(&theme::icon_theme(), &theme);
        let font = theme.font.clone();
        let sh = Sh { settings, theme, icons, thumbs: Thumbs::new(ctx), clip: Clip::default(), actions: Vec::new(), spots: places::fixed(), bookmarks: places::bookmarks(), drives: Vec::new(), menu: None, inside: None, jobs: Vec::new(), undo: Vec::new(), toast: None, drive_busy: None, udisks: None, pickable: Vec::new(), stars: recent::starred(), servers: Vec::new(), net_busy: None, sizes: Sizes::new(ctx), redo: Vec::new(), marks: Marks::load(), folders: Folders::load(), customs: crate::actions::load(), repos: Repos::new(ctx), shares: Vec::new(), tree: Tree::new(), drop_ask: None, drag_secondary: false, admin: unsafe { libc::geteuid() } == 0, editing: None, recording: None };
        let mut app = App { tabs: Vec::new(), tab: 0, sh, dialog: None, loader: dir::Loader::new(), watcher: dir::Watcher::new(ctx), watch: theme::Watch::new(), next_gen: 1, handled: HashSet::new(), drives_rx: None, drives_at: -100.0, drives_changed: crate::places::watch_drives(ctx), drive_rx: None, net_rx: None, servers_rx: None, connected: Vec::new(), preview: None, dialog_at: 0.0, dialog_shown: false, font, title: String::new(), first: true, frame_look: None, tabs_kept: Vec::new(), dragout: None, drag_out_sent: false, skin: crate::skin::Skin::default() };
        // (nothing asked for: the tabs open at the last close, when Settings says so)
        let mut front = 0;
        let start = if start.is_empty() && app.sh.settings.restore_tabs {
            let (kept, f) = marks::load_tabs();
            front = f;
            kept.iter().filter_map(|k| match k.as_str() {
                "trash:" => Some(Place::Trash),
                "recent:" => Some(Place::Recent),
                "starred:" => Some(Place::Starred),
                p => Some(Place::Dir(PathBuf::from(p))).filter(|_| Path::new(p).is_dir()),
            }).collect()
        } else {
            start
        };
        let start = if start.is_empty() { vec![Place::Dir(util::home())] } else { start };
        for p in start {
            let mut pane = Pane::new(p);
            pane.look = app.folder_look(&pane.place);
            app.tabs.push(Tab { panes: vec![pane], active: 0 });
        }
        app.tab = front.min(app.tabs.len() - 1);
        // (shared folders: only where Samba is)
        if share::missing().is_none() {
            app.sh.shares = share::list();
        }
        for t in 0..app.tabs.len() {
            app.load((t, 0), ctx);
        }
        // (the tools are looked for now, not when the first menu opens)
        std::thread::spawn(|| {
            convert::tools();
            open::apps();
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
        if self.sh.undo.len() > 30 {
            self.sh.undo.remove(0);
        }
        self.sh.redo.clear();
    }

    /// things moved or renamed (from → to): their stars, marks and folders' ways go along
    fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        recent::starred_moved(pairs);
        self.sh.stars = recent::starred();
        self.sh.marks.moved(pairs);
        self.sh.folders.moved(pairs);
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
    pub fn ask_drive(&mut self, import: bool, at: PathBuf) {
        if import {
            let from = ["DCIM", "dcim"].iter().map(|d| at.join(d)).find(|d| d.is_dir()).unwrap_or_else(|| at.join("DCIM"));
            let n = count_files(&from, 100_000);
            let to = crate::places::user_dir("PICTURES", "Pictures").join(format!("Imported {}", &util::iso_time(util::now())[..10]));
            self.dialog = Some(Dialog::Import { from, to, n });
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

    fn rewatch(&mut self) {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for t in &self.tabs {
            for p in &t.panes {
                let d = p.watched();
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
        }
        self.watcher.set(&dirs);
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
            p.forward.clear();
        }
        p.place = place;
        p.entries.clear();
        p.shown.clear();
        p.selected.clear();
        p.cursor = None;
        p.anchor = None;
        p.error = None;
        p.filter.clear();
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

    /// what the drawing asked for, done
    pub fn perform(&mut self, a: Action, ctx: &egui::Context) {
        match a {
            Action::Go(id, place) => {
                // (a path typed that is a file: its folder, with the file selected)
                if let Place::Dir(p) = &place {
                    if !p.is_dir() {
                        if p.exists() {
                            if let Some(parent) = p.parent() {
                                let (parent, file) = (parent.to_path_buf(), p.clone());
                                self.go(id, Place::Dir(parent), ctx, true);
                                if let Some(pn) = self.pane(id) {
                                    pn.select_after = vec![file];
                                }
                            }
                        } else {
                            self.toast(format!("There is no “{}”", util::tilde(p)), true, ctx);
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
                        if let Some(up) = d.parent() {
                            let (up, from) = (up.to_path_buf(), d.clone());
                            self.go(id, Place::Dir(up), ctx, true);
                            if let Some(p) = self.pane(id) {
                                p.select_after = vec![from];
                            }
                        }
                    }
                    Place::Trash | Place::Recent | Place::Starred => self.go(id, Place::Dir(util::home()), ctx, true),
                }
            }
            Action::Reload => self.reload_all(ctx),
            Action::Focus(id) => {
                if id.0 < self.tabs.len() && id.1 < self.tabs[id.0].panes.len() {
                    self.tab = id.0;
                    self.tabs[id.0].active = id.1;
                }
            }
            Action::Open(id, entries) => {
                let trash = self.pane(id).is_some_and(|p| p.place == Place::Trash);
                if trash {
                    if !entries.is_empty() {
                        self.perform(Action::Properties(entries), ctx);
                    }
                    return;
                }
                let mut first_dir = true;
                let mut opened = 0;
                let files: Vec<PathBuf> = entries.iter().filter(|e| !e.is_dir).take(20).map(|e| e.path.clone()).collect();
                if !files.is_empty() {
                    std::thread::spawn(move || recent::add(&files));
                }
                for e in entries {
                    if e.is_dir {
                        if first_dir {
                            first_dir = false;
                            self.go(id, Place::Dir(e.path), ctx, true);
                        } else {
                            self.tabs.push(Tab { panes: vec![Pane::new(Place::Dir(e.path))], active: 0 });
                            let t = self.tabs.len() - 1;
                            self.load((t, 0), ctx);
                        }
                    } else if opened < 20 {
                        opened += 1;
                        if let Err(err) = open::open(&e.path) {
                            self.toast(err, true, ctx);
                        }
                    }
                }
            }
            Action::OpenWith(app_id, paths) => {
                if let Some(app) = open::apps().iter().find(|a| a.id == app_id) {
                    let files = paths.clone();
                    std::thread::spawn(move || recent::add(&files));
                    if let Err(e) = open::open_with(app, &paths) {
                        self.toast(e, true, ctx);
                    }
                }
            }
            Action::OpenWithAsk(paths, mime) => self.dialog = Some(Dialog::OpenWith { paths, mime, filter: String::new(), always: false }),
            Action::Run(path) => {
                if let Err(e) = open::run(&path) {
                    self.toast(e, true, ctx);
                }
            }
            Action::NewTab(place) => {
                let mut pane = Pane::new(place);
                pane.look = self.folder_look(&pane.place);
                self.tabs.push(Tab { panes: vec![pane], active: 0 });
                self.tab = self.tabs.len() - 1;
                self.load((self.tab, 0), ctx);
            }
            Action::CloseTab(t) => {
                if self.tabs.len() > 1 && t < self.tabs.len() {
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
            Action::Split => {
                let t = self.tab;
                if self.tabs[t].panes.len() == 1 {
                    let place = self.tabs[t].panes[0].place.clone();
                    self.tabs[t].panes.push(Pane::new(place));
                    self.tabs[t].active = 1;
                    self.load((t, 1), ctx);
                } else {
                    let keep = self.tabs[t].active;
                    let p = self.tabs[t].panes.remove(keep);
                    self.tabs[t].panes = vec![p];
                    self.tabs[t].active = 0;
                    self.rewatch();
                }
            }
            Action::NewWindow => {
                if let Ok(exe) = std::env::current_exe() {
                    let mut c = std::process::Command::new(exe);
                    let id = self.active();
                    if let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) {
                        c.arg(d);
                    }
                    let _ = util::spawn_detached(&mut c);
                }
            }
            Action::Copy(paths, cut) => {
                if !paths.is_empty() {
                    let n = paths.len();
                    self.sh.clip.set(paths, cut);
                    self.toast(format!("{} {n} {}", if cut { "Cut" } else { "Copied" }, if n == 1 { "thing" } else { "things" }), false, ctx);
                }
            }
            Action::Paste(dest) => {
                let (paths, cut) = self.sh.clip.get();
                if paths.is_empty() {
                    return;
                }
                if cut {
                    self.sh.clip.clear();
                }
                self.perform(Action::Transfer { sources: paths, dest, moving: cut }, ctx);
            }
            Action::Transfer { sources, dest, moving } => {
                let sources: Vec<PathBuf> = sources.into_iter().filter(|s| !(moving && s.parent() == Some(dest.as_path())) && *s != dest).collect();
                if sources.is_empty() {
                    return;
                }
                let names = ops::conflicts(&sources, &dest);
                if names.is_empty() {
                    self.transfer(sources, dest, moving, Conflict::KeepBoth, ctx);
                } else {
                    self.dialog = Some(Dialog::Conflict { sources, dest, moving, names });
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
                    self.dialog = Some(Dialog::Delete(paths));
                }
            }
            Action::Restore(entries) => {
                let items: Vec<(PathBuf, PathBuf, PathBuf)> = entries.into_iter().filter_map(|e| Some((e.path, e.info?, e.origin?))).collect();
                if !items.is_empty() {
                    let j = ops::restore(ctx, items);
                    self.job(j);
                }
            }
            Action::PurgeAsk(entries) => {
                if !entries.is_empty() {
                    self.dialog = Some(Dialog::Purge(entries));
                }
            }
            Action::EmptyTrashAsk => self.dialog = Some(Dialog::EmptyTrash),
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
                let made = if folder { ops::new_folder(&d, "New folder") } else { ops::new_file(&d, "New file.txt") };
                match made {
                    Ok(p) => {
                        self.did(Undo::Made(vec![p.clone()]));
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if let Some(pn) = self.pane(id) {
                            pn.select_after = vec![p.clone()];
                            // (named right away: the new thing opens ready to be typed over)
                            pn.rename = Some(Rename { path: p, text: name, fresh: true });
                        }
                        self.load(id, ctx);
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
            }
            Action::Convert(paths, target, dest) => {
                let j = convert::start(ctx, paths, target, self.sh.settings.quality, dest);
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
                self.job(j);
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
                    return;
                }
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
                // (nothing of ours may stay inside a drive being let go)
                let at = self.sh.drives.iter().find(|d| d.device == device).and_then(|d| d.mount.clone());
                if let Some(at) = &at {
                    for t in 0..self.tabs.len() {
                        for p in 0..self.tabs[t].panes.len() {
                            if self.tabs[t].panes[p].place.dir().is_some_and(|d| d.starts_with(at)) {
                                self.go((t, p), Place::Dir(util::home()), ctx, true);
                            }
                        }
                    }
                    self.rewatch();
                }
                if self.sh.drive_busy.is_some() {
                    return;
                }
                self.sh.drive_busy = Some(device.clone());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(DriveDone::Unmounted(places::unmount(&device)));
                    ctx2.request_repaint();
                });
                self.drive_rx = Some(rx);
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
                std::thread::spawn(move || {
                    s2.store(ops::total_size(&paths, &st2), Ordering::Relaxed);
                    d2.store(true, Ordering::Relaxed);
                    ctx2.request_repaint();
                });
                self.dialog = Some(Dialog::Properties(Props { entries, size, done, stop, tab: 0, tags: None, picking: None }));
            }
            Action::CopyText(t) => ctx.copy_text(t),
            Action::Undo => {
                if let Some(u) = self.sh.undo.pop() {
                    let j = ops::undo(ctx, u);
                    // (taking something back: what it did goes to Redo)
                    self.handled.insert(j.id | (1 << 63));
                    self.job(j);
                }
            }
            Action::Redo => {
                if let Some(u) = self.sh.redo.pop() {
                    let j = ops::undo(ctx, u);
                    self.handled.insert(j.id | (1 << 62));
                    self.job(j);
                }
            }
            Action::MakeLinks(sources, dest) => match ops::make_links(&sources, &dest) {
                Ok(made) if !made.is_empty() => {
                    let n = made.len();
                    self.did(Undo::Made(made.clone()));
                    for t in &mut self.tabs {
                        for p in &mut t.panes {
                            if p.place.dir() == Some(dest.as_path()) {
                                p.select_after = made.clone();
                            }
                        }
                    }
                    self.toast(if n == 1 { "Made a link".to_string() } else { format!("Made {n} links") }, false, ctx);
                    if let Some(t) = &mut self.sh.toast {
                        t.undo = true;
                    }
                    self.reload_all(ctx);
                }
                Ok(_) => {}
                Err(e) => self.toast(e, true, ctx),
            },
            Action::FromTemplate(id, template) => {
                let Some(Place::Dir(d)) = self.pane(id).map(|p| p.place.clone()) else { return };
                match ops::from_template(&template, &d) {
                    Ok(p) => {
                        self.did(Undo::Made(vec![p.clone()]));
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if let Some(pn) = self.pane(id) {
                            pn.select_after = vec![p.clone()];
                            pn.rename = Some(Rename { path: p, text: name, fresh: true });
                        }
                        self.load(id, ctx);
                    }
                    Err(e) => self.toast(e, true, ctx),
                }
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
                self.toast(if n == 0 { "Nothing here matches".to_string() } else { format!("{n} selected") }, false, ctx);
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
                if let Err(e) = util::spawn_detached(&mut c) {
                    self.toast(format!("Couldn't start the mail app: {e}"), true, ctx);
                }
            }
            Action::SendBluetooth(paths) => {
                let tool = ["blueman-sendto", "bluetooth-sendto"].into_iter().find(|t| util::has(t));
                match tool {
                    Some(t) => {
                        if let Err(e) = util::spawn_detached(std::process::Command::new(t).args(&paths)) {
                            self.toast(format!("Couldn't start {t}: {e}"), true, ctx);
                        }
                    }
                    None => self.toast("Sending by Bluetooth needs Blueman or GNOME Bluetooth", true, ctx),
                }
            }
            Action::Custom(i, paths, here) => {
                if let Some(c) = self.sh.customs.get(i).cloned() {
                    if let Err(e) = c.run(&paths, &here) {
                        self.toast(e, true, ctx);
                    }
                }
            }
            Action::SetRights(paths, files, dirs, keep_run) => {
                let j = ops::set_rights(ctx, paths, files, dirs, keep_run);
                self.job(j);
            }
            Action::WriteTags(path, values) => {
                let j = ops::spawn("Changing the tags", ctx, move |_| crate::tags::write(&path, &values));
                self.job(j);
            }
            Action::Git(root, cmd) => {
                let j = git::start(ctx, root, cmd);
                self.job(j);
            }
            Action::GitCommitAsk(root) => self.dialog = Some(Dialog::GitCommit { root, message: String::new(), all: true }),
            Action::GitRestoreAsk(root, paths) => self.dialog = Some(Dialog::GitRestore { root, paths }),
            Action::GitTerminal(root, args) => {
                if let Err(e) = git::in_terminal(&root, &args) {
                    self.toast(e, true, ctx);
                }
            }
            Action::ShareAsk(path) => {
                let have = self.sh.shares.iter().find(|s| s.path == path).cloned();
                let shared = have.is_some();
                let share = have.unwrap_or_else(|| share::Share { name: share::clean_name(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), path, comment: String::new(), writable: false, guests: false });
                self.dialog = Some(Dialog::Share { share, shared, error: None });
            }
            Action::Share(sh) => match share::add(&sh) {
                Ok(()) => {
                    self.sh.shares = share::list();
                    self.dialog = None;
                    self.toast(format!("“{}” is shared", sh.name), false, ctx);
                }
                Err(e) => {
                    if let Some(Dialog::Share { error, .. }) = &mut self.dialog {
                        *error = Some(e);
                    } else {
                        self.toast(e, true, ctx);
                    }
                }
            },
            Action::Unshare(name) => match share::remove(&name) {
                Ok(()) => {
                    self.sh.shares = share::list();
                    self.dialog = None;
                    self.toast(format!("“{name}” isn't shared any more"), false, ctx);
                }
                Err(e) => self.toast(e, true, ctx),
            },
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
                    self.toast("Opening as administrator needs pkexec (polkit)", true, ctx);
                    return;
                }
                let Ok(exe) = std::env::current_exe() else { return };
                let mut c = std::process::Command::new("pkexec");
                c.arg("env");
                // (the window shows on this desktop: its display and runtime folder go along)
                for k in ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XAUTHORITY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "XCURSOR_THEME", "XCURSOR_SIZE"] {
                    if let Ok(v) = std::env::var(k) {
                        c.arg(format!("{k}={v}"));
                    }
                }
                c.arg(exe).arg(&dir);
                if let Err(e) = util::spawn_detached(&mut c) {
                    self.toast(format!("Couldn't ask for the password: {e}"), true, ctx);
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
            Action::Save => self.sh.settings.save(),
            Action::About => self.dialog = Some(Dialog::About),
            Action::Settings => {
                if self.sh.udisks.is_none() {
                    self.sh.udisks = Some(crate::udisks::available());
                }
                if self.sh.udisks == Some(true) {
                    self.sh.pickable = crate::udisks::pickable();
                }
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
                    self.toast(format!("{} {}", if on { "Starred" } else { "Unstarred" }, if n == 1 { paths[0].file_name().map(|x| format!("“{}”", x.to_string_lossy())).unwrap_or_default() } else { format!("{n} things") }), false, ctx);
                    self.reload_places(Place::Starred, ctx);
                }
                Err(e) => self.toast(e, true, ctx),
            },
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
                self.dialog = Some(Dialog::RenameMany(RenameMany { id, paths, names, rule }));
            }
            Action::RenameManyDone(id, paths, names) => match rename::apply(&paths, &names) {
                Ok(done) => {
                    if !done.is_empty() {
                        let moved: Vec<(PathBuf, PathBuf)> = done.iter().map(|(now, was)| (was.clone(), now.clone())).collect();
                        self.moved(&moved);
                        let n = done.len();
                        if let Some(p) = self.pane(id) {
                            p.select_after = done.iter().map(|d| d.0.clone()).collect();
                        }
                        self.did(Undo::Renamed(done));
                        self.toast(format!("Renamed {n} thing{}", if n == 1 { "" } else { "s" }), false, ctx);
                        if let Some(t) = &mut self.sh.toast {
                            t.undo = true;
                        }
                    }
                    self.reload_all(ctx);
                }
                Err(e) => {
                    self.toast(e, true, ctx);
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
                    self.preview = Some(Preview::new(e, now, ctx));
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
                self.dialog = Some(Dialog::Connect(Connect { url, password: String::new(), keep: true, error: None, busy: false, fresh: true }));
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
                if let Some(Dialog::Connect(c)) = &mut self.dialog {
                    c.busy = true;
                    c.error = None;
                }
                self.sh.net_busy = Some(addr.url());
                let (tx, rx) = channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let r = net::connect(&addr, &password);
                    let _ = tx.send(NetDone::Connected { url: addr.url(), keep, r });
                    ctx2.request_repaint();
                });
                self.net_rx = Some(rx);
            }
            Action::Disconnect(url) => {
                let Ok(addr) = net::Addr::parse(&url) else { return };
                if self.sh.net_busy.is_some() {
                    return;
                }
                // (nothing of ours may stay inside it)
                if let Some(at) = self.sh.servers.iter().find(|s| s.url == url).and_then(|s| s.mount.clone()) {
                    for t in 0..self.tabs.len() {
                        for p in 0..self.tabs[t].panes.len() {
                            if self.tabs[t].panes[p].place.dir().is_some_and(|d| d.starts_with(&at)) {
                                self.go((t, p), Place::Dir(util::home()), ctx, true);
                            }
                        }
                    }
                    self.rewatch();
                }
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

    /// the panes showing one of the lists (Recent, Starred) read again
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
        let t = theme::load(self.sh.settings.colours);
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
            self.retheme(ctx);
        }
        util::DATE_STYLE.store(self.sh.settings.date_style, Ordering::Relaxed);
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
        // (the tabs, kept as they change, to come back next time)
        if self.sh.settings.restore_tabs {
            let now: Vec<String> = self.tabs.iter().map(|t| match &t.panes[t.active].place {
                Place::Dir(d) => d.to_string_lossy().into_owned(),
                Place::Trash => "trash:".into(),
                Place::Recent => "recent:".into(),
                Place::Starred => "starred:".into(),
            }).chain(std::iter::once(self.tab.to_string())).collect();
            if now != self.tabs_kept {
                marks::save_tabs(&now[..now.len() - 1], self.tab);
                self.tabs_kept = now;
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
                                let found: Vec<PathBuf> = want.into_iter().filter(|w| p.index_of(w).is_some()).collect();
                                if let Some(first) = found.first() {
                                    p.reveal = p.index_of(first);
                                    p.cursor = p.reveal;
                                    p.anchor = p.reveal;
                                    p.selected = found.into_iter().collect();
                                    if std::mem::take(&mut p.props_after) {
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
            self.sh.tree.forget(&changed);
            let mut todo = Vec::new();
            for (ti, t) in self.tabs.iter_mut().enumerate() {
                for (pi, p) in t.panes.iter_mut().enumerate() {
                    if p.watched() == changed {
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
        if let Some(pv) = &mut self.preview {
            pv.poll(ctx);
        }
        // a server connected (go there) or let go
        if let Some(rx) = &self.net_rx {
            if let Ok(done) = rx.try_recv() {
                self.net_rx = None;
                self.sh.net_busy = None;
                self.drives_at = -100.0;
                match done {
                    NetDone::Connected { url, keep, r: Ok(at) } => {
                        if keep {
                            let _ = net::keep(&url, true);
                        }
                        if !self.connected.contains(&url) {
                            self.connected.push(url);
                        }
                        if matches!(self.dialog, Some(Dialog::Connect(_))) {
                            self.dialog = None;
                        }
                        let id = self.active();
                        self.go(id, Place::Dir(at), ctx, true);
                    }
                    NetDone::Connected { r: Err(e), .. } => match &mut self.dialog {
                        Some(Dialog::Connect(c)) => {
                            c.busy = false;
                            c.error = Some(e);
                        }
                        _ => self.toast(e, true, ctx),
                    },
                    NetDone::Disconnected(Ok(())) => self.toast("Disconnected", false, ctx),
                    NetDone::Disconnected(Err(e)) => self.toast(e, true, ctx),
                }
            }
        }
        if let Some(rx) = &self.servers_rx {
            if let Ok(v) = rx.try_recv() {
                self.sh.servers = v;
                self.servers_rx = None;
            }
        }
        // jobs that ended
        let ended: Vec<JobRef> = self.sh.jobs.iter().filter(|j| j.finished.load(Ordering::SeqCst)).cloned().collect();
        if !ended.is_empty() {
            self.sh.jobs.retain(|j| !j.finished.load(Ordering::SeqCst));
            for j in ended {
                let made = j.made.lock().unwrap().clone();
                let undoing = self.handled.remove(&(j.id | (1 << 63)));
                let redoing = self.handled.remove(&(j.id | (1 << 62)));
                let mut can_undo = false;
                let u = j.undo.lock().unwrap().take();
                if let Some(u) = u {
                    // (a starred or marked thing moved: its star and marks go with it)
                    if let Undo::Moved(pairs) | Undo::Renamed(pairs) = &u {
                        self.moved(&pairs.iter().map(|(now, was)| (was.clone(), now.clone())).collect::<Vec<_>>());
                    }
                    if undoing {
                        // (what an undo did can be done again)
                        self.sh.redo.push(u);
                    } else {
                        self.sh.undo.push(u);
                        if self.sh.undo.len() > 30 {
                            self.sh.undo.remove(0);
                        }
                        if !redoing {
                            self.sh.redo.clear();
                        }
                        can_undo = true;
                    }
                }
                let id = self.active();
                if let Some(p) = self.pane(id) {
                    if !made.is_empty() && made.iter().any(|m| m.parent() == p.place.dir()) {
                        p.select_after = made;
                    }
                }
                let err = j.error.lock().unwrap().clone();
                match err {
                    Some(e) => self.toast(e, true, ctx),
                    None if j.stopped() => self.toast(format!("Stopped: {}", j.title), false, ctx),
                    None => {
                        self.toast(done_text(&j.title), false, ctx);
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
            if let Ok(done) = rx.try_recv() {
                self.drive_rx = None;
                self.sh.drive_busy = None;
                self.drives_at = -100.0;
                match done {
                    DriveDone::Mounted(Ok(at)) => {
                        let id = self.active();
                        self.go(id, Place::Dir(at), ctx, true);
                    }
                    DriveDone::Unmounted(Ok(())) => self.toast("The drive can be taken out", false, ctx),
                    DriveDone::Mounted(Err(e)) | DriveDone::Unmounted(Err(e)) => {
                        if e != "Cancelled" {
                            self.toast(e, true, ctx);
                        }
                    }
                }
            }
        }
        // the drives, looked at again every few seconds while the side bar shows them
        if let Some(rx) = &self.drives_rx {
            if let Ok((d, p)) = rx.try_recv() {
                self.sh.drives = d;
                if let Some(p) = p {
                    self.sh.pickable = p;
                }
                self.drives_rx = None;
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
        let title = format!("{} — Strata", self.tabs[self.tab].panes[self.tabs[self.tab].active].place.title());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        // (a second for the theme and drives; faster while something is being worked on)
        ctx.request_repaint_after(std::time::Duration::from_millis(if self.sh.jobs.is_empty() { 1000 } else { 100 }));
    }

    /// the filters that look in the folders inside: started a moment after the typing stops,
    /// stopped when the filter is cleared; what they find shown as it comes
    fn searches(&mut self, ctx: &egui::Context, now: f64) {
        let s = self.sh.settings.clone();
        let mut reload = Vec::new();
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            for (pi, p) in t.panes.iter_mut().enumerate() {
                let deep = s.deep_search && p.place.dir().is_some() && !p.filter.trim().is_empty();
                if !deep {
                    if p.end_search() {
                        reload.push((ti, pi));
                    }
                    continue;
                }
                if p.search_due.is_none() && p.search.as_ref().is_none_or(|x| x.query != p.filter) {
                    p.search_due = Some(now + 0.22);
                }
                if let Some(due) = p.search_due {
                    if now >= due {
                        p.search_due = None;
                        let root = p.place.dir().map(Path::to_path_buf).unwrap_or_default();
                        let fresh_entries = p.search.is_none();
                        p.search = Some(Search::start(root, p.filter.clone(), s.hidden, ctx));
                        if fresh_entries {
                            p.to_top = true;
                        }
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
                    }
                }
                let Some(sr) = p.search.as_mut() else { continue };
                let got = sr.take();
                if got.is_empty() && !(sr.fresh && sr.done) {
                    continue;
                }
                if sr.fresh {
                    sr.fresh = false;
                    p.entries = got;
                } else {
                    p.entries.extend(got);
                }
                let have: HashSet<PathBuf> = p.entries.iter().map(|e| e.path.clone()).collect();
                p.selected.retain(|x| have.contains(x));
                p.refilter(&s);
            }
        }
        for id in reload {
            self.load(id, ctx);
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
                if i.consume_key(*m, *k) {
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
            Some("link") if !trash && !sel.is_empty() => {
                if let Some(d) = dir.clone().or_else(|| sel[0].path.parent().map(Path::to_path_buf)) {
                    self.perform(Action::MakeLinks(paths(&sel), d), ctx);
                }
            }
            Some("copy_path") => {
                let text: Vec<String> = if sel.is_empty() { dir.iter().map(|d| d.to_string_lossy().into_owned()).collect() } else { sel.iter().map(|e| e.path.to_string_lossy().into_owned()).collect() };
                if !text.is_empty() {
                    let n = text.len();
                    self.perform(Action::CopyText(text.join("\n")), ctx);
                    self.toast(if n == 1 { "Copied its path".to_string() } else { format!("Copied {n} paths") }, false, ctx);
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
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    if let Some(p) = self.pane(id) {
                        if p.filtering || !p.filter.is_empty() {
                            p.filtering = false;
                            p.filter.clear();
                            let s = self.sh.settings.clone();
                            if let Some(p) = self.pane(id) {
                                p.refilter(&s);
                            }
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
        let grid = self.sh.settings.view == View::Icons;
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

    /// the quick look moved on by `step` things (the arrows, its side buttons)
    pub fn look_step(&mut self, id: PaneId, step: i64, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let want = self.preview.as_ref().map(|p| p.entry.path.clone());
        let Some(p) = self.pane(id) else { return };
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
        let e = p.entry(to).clone();
        if let Some(pv) = &mut self.preview {
            pv.load(e, now, ctx);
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
                for m in [Modifiers::NONE, Modifiers::SHIFT] {
                    if i.consume_key(m, key) {
                        extend = m == Modifiers::SHIFT;
                        to = Some(match at {
                            Some(a) => f(a),
                            None => 0,
                        });
                    }
                }
            };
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

    /// Ctrl+C/X/V while a name or path is being typed are the text's, not the files'
    /// files dragged past the window's edge: on into other apps
    pub fn drag_out(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dragout else { return };
        d.pump();
        if self.drag_out_sent {
            // (the other app asks for the files while it's out: frames keep coming to answer)
            if d.active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                ctx.request_repaint();
            }
            return;
        }
        let Some(files) = egui::DragAndDrop::payload::<crate::ui::DragFiles>(ctx) else { return };
        let (pos, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let inside = ctx.input(|i| i.content_rect()).shrink(2.0);
        if down && pos.is_some_and(|p| !inside.contains(p)) && d.start(files.0.clone()) {
            egui::DragAndDrop::clear_payload(ctx);
            self.drag_out_sent = true;
        }
    }

    pub fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // (a drag out over: the button let go, as the compositor kept that release)
        if self.drag_out_sent && !self.dragout.as_ref().is_some_and(|d| d.active()) {
            self.drag_out_sent = false;
            let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
            raw.events.push(egui::Event::PointerGone);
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

    /// a question answered
    pub fn answer(&mut self, ctx: &egui::Context, yes: Option<Conflict>) {
        match self.dialog.take() {
            Some(Dialog::Delete(paths)) => {
                if yes.is_some() {
                    let j = ops::delete(ctx, paths);
                    self.job(j);
                }
            }
            Some(Dialog::Purge(entries)) => {
                if yes.is_some() {
                    let j = ops::purge(ctx, Some(entries.into_iter().filter_map(|e| Some((e.path, e.info?))).collect()));
                    self.job(j);
                }
            }
            Some(Dialog::EmptyTrash) => {
                if yes.is_some() {
                    let j = ops::purge(ctx, None);
                    self.job(j);
                }
            }
            Some(Dialog::Conflict { sources, dest, moving, .. }) => {
                if let Some(policy) = yes {
                    self.transfer(sources, dest, moving, policy, ctx);
                }
            }
            Some(Dialog::Properties(p)) => p.stop.store(true, Ordering::Relaxed),
            Some(Dialog::Import { from, to, .. }) => {
                if yes.is_some() {
                    if let Err(e) = std::fs::create_dir_all(&to) {
                        self.toast(format!("Couldn't make {}: {e}", util::tilde(&to)), true, ctx);
                        return;
                    }
                    let sources: Vec<PathBuf> = std::fs::read_dir(&from).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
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
                        self.toast(format!("Couldn't run it: {e}"), true, ctx);
                    }
                }
            }
            Some(Dialog::GitRestore { root, paths }) => {
                if yes.is_some() {
                    self.perform(Action::Git(root, git::Cmd::Restore(paths)), ctx);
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

/// how many files are in a folder, all the way down (stops at `most`)
fn count_files(dir: &Path, most: usize) -> usize {
    let mut n = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(e.path()),
                Ok(t) if t.is_file() => n += 1,
                _ => {}
            }
            if n >= most {
                return n;
            }
        }
    }
    n
}
