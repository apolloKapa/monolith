//! Wallpaper Engine's wallpapers in the Live tab (Steam app 431960). The wallpapers you subscribe
//! to on the Steam Workshop are downloaded by Steam into each library's
//! `steamapps/workshop/content/431960/<id>/`, each with a `project.json` saying what it is (a
//! video, a scene, a web page, a program), its title, its file and its preview picture.
//! Wallpaper Engine itself never has to run: only be owned and installed, for Steam to download
//! them. The video ones are listed as they are, where Steam keeps them (nothing copied: some are
//! hundreds of megabytes); unsubscribe in Steam and they leave the list. A wallpaper in use that
//! goes keeps its still picture on the screen.
//!
//! Scenes, web pages and programs are Wallpaper Engine's own formats, not videos: they're counted
//! (the Live tab says how many it can't play) but not listed.
//!
//! Everything here is read again only when a folder's time changes, and nothing that's missing,
//! unreadable or odd is more than skipped.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const APP: &str = "431960";

/// a wallpaper Wallpaper Engine has that plays here
#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub id: String, pub title: String, pub video: PathBuf, pub preview: Option<PathBuf> }

#[derive(Clone, Default, Debug)]
pub struct Found {
    pub items: Vec<Item>,
    /// the ones that aren't videos (scenes, web pages, programs): they can't play here
    pub other: usize,
    /// Wallpaper Engine is installed in some Steam library (Steam downloads its wallpapers then)
    pub installed: bool,
    /// Steam is on this PC at all
    pub steam: bool,
}

fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()) }

/// the places Steam lives: the usual ones, and the Flatpak's
fn steam_roots() -> Vec<PathBuf> {
    let h = home();
    let data = std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| h.join(".local/share"));
    vec![data.join("Steam"), h.join(".local/share/Steam"), h.join(".steam/steam"), h.join(".steam/root"), h.join(".steam/debian-installation"),
        h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"), h.join(".var/app/com.valvesoftware.Steam/data/Steam")]
}

/// the libraries a `libraryfolders.vdf` lists (its `"path"` lines; Steam's escapes undone)
pub fn vdf_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix("\"path\"") else { continue };
        let rest = rest.trim();
        let Some(inner) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) else { continue };
        let p = inner.replace("\\\\", "\\");
        if !p.is_empty() { out.push(PathBuf::from(p)); }
    }
    out
}

/// every Steam library on this PC (each once, however it's reached)
pub fn libraries() -> (Vec<PathBuf>, bool) { libraries_in(&steam_roots()) }
fn libraries_in(roots: &[PathBuf]) -> (Vec<PathBuf>, bool) {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut steam = false;
    for root in roots.iter().cloned() {
        if !root.join("steamapps").is_dir() { continue; }
        steam = true;
        let mut libs = vec![root.clone()];
        if let Ok(t) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) { libs.extend(vdf_paths(&t)); }
        for l in libs {
            let Ok(c) = l.canonicalize() else { continue };
            if c.join("steamapps").is_dir() && seen.insert(c.clone()) { out.push(c); }
        }
    }
    (out, steam)
}

/// a `project.json` read (a byte order mark and stray commas forgiven); None when it isn't one
fn project(dir: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read(dir.join("project.json")).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).ok().or_else(|| {
        // (hand-edited ones sometimes end a list or an object with a comma)
        let fixed = text.replace(",\n}", "\n}").replace(",\r\n}", "\r\n}").replace(",}", "}").replace(",]", "]");
        serde_json::from_str(&fixed).ok()
    })
}

const VIDEO: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v", "avi"];

/// one wallpaper's folder: Some(Ok) a video that plays here, Some(Err) a wallpaper that doesn't, None not one
pub fn read_item(dir: &Path) -> Option<Result<Item, ()>> {
    let v = project(dir)?;
    let kind = v["type"].as_str().unwrap_or("").to_lowercase();
    let file = v["file"].as_str().unwrap_or("");
    let is_video_file = Path::new(file).extension().is_some_and(|e| VIDEO.contains(&e.to_string_lossy().to_lowercase().as_str()));
    if kind != "video" && !(kind.is_empty() && is_video_file) { return Some(Err(())); }
    // (only a file inside its own folder: never somewhere a project.json points outside it)
    let rel = Path::new(file);
    if file.is_empty() || rel.is_absolute() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !is_video_file { return Some(Err(())); }
    let video = dir.join(rel);
    if !video.is_file() || std::fs::metadata(&video).map(|m| m.len()).unwrap_or(0) < 1024 { return Some(Err(())); }
    let id = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let title = v["title"].as_str().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| id.clone());
    let preview = v["preview"].as_str().filter(|p| !p.is_empty() && !p.contains("..")).map(|p| dir.join(p)).filter(|p| p.is_file());
    Some(Ok(Item { id, title, video, preview }))
}

/// the folders that hold wallpapers in a library: the Workshop's, and Wallpaper Engine's own
/// (the ones it came with, and ones made in its editor)
fn wallpaper_dirs(lib: &Path) -> Vec<PathBuf> {
    vec![lib.join("steamapps/workshop/content").join(APP), lib.join("steamapps/common/wallpaper_engine/projects/myprojects"),
        lib.join("steamapps/common/wallpaper_engine/projects/defaultprojects")]
}

fn mtime(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).ok()?.modified().ok() }

/// what changes when a wallpaper comes or goes: each folder holding them (and each wallpaper's
/// own, as Steam fills it in), and the libraries list
fn stamp(libs: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut s = Vec::new();
    for r in steam_roots() { let f = r.join("steamapps/libraryfolders.vdf"); s.push((f.clone(), mtime(&f))); }
    for lib in libs {
        s.push((lib.join("steamapps/common/wallpaper_engine"), mtime(&lib.join("steamapps/common/wallpaper_engine"))));
        for d in wallpaper_dirs(lib) {
            s.push((d.clone(), mtime(&d)));
            if let Ok(rd) = std::fs::read_dir(&d) { for e in rd.flatten() { s.push((e.path(), mtime(&e.path()))); } }
        }
    }
    s
}

struct Cache { stamp: Vec<(PathBuf, Option<SystemTime>)>, found: Found, titles: HashMap<PathBuf, String> }
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// what Wallpaper Engine has now (read again only when something changed)
pub fn found() -> Found {
    let (libs, steam) = libraries();
    let st = stamp(&libs);
    if let Ok(c) = CACHE.lock() { if let Some(c) = c.as_ref() { if c.stamp == st { return c.found.clone(); } } }
    let f = scan(&libs, steam);
    let titles = f.items.iter().map(|i| (i.video.clone(), i.title.clone())).collect();
    if let Ok(mut c) = CACHE.lock() { *c = Some(Cache { stamp: st, found: f.clone(), titles }); }
    f
}

fn scan(libs: &[PathBuf], steam: bool) -> Found {
    let mut f = Found { steam, ..Default::default() };
    let mut seen = HashSet::new();
    // (installed: Steam's record of it and its folder, in the same library. A folder left behind
    // after it's uninstalled doesn't count; without it, nothing of the Workshop is listed or shown)
    f.installed = libs.iter().any(|lib| lib.join("steamapps/common/wallpaper_engine").is_dir() && lib.join(format!("steamapps/appmanifest_{APP}.acf")).is_file());
    if !f.installed { return f; }
    for lib in libs {
        for d in wallpaper_dirs(lib) {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for dir in dirs {
                match read_item(&dir) {
                    Some(Ok(it)) => { if seen.insert(it.video.clone()) { f.items.push(it); } }
                    Some(Err(())) => f.other += 1,
                    None => {}
                }
            }
        }
    }
    f.items.sort_by_key(|i| i.title.to_lowercase());
    f
}

/// a Wallpaper Engine video's title (None: not one of them)
pub fn title_of(p: &Path) -> Option<String> {
    let c = CACHE.lock().ok()?;
    c.as_ref()?.titles.get(p).cloned()
}

/// the Workshop, showing only the wallpapers that play here (videos), most popular first; in
/// Steam itself when it's there, else in the browser. Without Wallpaper Engine installed: its
/// store page, as it has to be owned and installed for Steam to download them
pub fn open_workshop(installed: bool) {
    let web = if installed { "https://steamcommunity.com/workshop/browse/?appid=431960&requiredtags%5B%5D=Video&browsesort=trend&actualsort=trend&days=-1".to_string() }
        else { "https://store.steampowered.com/app/431960/Wallpaper_Engine/".to_string() };
    std::thread::spawn(move || {
        let steam_handler = std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/steam"]).output().ok()
            .is_some_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty());
        let url = if steam_handler { if installed { format!("steam://openurl/{web}") } else { format!("steam://store/{APP}") } } else { web };
        if let Ok(mut c) = std::process::Command::new("xdg-open").arg(&url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { let _ = c.wait(); }
    });
}

// ── browsing the Workshop (the picker's Workshop view) ──
//
// Steam's public Workshop pages need no account: the browse page gives a page of wallpapers'
// ids in order (its links to each one), and Steam's public details call gives each one's title,
// preview, size, subscribers and tags. Only videos are asked for (the only kind that plays here).
// Getting one is Steam's job: its page opens in Steam, Subscribe there, and once Steam has
// downloaded it, it's put on as the wallpaper by itself.

pub const SORTS: &[(&str, &str)] = &[("trend", "Popular"), ("totaluniquesubscribers", "Most subscribed"), ("mostrecent", "Newest"), ("lastupdated", "Updated"), ("textsearch", "Best match")];
pub const DAYS: &[(i64, &str)] = &[(1, "Today"), (7, "This week"), (30, "This month"), (90, "3 months"), (180, "6 months"), (365, "This year"), (-1, "All time")];
pub const AGES: &[&str] = &["Everyone", "Questionable", "Mature", "Any"];
pub const RESOLUTIONS: &[&str] = &["1280 x 720", "1366 x 768", "1920 x 1080", "2560 x 1440", "3840 x 2160", "Standard Definition", "Ultrawide 2560 x 1080", "Ultrawide 3440 x 1440",
    "Ultrawide Standard Definition", "Dual 3840 x 1080", "Dual 5120 x 1440", "Dual 7680 x 2160", "Dual Standard Definition", "Triple 4096 x 768", "Triple 5760 x 1080", "Triple 7680 x 1440",
    "Triple 11520 x 2160", "Triple Standard Definition", "Portrait 720 x 1280", "Portrait 1080 x 1920", "Portrait 1440 x 2560", "Portrait 2160 x 3840", "Portrait Standard Definition",
    "Other resolution", "Dynamic resolution"];
pub const GENRES: &[&str] = &["Abstract", "Animal", "Anime", "Cartoon", "CGI", "Cyberpunk", "Fantasy", "Game", "Girls", "Guys", "Landscape", "Medieval", "Memes", "MMD", "Music", "Nature",
    "Pixel art", "Relaxing", "Retro", "Sci-Fi", "Sports", "Technology", "Television", "Vehicle", "Unspecified"];
pub const MISC: &[&str] = &["Approved", "Audio responsive", "3D", "Customizable", "HDR", "Media Integration", "Video Texture"];

/// a search of the Workshop: words, order, time range (Popular), age rating, resolution
/// ("" any, "screen" the biggest screen's, else Steam's tag), genres and other tags (all of them must match)
#[derive(Clone, PartialEq, Debug)]
pub struct Search { pub query: String, pub sort: String, pub days: i64, pub age: String, pub res: String, pub genres: Vec<String>, pub misc: Vec<String>, pub screen: String }

impl Search {
    /// as kept in the settings (wallpaper.workshop); anything odd there is the default
    pub fn saved(screen: String) -> Search {
        let v = crate::prefs::load();
        let w = &v["wallpaper"]["workshop"];
        let list = |k: &str, of: &[&str]| -> Vec<String> { w[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).filter(|x| of.contains(x)).map(String::from).collect() };
        Search {
            query: w["query"].as_str().unwrap_or("").chars().take(200).collect(),
            sort: w["sort"].as_str().filter(|x| SORTS.iter().any(|s| s.0 == *x)).unwrap_or("trend").into(),
            days: w["days"].as_i64().filter(|x| DAYS.iter().any(|d| d.0 == *x)).unwrap_or(7),
            age: w["age"].as_str().filter(|x| AGES.contains(x)).unwrap_or("Everyone").into(),
            res: w["res"].as_str().filter(|x| x.is_empty() || *x == "screen" || RESOLUTIONS.contains(x)).unwrap_or("").into(),
            genres: list("genres", GENRES), misc: list("misc", MISC), screen,
        }
    }
    pub fn save(&self) {
        crate::settings::write("wallpaper.workshop", serde_json::json!({ "query": self.query, "sort": self.sort, "days": self.days, "age": self.age, "res": self.res, "genres": self.genres, "misc": self.misc }));
    }
    /// how many filters are on (shown on the Filters button)
    /// (the resolution isn't one of them: it's in the gear's menu)
    pub fn filters_on(&self) -> usize { (self.age != "Everyone") as usize + self.genres.len() + self.misc.len() }
    /// the resolution tag asked for ("screen": the biggest screen's when Steam has one like it)
    fn res_tag(&self) -> Option<String> {
        match self.res.as_str() {
            "" => None,
            "screen" => { let t = self.screen.replace('x', " x "); RESOLUTIONS.contains(&t.as_str()).then_some(t) }
            r => Some(r.to_string()),
        }
    }
}

fn enc(q: &str) -> String { q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

pub const PER_PAGE: u32 = 30;

pub fn browse_url(q: &Search, page: u32) -> String {
    let mut u = format!("https://steamcommunity.com/workshop/browse/?appid={APP}&requiredtags%5B%5D=Video");
    let mut tag = |t: &str| { u.push_str("&requiredtags%5B%5D="); u.push_str(&enc(t)); };
    if q.age != "Any" { tag(&q.age); }
    if let Some(r) = q.res_tag() { tag(&r); }
    // (genres: the ones picked, any of them; the rest kept out. As tags every one had to match,
    // and none picked brought every genre: Anime came up though it wasn't picked)
    for g in q.misc.iter() { tag(g); }
    let mut no = |t: &str| { u.push_str("&excludedtags%5B%5D="); u.push_str(&enc(t)); };
    if !q.genres.is_empty() { for g in GENRES.iter().filter(|g| !q.genres.iter().any(|x| x == *g)) { no(g); } }
    // (Everyone: nothing also rated higher. The rating is a tag uploaders give themselves; the
    // results are looked at again as they come: read_details)
    for t in too_old_for(&q.age) { no(t); }
    let text = q.query.trim();
    let sort = if q.sort == "textsearch" && text.is_empty() { "trend" } else { q.sort.as_str() };
    u.push_str(&format!("&browsesort={sort}&actualsort={sort}"));
    if sort == "trend" { u.push_str(&format!("&days={}", q.days)); }
    if !text.is_empty() { u.push_str(&format!("&searchtext={}", enc(text))); }
    u.push_str(&format!("&p={page}&numperpage={PER_PAGE}"));
    u
}

/// the wallpapers' ids on a browse page, in its order, each once
pub fn page_ids(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in html.split("filedetails/?id=").skip(1) {
        let id: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if id.len() >= 4 && id.len() <= 20 && !out.contains(&id) { out.push(id); }
    }
    out
}

/// "1,227,586 entries matching filters": how many there are (None: not said)
pub fn page_total(html: &str) -> Option<u64> {
    let i = html.find(" entries matching")?;
    let digits: String = html[..i].chars().rev().take_while(|c| c.is_ascii_digit() || *c == ',').collect::<Vec<_>>().into_iter().rev().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// a Workshop wallpaper as the browse view shows it
#[derive(Clone, Debug, PartialEq)]
pub struct WsItem { pub id: String, pub title: String, pub preview: String, pub subs: u64, pub size: u64, pub res: String }

/// the age ratings above `age` (Everyone: Questionable and Mature; Questionable: Mature)
fn too_old_for(age: &str) -> &'static [&'static str] {
    match age { "Any" | "Mature" => &[], "Questionable" => &["Mature"], _ => &["Questionable", "Mature"] }
}

/// the details call's answer read: videos for Wallpaper Engine only, in the order asked; with a
/// search (`q`), only what fits its age rating and genres (Steam's own filter is a tag search, and
/// a wallpaper tagged both Everyone and Mature came through it)
pub fn read_details(v: &serde_json::Value, order: &[String], q: Option<&Search>) -> Vec<WsItem> {
    let mut got: HashMap<String, WsItem> = HashMap::new();
    for d in v["response"]["publishedfiledetails"].as_array().into_iter().flatten() {
        let id = d["publishedfileid"].as_str().unwrap_or("").to_string();
        if d["result"].as_i64() != Some(1) || d["consumer_app_id"].as_i64() != Some(431960) || d["banned"].as_i64().unwrap_or(0) != 0 { continue; }
        let tags: Vec<&str> = d["tags"].as_array().into_iter().flatten().filter_map(|t| t["tag"].as_str()).collect();
        if !tags.contains(&"Video") { continue; }
        if let Some(q) = q {
            let flagged = |k: &str| d[k].as_bool() == Some(true) || d[k].as_i64().is_some_and(|x| x != 0);
            if too_old_for(&q.age).iter().any(|t| tags.contains(t)) { continue; }
            if too_old_for(&q.age).len() == 2 && flagged("maybe_inappropriate_sex") { continue; }
            if !q.genres.is_empty() && tags.iter().any(|t| GENRES.contains(t) && !q.genres.iter().any(|g| g == t)) { continue; }
        }
        let preview = d["preview_url"].as_str().unwrap_or("").to_string();
        let preview = if preview.starts_with("https://") { preview } else { String::new() };
        let num = |k: &str| d[k].as_u64().or_else(|| d[k].as_str().and_then(|x| x.parse().ok())).unwrap_or(0);
        let res = tags.iter().find(|t| RESOLUTIONS.contains(t) && t.contains(" x ")).map(|t| t.split_whitespace().filter(|w| w.chars().all(|c| c.is_ascii_digit()) || *w == "x").collect::<Vec<_>>().join(" ").replace(" x ", " × ")).unwrap_or_default();
        let title: String = d["title"].as_str().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(120).collect();
        got.insert(id.clone(), WsItem { title: if title.is_empty() { id.clone() } else { title }, id, preview, subs: num("subscriptions"), size: num("file_size"), res });
    }
    order.iter().filter_map(|id| got.remove(id)).collect()
}

#[derive(Default)]
pub struct WsData {
    pub items: Vec<WsItem>,
    pub page: u32, pub last: u32, pub total: u64,
    /// "idle", "loading", "more", "done", "error"
    pub phase: &'static str,
    pub error: String,
    pub thumbs: HashMap<String, (Option<tiny_skia::Pixmap>, std::time::Instant)>,
    /// opened in Steam, not downloaded yet; the last one, put on once it's there
    pub pending: HashSet<String>,
    pub want: Option<String>,
    /// the ones Steam has here already (by id), and Wallpaper Engine installed
    pub local: HashSet<String>,
    pub installed: bool, pub steam: bool,
    pub stale: bool,
    busy: bool,
    asked: u64,
}
pub static WS: Mutex<Option<WsData>> = Mutex::new(None);
/// the browsed pictures and their list let go (the picker closed a while): opened again, the
/// search kept on disk is shown and its previews read again from their files
pub fn forget() { ws(|d| if !d.busy { d.thumbs.clear(); d.items.clear(); d.page = 0; d.last = 1; d.phase = "idle"; }); }
pub fn ws<R>(f: impl FnOnce(&mut WsData) -> R) -> R { let mut g = WS.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(|| WsData { phase: "idle", last: 1, ..Default::default() })) }

fn ws_dir() -> PathBuf { home().join(".cache/monolith/workshop") }

fn curl(args: &[&str]) -> (i32, Vec<u8>) {
    std::process::Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "25", "-A", "Mozilla/5.0 (X11; Linux x86_64) Monolith"]).args(args)
        .stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| (o.status.code().unwrap_or(1), o.stdout)).unwrap_or((1, Vec::new()))
}

/// one page: (its wallpapers, how many there are in all); Err why not
fn fetch_page(q: &Search, page: u32) -> Result<(Vec<WsItem>, u64), String> {
    let url = browse_url(q, page);
    let (code, body) = curl(&[&url]);
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("workshop {url} -> curl {code}, {} bytes", body.len()); }
    if code != 0 { return Err(if code == 22 { "Steam is busy. Try again in a minute.".into() } else { "Couldn't reach the Steam Workshop. Check your connection.".into() }); }
    let html = String::from_utf8_lossy(&body);
    let total = page_total(&html).unwrap_or(0);
    let ids = page_ids(&html);
    if ids.is_empty() { return if html.contains("entries matching") || total == 0 { Ok((Vec::new(), total)) } else { Err("The Steam Workshop sent something unexpected. Try again in a moment.".into()) }; }
    let mut form = format!("itemcount={}", ids.len());
    for (i, id) in ids.iter().enumerate() { form.push_str(&format!("&publishedfileids%5B{i}%5D={id}")); }
    let (code, body) = curl(&["--data", &form, "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/"]);
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    if code != 0 || !v["response"]["publishedfiledetails"].is_array() { return Err("Steam didn't send the wallpapers' details. Try again in a moment.".into()); }
    Ok((read_details(&v, &ids, Some(q)), total))
}

fn item_json(i: &WsItem) -> serde_json::Value { serde_json::json!({"id": i.id, "title": i.title, "preview": i.preview, "subs": i.subs, "size": i.size, "res": i.res}) }
fn item_from(v: &serde_json::Value) -> Option<WsItem> {
    Some(WsItem { id: v["id"].as_str()?.into(), title: v["title"].as_str()?.into(), preview: v["preview"].as_str().unwrap_or("").into(), subs: v["subs"].as_u64().unwrap_or(0), size: v["size"].as_u64().unwrap_or(0), res: v["res"].as_str().unwrap_or("").into() })
}

/// what Steam has here now (ids, installed) noted for the view
pub fn refresh_local() {
    let f = found();
    let ids: HashSet<String> = f.items.iter().map(|i| i.id.clone()).collect();
    ws(|d| { d.local = ids; d.installed = f.installed; d.steam = f.steam; });
}

/// the first page (`fresh`) or the next; a fresh search shows what it found last time at once
pub fn load(fresh: bool, q: Search) {
    let kept = ws_dir().join(format!("last-{:x}.json", md5::compute(browse_url(&q, 1).as_bytes())));
    let (page, n, shown) = {
        let mut g = WS.lock().unwrap_or_else(|e| e.into_inner());
        let d = g.get_or_insert_with(|| WsData { phase: "idle", last: 1, ..Default::default() });
        if d.busy && !fresh { return; }
        if fresh { d.items.clear(); d.page = 0; d.last = 1; d.asked += 1; d.stale = false; }
        if d.page >= d.last && !fresh { return; }
        d.busy = true;
        d.phase = if fresh { "loading" } else { "more" };
        let mut shown = Vec::new();
        if fresh {
            if let Some(v) = std::fs::read(&kept).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
                d.items = v["items"].as_array().into_iter().flatten().filter_map(item_from).collect();
                if !d.items.is_empty() { d.stale = true; d.phase = "done"; d.page = 1; shown = d.items.clone(); }
            }
            // (the last search's pictures let go: kept, every page and search of the session stayed
            // in memory, 360 KB each (#41). The ones this search shows again are kept)
            let WsData { thumbs, items, .. } = d;
            thumbs.retain(|id, _| items.iter().any(|i| &i.id == id));
        }
        (if fresh { 1 } else { d.page + 1 }, d.asked, shown)
    };
    if !shown.is_empty() { thumbs(shown, n); }
    crate::wallpick::redraw();
    std::thread::spawn(move || {
        let got = fetch_page(&q, page);
        let mut fresh_items = Vec::new();
        ws(|d| {
            if d.asked != n { return; }
            d.busy = false;
            match got {
                Err(e) => { if d.stale { d.phase = "done"; } else { d.phase = "error"; d.error = e; } }
                Ok((items, total)) => {
                    if page == 1 {
                        d.items.clear(); d.stale = false;
                        let _ = std::fs::create_dir_all(ws_dir());
                        let _ = std::fs::write(&kept, serde_json::json!({ "items": items.iter().map(item_json).collect::<Vec<_>>() }).to_string());
                    }
                    for it in items { if !d.items.iter().any(|x| x.id == it.id) { fresh_items.push(it.clone()); d.items.push(it); } }
                    d.total = total;
                    d.page = page;
                    // (Steam shows the last page again past the end: a page with nothing new is the end too)
                    d.last = if fresh_items.is_empty() { page } else { (total.div_ceil(PER_PAGE as u64) as u32).clamp(page, 1000) };
                    d.phase = "done";
                }
            }
        });
        crate::wallpick::redraw();
        thumbs(fresh_items, n);
    });
}

/// previews fetched (small, from Steam's picture server) six at a time, turned into a still
/// (they're often GIFs) and kept in the cache folder
fn thumbs(list: Vec<WsItem>, n: u64) {
    let list = std::sync::Arc::new(Mutex::new(list));
    let _ = std::fs::create_dir_all(ws_dir());
    for _ in 0..6 {
        let list = list.clone();
        std::thread::spawn(move || loop {
            let Some(it) = list.lock().ok().and_then(|mut l| if l.is_empty() { None } else { Some(l.remove(0)) }) else { return };
            if ws(|d| d.asked != n || d.thumbs.contains_key(&it.id)) { continue; }
            let jpg = ws_dir().join(format!("{}.jpg", it.id));
            if !jpg.is_file() && !it.preview.is_empty() {
                let src = ws_dir().join(format!("{}.src.part", it.id));
                let tmp = ws_dir().join(format!("{}.jpg.part.jpg", it.id));
                let url = format!("{}?imw=640&imh=360&ima=fit&impolicy=Letterbox&imcolor=%23000000&letterbox=false", it.preview);
                let src_s = src.to_string_lossy().to_string();
                // (anyone on Steam uploads these: read only as the kind of picture its first bytes
                // say, from this file alone: wall::picture_kind)
                let kind = |f: &std::path::Path| { use std::io::Read; let mut head = [0u8; 32]; let n = std::fs::File::open(f).and_then(|mut x| x.read(&mut head)).unwrap_or(0); crate::wall::picture_kind_any(&head[..n]) };
                if curl(&["--max-filesize", "30000000", "-o", &src_s, &url]).0 == 0 && kind(&src).is_some() {
                    let ok = std::process::Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-f", kind(&src).unwrap_or("image2"), "-i"]).arg(&src)
                        .args(["-frames:v", "1", "-vf", "thumbnail=30,scale='min(640,iw)':-2", "-q:v", "4"]).arg(&tmp)
                        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
                    if ok { let _ = std::fs::rename(&tmp, &jpg); }
                }
                let _ = std::fs::remove_file(&src);
                let _ = std::fs::remove_file(&tmp);
            }
            let (w, h) = crate::wallpick::SMALL;
            let pic = crate::wall::render(&jpg, w, h).and_then(|px| tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w, h)?));
            ws(|d| { d.thumbs.insert(it.id.clone(), (pic, std::time::Instant::now())); });
            crate::wallpick::redraw();
        });
    }
}

fn steam_handler() -> bool {
    std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/steam"]).output().ok().is_some_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}
/// a Workshop wallpaper's page: in Steam when it's there (its Unsubscribe button), else the web page
pub fn open_page(id: &str) {
    let id = id.to_string();
    std::thread::spawn(move || {
        if steam_handler() { open(&format!("steam://url/CommunityFilePage/{id}")); } else { open(&format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}")); }
    });
}

fn open(url: &str) {
    if let Ok(mut c) = std::process::Command::new("xdg-open").arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { std::thread::spawn(move || { let _ = c.wait(); }); }
}
pub fn notify(title: &str, body: &str) {
    let (t, b) = (title.to_string(), body.to_string());
    std::thread::spawn(move || { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "preferences-desktop-wallpaper", &t, &b]).status(); });
}

/// a wallpaper's card pressed: on as the wallpaper when Steam has it already; else its page
/// opened in Steam (Subscribe there), and it goes on by itself once Steam has downloaded it
pub fn get(id: String) {
    if let Some(it) = found().items.into_iter().find(|i| i.id == id) { crate::wallpick::set(&it.video); ws(|d| { d.want = None; }); crate::wallpick::redraw(); return; }
    ws(|d| { d.pending.insert(id.clone()); d.want = Some(id.clone()); });
    crate::wallpick::redraw();
    std::thread::spawn(move || {
        let f = found();
        ws(|d| { d.installed = f.installed; d.steam = f.steam; });
        let web = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}");
        if steam_handler() { open(&format!("steam://url/CommunityFilePage/{id}")); } else { open(&web); }
        if !f.steam { notify("Steam isn't installed", "Install Steam and Wallpaper Engine in it: what you subscribe to is downloaded by Steam, then it shows up in Live by itself."); }
        else if !f.installed { notify("Install Wallpaper Engine in Steam", "Subscribe works, but Steam only downloads Workshop wallpapers for an installed Wallpaper Engine (it never has to run). The wallpaper goes on by itself once it's downloaded."); }
        else { notify("Press Subscribe in Steam", "It goes on as your wallpaper by itself once Steam has downloaded it, and stays in Live."); }
    });
}

/// a Wallpaper Engine wallpaper (one Steam keeps for it): it plays with Settings → Wallpaper →
/// Wallpaper Engine's settings
pub fn is_engine(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.contains("/workshop/content/431960/") || s.contains("/common/wallpaper_engine/projects/")
}

/// the folder Steam downloads them to (the first library that has one)
pub fn open_folder() {
    std::thread::spawn(|| {
        let (libs, _) = libraries();
        let d = libs.iter().map(|l| l.join("steamapps/workshop/content").join(APP)).find(|d| d.is_dir())
            .or_else(|| libs.iter().map(|l| l.join("steamapps/common/wallpaper_engine")).find(|d| d.is_dir()));
        if let Some(d) = d { open(&d.to_string_lossy()); }
    });
}

/// Wallpaper Engine's page in Steam (to install it)
pub fn open_store() { std::thread::spawn(|| { if steam_handler() { open(&format!("steam://store/{APP}")); } else { open(&format!("https://store.steampowered.com/app/{APP}/")); } }); }

/// Steam's list changed: the ones waiting that came are no longer waiting; the last one asked for put on
pub fn arrived() {
    let f = found();
    let ids: HashMap<String, PathBuf> = f.items.iter().map(|i| (i.id.clone(), i.video.clone())).collect();
    let put = ws(|d| {
        d.local = ids.keys().cloned().collect();
        d.installed = f.installed; d.steam = f.steam;
        d.pending.retain(|p| !ids.contains_key(p));
        let w = d.want.as_ref().and_then(|w| ids.get(w)).cloned();
        if w.is_some() { d.want = None; }
        w
    });
    if let Some(v) = put { crate::wallpick::set(&v); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monolith-we-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn browsing() {
        let html = r#"<a href="https://steamcommunity.com/sharedfiles/filedetails/?id=3849766831">x</a> <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=3850208941&searchtext=">y</a> filedetails/?id=3849766831 filedetails/?id=12 <div>1,227,586 entries matching filters</div>"#;
        assert_eq!(page_ids(html), vec!["3849766831".to_string(), "3850208941".to_string()]);
        assert_eq!(page_total(html), Some(1227586));
        assert_eq!(page_total("nothing"), None);
        let mut q = Search { query: "city rain".into(), sort: "trend".into(), days: 7, age: "Everyone".into(), res: "screen".into(), genres: vec!["Anime".into()], misc: vec![], screen: "2560x1440".into() };
        let u = browse_url(&q, 2);
        assert!(u.contains("requiredtags%5B%5D=Video") && u.contains("requiredtags%5B%5D=Everyone") && u.contains("requiredtags%5B%5D=2560%20x%201440"));
        // (genres picked: the others kept out; Everyone: the higher ratings kept out)
        assert!(!u.contains("excludedtags%5B%5D=Anime") && u.contains("excludedtags%5B%5D=Nature") && u.contains("excludedtags%5B%5D=Mature") && u.contains("excludedtags%5B%5D=Questionable"));
        assert!(u.contains("browsesort=trend") && u.contains("days=7") && u.contains("searchtext=city%20rain") && u.contains("p=2"));
        q.screen = "1234x567".into(); q.age = "Any".into(); q.sort = "textsearch".into(); q.query.clear();
        let u = browse_url(&q, 1);
        assert!(!u.contains("x%20567") && !u.contains("Everyone") && u.contains("browsesort=trend"));
        let v: serde_json::Value = serde_json::from_str(r#"{"response":{"publishedfiledetails":[
            {"publishedfileid":"2","result":1,"consumer_app_id":431960,"title":"B","preview_url":"https://images.steamusercontent.com/ugc/1/","file_size":"192018384","subscriptions":5,"tags":[{"tag":"Video"},{"tag":"3840 x 2160"}]},
            {"publishedfileid":"1","result":1,"consumer_app_id":431960,"title":"","preview_url":"http://x/","tags":[{"tag":"Video"}]},
            {"publishedfileid":"3","result":1,"consumer_app_id":431960,"title":"Scene","tags":[{"tag":"Scene"}]},
            {"publishedfileid":"4","result":9},
            {"publishedfileid":"5","result":1,"consumer_app_id":570,"tags":[{"tag":"Video"}]}]}}"#).unwrap();
        let got = read_details(&v, &["1".into(), "2".into(), "3".into(), "4".into(), "5".into()], None);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].id.as_str(), got[0].title.as_str(), got[0].preview.as_str()), ("1", "1", ""));
        assert_eq!((got[1].size, got[1].subs, got[1].res.as_str()), (192018384, 5, "3840 × 2160"));
        // a search's rating and genres looked at again: Everyone keeps out what's also tagged Mature
        // or flagged; picked genres keep out the others
        let v: serde_json::Value = serde_json::from_str(r#"{"response":{"publishedfiledetails":[
            {"publishedfileid":"1","result":1,"consumer_app_id":431960,"title":"ok","tags":[{"tag":"Video"},{"tag":"Everyone"},{"tag":"Nature"}]},
            {"publishedfileid":"2","result":1,"consumer_app_id":431960,"title":"m","tags":[{"tag":"Video"},{"tag":"Everyone"},{"tag":"Mature"}]},
            {"publishedfileid":"3","result":1,"consumer_app_id":431960,"title":"a","tags":[{"tag":"Video"},{"tag":"Everyone"},{"tag":"Anime"}]},
            {"publishedfileid":"4","result":1,"consumer_app_id":431960,"title":"f","maybe_inappropriate_sex":true,"tags":[{"tag":"Video"},{"tag":"Everyone"}]}]}}"#).unwrap();
        let ids: Vec<String> = ["1", "2", "3", "4"].iter().map(|x| x.to_string()).collect();
        let q = Search { query: String::new(), sort: "trend".into(), days: 7, age: "Everyone".into(), res: String::new(), genres: vec![], misc: vec![], screen: String::new() };
        assert_eq!(read_details(&v, &ids, Some(&q)).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["1", "3"]);
        let q = Search { genres: vec!["Nature".into()], ..q };
        assert_eq!(read_details(&v, &ids, Some(&q)).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["1"]);
        let q = Search { age: "Any".into(), genres: vec![], ..q };
        assert_eq!(read_details(&v, &ids, Some(&q)).len(), 4);
    }

    #[test]
    fn engine_settings() {
        assert!(is_engine(Path::new("/mnt/g/SteamLibrary/steamapps/workshop/content/431960/123/v.mp4")));
        assert!(!is_engine(Path::new("/home/x/Pictures/Wallpapers/Live/v.mp4")));
        // (its wallpapers play with the general live settings)
        let v = serde_json::json!({"wallpaper": {"liveFps": 60, "liveQuality": "low"}});
        let we = crate::wall::LiveCfg::for_path(&v, false, Path::new("/mnt/g/SteamLibrary/steamapps/workshop/content/431960/123/v.mp4"));
        assert_eq!((we.fps, we.quality), (60.0, 0.34));
    }

    #[test]
    fn library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/x/.local/share/Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games/Steam Library\"\n\t}\n}\n";
        assert_eq!(vdf_paths(vdf), vec![PathBuf::from("/home/x/.local/share/Steam"), PathBuf::from("/mnt/games/Steam Library")]);
        assert!(vdf_paths("garbage \"path\" no quotes\n\"path\" \"\"").is_empty());
    }

    #[test]
    fn libraries_and_scan() {
        // a Steam with a second library on another drive, listed twice and through a link
        let d = tmp("libs");
        let root = d.join("Steam"); let other = d.join("drive/SteamLibrary");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(other.join("steamapps/common/wallpaper_engine")).unwrap();
        std::os::unix::fs::symlink(&other, d.join("link")).unwrap();
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\"0\" {{\n\"path\" \"{}\"\n}}\n\"1\" {{\n\"path\" \"{}\"\n}}\n\"2\" {{\n\"path\" \"{}\"\n}}\n\"3\" {{\n\"path\" \"/nowhere\"\n}}\n}}\n", root.display(), other.display(), d.join("link").display())).unwrap();
        let (libs, steam) = libraries_in(&[root.clone(), d.join("missing")]);
        assert!(steam); assert_eq!(libs.len(), 2);
        let ws = other.join("steamapps/workshop/content/431960");
        for (id, kind, title) in [("2", "video", "b clip"), ("1", "video", "A clip"), ("3", "scene", "s")] {
            let p = ws.join(id); std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("project.json"), format!("{{\"type\":\"{kind}\",\"title\":\"{title}\",\"file\":\"v.mp4\"}}")).unwrap();
            std::fs::write(p.join("v.mp4"), vec![0u8; 2048]).unwrap();
        }
        std::fs::create_dir_all(ws.join("4")).unwrap(); // (still downloading: no project.json yet)
        // (only its folder, left behind after an uninstall: not installed, nothing listed)
        let left = scan(&libs, steam);
        assert!(!left.installed && left.items.is_empty());
        std::fs::write(other.join("steamapps/appmanifest_431960.acf"), "\"AppState\" {}").unwrap();
        let f = scan(&libs, steam);
        assert!(f.installed); assert_eq!(f.other, 1);
        assert_eq!(f.items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), vec!["A clip", "b clip"]);
        // nothing there at all
        let none = scan(&[], false);
        assert!(!none.installed && !none.steam && none.items.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn projects() {
        let d = tmp("projects");
        let mk = |id: &str, json: &[u8], file: Option<(&str, usize)>| {
            let p = d.join(id); std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("project.json"), json).unwrap();
            if let Some((f, n)) = file { std::fs::write(p.join(f), vec![0u8; n]).unwrap(); }
            p
        };
        // a video, with a byte order mark and a trailing comma
        let a = mk("111", b"\xef\xbb\xbf{\"type\":\"Video\",\"title\":\" Rain \",\"file\":\"rain.mp4\",\"preview\":\"preview.jpg\",}", Some(("rain.mp4", 4096)));
        std::fs::write(a.join("preview.jpg"), b"x").unwrap();
        let it = read_item(&a).unwrap().unwrap();
        assert_eq!(it.title, "Rain"); assert_eq!(it.video, a.join("rain.mp4")); assert_eq!(it.preview, Some(a.join("preview.jpg")));
        // a scene, a web page: not videos
        assert!(read_item(&mk("222", br#"{"type":"scene","file":"scene.json","title":"S"}"#, None)).unwrap().is_err());
        assert!(read_item(&mk("333", br#"{"type":"web","file":"index.html"}"#, None)).unwrap().is_err());
        // a video whose file is missing, empty, or outside its folder
        assert!(read_item(&mk("444", br#"{"type":"video","file":"gone.mp4"}"#, None)).unwrap().is_err());
        assert!(read_item(&mk("555", br#"{"type":"video","file":"tiny.mp4"}"#, Some(("tiny.mp4", 10)))).unwrap().is_err());
        assert!(read_item(&mk("666", br#"{"type":"video","file":"../111/rain.mp4"}"#, None)).unwrap().is_err());
        assert!(read_item(&mk("667", br#"{"type":"video","file":"/etc/passwd.mp4"}"#, None)).unwrap().is_err());
        // no title: its id; no type but a video file: a video
        let t = read_item(&mk("777", br#"{"file":"v.webm"}"#, Some(("v.webm", 2048)))).unwrap().unwrap();
        assert_eq!(t.title, "777");
        // not a project at all
        assert!(read_item(&mk("888", b"not json {", None)).is_none());
        let e = d.join("999"); std::fs::create_dir_all(&e).unwrap();
        assert!(read_item(&e).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
