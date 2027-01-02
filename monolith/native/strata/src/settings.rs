//! What Strata remembers between runs: ~/.config/strata/settings.json.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::dir::SortBy;
use crate::theme::Colours;
use crate::util;
use crate::i18n::{tr, trf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Icons,
    List,
    /// small icons, the names in columns
    Compact,
}

impl View {
    pub fn key(self) -> &'static str {
        match self {
            View::Icons => "icons",
            View::List => "list",
            View::Compact => "compact",
        }
    }
    pub fn from_key(k: &str) -> View {
        match k {
            "list" => View::List,
            "compact" => View::Compact,
            _ => View::Icons,
        }
    }
}

/// how a folder is shown: the default (Settings), or a folder's own (`per_folder`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub view: View,
    pub zoom: f32,
    pub sort: SortBy,
    pub descending: bool,
}

impl Look {
    pub fn of(s: &Settings) -> Look {
        Look { view: s.view, zoom: s.zoom, sort: s.sort, descending: s.descending }
    }
    pub fn put(&self, s: &mut Settings) {
        s.view = self.view;
        s.zoom = self.zoom;
        s.sort = self.sort;
        s.descending = self.descending;
    }
}

/// the buttons the top bar can have, in their order (the path and the menu are always there)
pub const TOOLS: [(&str, &str); 11] = [
    ("back", words!("Back")),
    ("forward", words!("Forward")),
    ("up", words!("Up a folder")),
    ("home", words!("Home")),
    ("reload", words!("Refresh")),
    ("search", words!("Search")),
    ("newfolder", words!("New folder")),
    ("newtab", words!("New tab")),
    ("terminal", words!("Terminal here")),
    ("view", words!("Icons or a list")),
    ("split", words!("Two folders side by side")),
];
pub const TOOLS_SHOWN: [&str; 7] = ["back", "forward", "up", "reload", "search", "view", "split"];
/// what it had before Refresh was shown from the start (8.2.0): buttons kept like this get Refresh once
const TOOLS_BEFORE: [&str; 6] = ["back", "forward", "up", "search", "view", "split"];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: View,
    /// the icons' size in the icon view (the list's rows follow it)
    pub zoom: f32,
    pub hidden: bool,
    pub sort: SortBy,
    pub descending: bool,
    pub folders_first: bool,
    pub previews: bool,
    pub colours: Colours,
    /// the corners: Monolith's Roundness where the shell is (false: Strata's own, below)
    pub round_follow: bool,
    /// Strata's own Roundness (0 square, theme::ROUND_MAX fully round): what counts without the shell
    pub roundness: f32,
    pub sidebar: f32,
    pub sidebar_shown: bool,
    pub info: bool,
    /// 0 smaller files, 1 balanced, 2 best quality
    pub quality: u8,
    /// Compress, as it was last asked for
    pub smaller: crate::smaller::Want,
    /// converting what is inside a folder: the other files come along
    pub rest: bool,
    pub single_click: bool,
    /// drives mounted by themselves when plugged in (`strata --automount`, udisks.rs)
    pub automount: bool,
    /// …and the computer's other drives at login
    pub automount_internal: bool,
    /// …and a window for each drive plugged in
    pub automount_open: bool,
    /// only the drives picked are mounted by themselves (their file system's id → its name, kept
    /// to show one that isn't plugged in)
    pub automount_pick: bool,
    pub automount_only: BTreeMap<String, String>,
    /// Ctrl+F looks in the folders inside too
    pub deep_search: bool,
    /// an archive opens like a folder (else in the app set for it)
    pub archives_as_folders: bool,
    /// the right-click menu's compress and extract rows in the accent colour (#148)
    pub pack_colour: bool,
    /// the list says how much each folder holds (added up all the way down)
    pub folder_sizes: bool,
    /// the side bar shows the folders as a tree, not the places
    pub side_tree: bool,
    /// each folder remembers how it is shown (view, size, sort)
    pub per_folder: bool,
    /// the tabs open at the last close come back
    pub restore_tabs: bool,
    /// the top bar's buttons that are shown
    pub tools: Vec<String>,
    /// what the status bar says about the selection
    pub status_size: bool,
    pub status_bytes: bool,
    pub status_type: bool,
    pub status_date: bool,
    /// the open folder's whole size in the status bar, all the way down (monolith #130)
    pub status_folder: bool,
    /// 0 "Today 14:02", 1 2026-12-11 14:02, 2 11 December 2026 14:02, 3 the system's own
    pub date_style: u8,
    /// icons in the theme's colour: 0 none, 1 folders, 2 every icon
    pub icon_tint: u8,
    /// the side bar's icons: the icon set's, or a style of our own (#73)
    pub side_icons: crate::side_icons::Style,
    /// an X at the far right of the top bar that closes the window (#75)
    pub close_button: bool,
    /// a camera or phone plugged in: its photos, offered to be copied into Pictures
    pub autorun_photos: bool,
    /// a video DVD or Blu-ray: played
    pub autorun_video: bool,
    /// a drive with a program of its own to run (autorun.sh): asked about
    pub autorun_program: bool,
    /// the quick look: checks behind see-through pictures; the zoom kept going from one to the next
    pub look_checker: bool,
    pub look_keep_zoom: bool,
    /// the progress window: how the speed went along the way shown too (More details)
    pub job_details: bool,
    /// the keys changed from what they are at first: a command's name, its keys ("Ctrl+Shift+Z",
    /// several with ", ", none: "")
    pub keys: BTreeMap<String, String>,
    /// while a folder's own look is in use, what is saved as the default (see app.rs)
    pub saved_look: Option<Look>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { view: View::Icons, zoom: 64.0, hidden: false, sort: SortBy::Name, descending: false, folders_first: true, previews: true, colours: Colours::Auto, round_follow: true, roundness: crate::theme::ROUND_OWN, sidebar: 190.0, sidebar_shown: true, info: false, quality: 1, smaller: Default::default(), rest: true, single_click: false, automount: false, automount_internal: false, automount_open: false, automount_pick: false, automount_only: BTreeMap::new(), deep_search: true, archives_as_folders: true, pack_colour: false, folder_sizes: true, side_tree: false, per_folder: false, restore_tabs: false, tools: TOOLS_SHOWN.iter().map(|s| s.to_string()).collect(), status_size: true, status_bytes: false, status_type: true, status_date: false, status_folder: false, date_style: 0, icon_tint: 2, side_icons: crate::side_icons::Style::Set, close_button: false, autorun_photos: true, autorun_video: false, autorun_program: true, look_checker: false, look_keep_zoom: false, job_details: false, keys: BTreeMap::new(), saved_look: None }
    }
}

fn file() -> std::path::PathBuf {
    util::config_dir().join("strata/settings.json")
}

/// the settings as this window last read or wrote them: a save writes only what this window
/// changed since, over what is in the file now, so another window's changes stay (#208); nothing
/// changed, nothing written (#210)
static KNOWN: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
/// a save that failed, to be told once
static FAILED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// why the last save failed (taken, so it is said once)
pub fn save_failed() -> Option<String> {
    FAILED.lock().ok()?.take()
}

impl Settings {
    /// the corners as Settings has them (theme.rs)
    pub fn corners(&self) -> crate::theme::Corners {
        crate::theme::Corners { follow: self.round_follow, own: self.roundness }
    }

    pub fn load() -> Settings {
        let j = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let s = j.as_ref().map_or_else(Settings::default, Settings::from_json);
        if let Ok(mut k) = KNOWN.lock() {
            *k = Some(s.known_from(j.as_ref()));
        }
        s
    }

    /// what the file is known to hold. Its buttons are from before Refresh: they count as changed, so the
    /// next save writes them with their mark, and Refresh turned off later stays off
    fn known_from(&self, j: Option<&Value>) -> Value {
        let mut known = self.to_json();
        if let (Some(o), true) = (known.as_object_mut(), j.is_some_and(|j| j["toolsRefresh"].is_null())) {
            o.remove("tools");
            o.remove("toolsRefresh");
        }
        known
    }

    /// the file read, without counting as what this window knows (the drive watcher reads it again and again)
    pub fn read() -> Settings {
        std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map_or_else(Settings::default, |j| Settings::from_json(&j))
    }

    fn from_json(j: &Value) -> Settings {
        let d = Settings::default();
        let b = |k: &str, def: bool| j[k].as_bool().unwrap_or(def);
        Settings {
            view: View::from_key(j["view"].as_str().unwrap_or("icons")),
            zoom: (j["zoom"].as_f64().unwrap_or(d.zoom as f64) as f32).clamp(32.0, 256.0),
            hidden: b("hidden", d.hidden),
            sort: SortBy::from_key(j["sort"].as_str().unwrap_or("name")),
            descending: b("descending", d.descending),
            folders_first: b("foldersFirst", d.folders_first),
            previews: b("previews", d.previews),
            colours: Colours::from_key(j["colours"].as_str().unwrap_or("auto")),
            round_follow: b("roundFollow", d.round_follow),
            roundness: (j["roundness"].as_f64().unwrap_or(d.roundness as f64) as f32).clamp(0.0, crate::theme::ROUND_MAX),
            sidebar: (j["sidebar"].as_f64().unwrap_or(d.sidebar as f64) as f32).clamp(120.0, 420.0),
            sidebar_shown: b("sidebarShown", d.sidebar_shown),
            info: b("info", d.info),
            quality: j["quality"].as_u64().unwrap_or(1).min(2) as u8,
            smaller: crate::smaller::Want::read(&j["smaller"]),
            rest: b("rest", d.rest),
            single_click: b("singleClick", d.single_click),
            automount: b("automount", d.automount),
            automount_internal: b("automountInternal", d.automount_internal),
            automount_open: b("automountOpen", d.automount_open),
            automount_pick: b("automountPick", d.automount_pick),
            automount_only: j["automountOnly"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            deep_search: b("deepSearch", d.deep_search),
            archives_as_folders: b("archivesAsFolders", d.archives_as_folders),
            pack_colour: b("packColour", d.pack_colour),
            folder_sizes: b("folderSizes", d.folder_sizes),
            side_tree: b("sideTree", d.side_tree),
            per_folder: b("perFolder", d.per_folder),
            restore_tabs: b("restoreTabs", d.restore_tabs),
            tools: j["tools"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).filter(|v: &Vec<String>| !(j["toolsRefresh"].is_null() && *v == TOOLS_BEFORE)).unwrap_or(d.tools),
            status_size: b("statusSize", d.status_size),
            status_bytes: b("statusBytes", d.status_bytes),
            status_type: b("statusType", d.status_type),
            status_date: b("statusDate", d.status_date),
            status_folder: b("statusFolder", d.status_folder),
            date_style: j["dateStyle"].as_u64().unwrap_or(0).min(3) as u8,
            icon_tint: j["iconTint"].as_u64().unwrap_or(2).min(2) as u8,
            side_icons: crate::side_icons::Style::from_key(j["sideIcons"].as_str().unwrap_or("")),
            close_button: b("closeButton", d.close_button),
            autorun_photos: b("autorunPhotos", d.autorun_photos),
            autorun_video: b("autorunVideo", d.autorun_video),
            autorun_program: b("autorunProgram", d.autorun_program),
            look_checker: b("lookChecker", d.look_checker),
            look_keep_zoom: b("lookKeepZoom", d.look_keep_zoom),
            job_details: b("jobDetails", d.job_details),
            keys: j["keys"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            saved_look: None,
        }
    }

    pub fn save(&self) {
        // (tests and offscreen screenshots change settings without keeping them)
        if cfg!(test) {
            return;
        }
        if let Err(e) = self.write() {
            if let Ok(mut f) = FAILED.lock() {
                *f = Some(e);
            }
        }
    }

    fn write(&self) -> Result<(), String> {
        let ours = self.to_json();
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known.as_ref() == Some(&ours) {
            return Ok(());
        }
        // (what is in the file now, with what this window changed put over it)
        // (a link: the file it stands for, the link stays)
        let f = std::fs::canonicalize(file()).unwrap_or_else(|_| file());
        let mut out = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object).unwrap_or_else(|| ours.clone());
        if let (Some(o), Some(mine)) = (out.as_object_mut(), ours.as_object()) {
            for (k, v) in mine {
                if known.as_ref().is_none_or(|kn| kn.get(k) != Some(v)) {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
        // (written beside it, then put in its place: a failed write leaves the old one whole (#209))
        let d = f.parent().ok_or(tr("No folder"))?;
        std::fs::create_dir_all(d).map_err(|e| trf("Couldn't keep the settings: {}", &[&e]))?;
        let tmp = f.with_extension(format!("json.strata-{}", std::process::id()));
        std::fs::write(&tmp, serde_json::to_string_pretty(&out).unwrap_or_default() + "\n").and_then(|_| std::fs::rename(&tmp, &f)).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            trf("Couldn't keep the settings: {}", &[&e])
        })?;
        *known = Some(ours);
        Ok(())
    }

    fn to_json(&self) -> Value {
        // (a folder's own look on show: the default is what is kept)
        let look = self.saved_look.unwrap_or(Look::of(self));
        json!({
            "view": look.view.key(),
            "zoom": look.zoom,
            "hidden": self.hidden,
            "sort": look.sort.key(),
            "descending": look.descending,
            "foldersFirst": self.folders_first,
            "previews": self.previews,
            "colours": self.colours.key(),
            "roundFollow": self.round_follow,
            "roundness": self.roundness,
            "sidebar": self.sidebar,
            "sidebarShown": self.sidebar_shown,
            "info": self.info,
            "quality": self.quality,
            "smaller": self.smaller.json(),
            "rest": self.rest,
            "singleClick": self.single_click,
            "automount": self.automount,
            "automountInternal": self.automount_internal,
            "automountOpen": self.automount_open,
            "automountPick": self.automount_pick,
            "automountOnly": self.automount_only,
            "deepSearch": self.deep_search,
            "archivesAsFolders": self.archives_as_folders,
            "packColour": self.pack_colour,
            "folderSizes": self.folder_sizes,
            "sideTree": self.side_tree,
            "perFolder": self.per_folder,
            "restoreTabs": self.restore_tabs,
            "tools": self.tools,
            "toolsRefresh": true,
            "statusSize": self.status_size,
            "statusBytes": self.status_bytes,
            "statusType": self.status_type,
            "statusDate": self.status_date,
            "statusFolder": self.status_folder,
            "dateStyle": self.date_style,
            "iconTint": self.icon_tint,
            "sideIcons": self.side_icons.key(),
            "closeButton": self.close_button,
            "autorunPhotos": self.autorun_photos,
            "autorunVideo": self.autorun_video,
            "autorunProgram": self.autorun_program,
            "lookChecker": self.look_checker,
            "lookKeepZoom": self.look_keep_zoom,
            "jobDetails": self.job_details,
            "keys": self.keys,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pack_colour_is_kept() {
        let mut s = Settings::default();
        assert!(!s.pack_colour, "off as it comes");
        assert!(!Settings::from_json(&s.to_json()).pack_colour);
        s.pack_colour = true;
        assert!(Settings::from_json(&s.to_json()).pack_colour, "written and read again");
    }

    /// Refresh comes once to buttons left as they were, never to ones chosen, and stays off once turned off
    #[test]
    fn refresh_comes_once_to_buttons_left_as_they_were() {
        let has = |s: &Settings| s.tools.iter().any(|t| t == "reload");
        assert!(has(&Settings::from_json(&json!({}))));
        let old = json!({ "tools": TOOLS_BEFORE });
        let mut s = Settings::from_json(&old);
        assert_eq!(s.tools, TOOLS_SHOWN);
        // (the next save writes the buttons and their mark together)
        let known = s.known_from(Some(&old));
        assert!(known.get("tools").is_none() && known.get("toolsRefresh").is_none() && known.get("view").is_some());
        s.tools.retain(|t| t != "reload");
        let kept = s.to_json();
        assert!(!has(&Settings::from_json(&kept)), "turned off: it came back");
        assert_eq!(s.known_from(Some(&kept)), kept);
        let own = json!({ "tools": ["back", "search"] });
        assert_eq!(Settings::from_json(&own).tools, ["back", "search"]);
    }

    /// the side bar's icon style (#73) and the X (#75): off at first, kept once chosen
    #[test]
    fn the_icon_style_and_the_close_button_are_kept() {
        let mut s = Settings::from_json(&json!({}));
        assert!(!s.close_button && s.side_icons == crate::side_icons::Style::Set);
        s.close_button = true;
        s.side_icons = crate::side_icons::Style::Lines;
        let back = Settings::from_json(&s.to_json());
        assert!(back.close_button && back.side_icons == crate::side_icons::Style::Lines);
        // (a style from a newer Strata: the usual one)
        assert!(Settings::from_json(&json!({ "sideIcons": "neon" })).side_icons == crate::side_icons::Style::Set);
    }
}
