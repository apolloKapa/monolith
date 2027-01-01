//! Downloads: covers, Proton builds, winetricks, Vessel's own updates.

use crate::files::{Progress, Report};
use crate::runners::{self, arch_of, machine, proton_label};
use crate::store::{self, VERSION};
use crate::util::{self, join};
use serde_json::Value;
use sha2::Digest;
use std::fs;
use std::io::{Read, Write};
use std::time::Duration;

pub const GE_RELEASES: &str = "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases/latest";
pub const VESSEL_RELEASES: &str = "https://api.github.com/repos/apolloKapa/vessel/releases/latest";
pub const VESSEL_PAGE: &str = "https://github.com/apolloKapa/vessel/releases/latest";
pub const DW_RELEASES: &str = "https://dawn.wine/api/v1/repos/dawn-winery/dwproton/releases/latest";
pub const WINETRICKS_URL: &str = "https://raw.githubusercontent.com/Winetricks/winetricks/master/src/winetricks";

/// a Proton Vessel can download: (key, label, latest-release API, archive suffix)
pub struct ProtonSource {
    pub key: &'static str,
    pub label: &'static str,
    pub api: &'static str,
    pub suffix: &'static str,
}

pub const PROTON_SOURCES: &[ProtonSource] = &[
    ProtonSource { key: "ge", label: "GE-Proton", api: GE_RELEASES, suffix: ".tar.gz" },
    ProtonSource { key: "dw", label: "DWProton", api: DW_RELEASES, suffix: ".tar.xz" },
];

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout)))
        .user_agent(format!("Vessel/{VERSION}"))
        .build()
        .into()
}

/// …for a big file: it may take as long as it takes, only not stand still
fn patient(still: u64) -> ureq::Agent {
    let t = Some(Duration::from_secs(still));
    ureq::Agent::config_builder()
        .timeout_resolve(t)
        .timeout_connect(t)
        .timeout_recv_response(t)
        .timeout_per_read(t)
        .user_agent(format!("Vessel/{VERSION}"))
        .build()
        .into()
}

fn call(url: &str, headers: &[(&str, &str)], timeout: u64) -> Result<ureq::http::Response<ureq::Body>, String> {
    call_with(agent(timeout), url, headers)
}

fn call_with(agent: ureq::Agent, url: &str, headers: &[(&str, &str)]) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut req = agent.get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    req.call().map_err(|e| match e {
        ureq::Error::StatusCode(code) => format!("HTTP Error {code}"),
        other => other.to_string(),
    })
}

pub fn http_get(url: &str, headers: &[(&str, &str)], timeout: u64) -> Result<Vec<u8>, String> {
    let mut r = call(url, headers, timeout)?;
    r.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(|e| e.to_string())
}

pub fn http_json(url: &str, headers: &[(&str, &str)]) -> Result<Value, String> {
    let data = http_get(url, headers, 20)?;
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}

/// urllib.parse.quote: everything but letters, digits, _.-~ and / percent-encoded
pub fn quote(s: &str, plus: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(b as char),
            b'/' if !plus => out.push('/'),
            b' ' if plus => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct CoverCandidate {
    pub label: String,
    pub url: String,
    pub thumb: String,
    pub fallback: String,
}

/// possible covers for a name, from SteamGridDB (with a key) and the Steam store; and what to say about a place
/// that couldn't be asked ("" when all were)
pub fn cover_candidates(term: &str, key: &str) -> Result<(Vec<CoverCandidate>, String), String> {
    let mut asked = Vec::new();
    if !key.is_empty() {
        let mut out = Vec::new();
        let r = ask_sgdb(term, key, &mut out);
        asked.push(("SteamGridDB", out, r));
    }
    let mut out = Vec::new();
    let r = ask_steam(term, &mut out);
    asked.push(("The Steam store", out, r));
    all_covers(asked)
}

/// what each place found, together. An error only when none of them could be asked: one that's down doesn't take
/// the others' covers away
fn all_covers(asked: Vec<(&str, Vec<CoverCandidate>, Result<(), String>)>) -> Result<(Vec<CoverCandidate>, String), String> {
    let (mut out, mut down, mut up) = (Vec::new(), Vec::new(), false);
    for (who, found, r) in asked {
        up |= r.is_ok() || !found.is_empty();
        out.extend(found);
        if let Err(e) = r {
            down.push(format!("{who} couldn't be asked ({e})."));
        }
    }
    if up { Ok((out, down.join(" "))) } else { Err(down.join(" ")) }
}

fn ask_sgdb(term: &str, key: &str, out: &mut Vec<CoverCandidate>) -> Result<(), String> {
    let auth = format!("Bearer {key}");
    let h = [("Authorization", auth.as_str())];
    let games = http_json(&format!("https://www.steamgriddb.com/api/v2/search/autocomplete/{}", quote(term, false)), &h)?;
    for g in games["data"].as_array().cloned().unwrap_or_default().iter().take(3) {
        let grids = http_json(&format!("https://www.steamgriddb.com/api/v2/grids/game/{}?dimensions=600x900,342x482,660x930&types=static",
                                       g["id"]), &h)?;
        for gr in grids["data"].as_array().cloned().unwrap_or_default().iter().take(8) {
            let url = gr["url"].as_str().unwrap_or("").to_string();
            let thumb = gr["thumb"].as_str().filter(|t| !t.is_empty()).map(String::from).unwrap_or_else(|| url.clone());
            // (the full picture when the small one can't be used)
            let fallback = if thumb == url { String::new() } else { url.clone() };
            out.push(CoverCandidate { label: g["name"].as_str().unwrap_or("").into(), url, thumb, fallback });
        }
    }
    Ok(())
}

fn ask_steam(term: &str, out: &mut Vec<CoverCandidate>) -> Result<(), String> {
    let q = format!("term={}&l=english&cc=US", quote(term, true));
    let items = http_json(&format!("https://store.steampowered.com/api/storesearch/?{q}"), &[])?;
    for it in items["items"].as_array().cloned().unwrap_or_default().iter().take(10) {
        let id = &it["id"];
        let url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900_2x.jpg");
        out.push(CoverCandidate {
            label: it["name"].as_str().unwrap_or("").into(),
            url: url.clone(),
            thumb: url,
            fallback: format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"),
        });
    }
    Ok(())
}

/// streams a download into `part`, reporting progress; its size and SHA-512
fn download(url: &str, part: &str, size_hint: u64, label: &str, report: Report) -> Result<(u64, String), String> {
    // (30 seconds for all of it cut a Proton of 500 MB off on most connections)
    download_with(patient(30), url, part, size_hint, label, report)
}

fn download_with(agent: ureq::Agent, url: &str, part: &str, size_hint: u64, label: &str, report: Report) -> Result<(u64, String), String> {
    let mut r = call_with(agent, url, &[])?;
    let total = r.body().content_length().filter(|n| *n > 0).unwrap_or(size_hint);
    let mut body = r.body_mut().as_reader();
    let mut f = fs::File::create(part).map_err(|e| e.to_string())?;
    let mut digest = sha2::Sha512::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = body.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        digest.update(&buf[..n]);
        done += n as u64;
        report(Progress::Download(done, total, label.to_string()));
    }
    f.flush().map_err(|e| e.to_string())?;
    Ok((done, hex::encode(digest.finalize())))
}

/// downloads the newest release of a Proton into compatibilitytools.d; returns its name
pub fn install_proton(source: &str, report: Report) -> Result<String, String> {
    let src = PROTON_SOURCES.iter().find(|p| p.key == source).ok_or("unknown Proton")?;
    let rel = http_json(src.api, &[])?;
    install_release(src, &rel, report)
}

/// one install at a time: the button in Settings and the automatic check could pick the same release
static PROTON_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// the release's archive for this PC
fn build_for(src: &ProtonSource, rel: &Value, me: &str) -> Option<Value> {
    let name = |a: &Value| a["name"].as_str().unwrap_or("").to_string();
    let archives: Vec<&Value> = rel["assets"].as_array()?.iter().filter(|a| name(a).ends_with(src.suffix)).collect();
    // releases can carry builds for several CPUs (GE-Proton11-12 lists aarch64 first)
    for_cpu(&archives.iter().map(|a| name(a)).collect::<Vec<_>>(), me).map(|i| archives[i].clone())
}

/// which of these files is for this PC: the one that names its CPU, or one that names none (older releases were
/// x86_64 only; not when the others do name theirs)
fn for_cpu(names: &[String], me: &str) -> Option<usize> {
    names.iter().position(|n| arch_of(n) == me)
        .or_else(|| names.iter().position(|n| arch_of(n).is_empty() && me == "x86_64" && !OTHER_CPU.is_match(n)))
}

/// a CPU Vessel isn't made for in a file's name: not an old x86_64 one that doesn't say (#1289)
static OTHER_CPU: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)(^|[^a-z0-9])(armv?\d*(hf|l|el)?|i[3-6]86|x86|riscv64|ppc64(le)?|loong(arch)?64)($|[^a-z0-9_])").unwrap());

/// unpacks a Proton into `dest`: in `work` first, put in its place once it's all there. An unpacking that broke
/// off left a folder that looked installed, and games on it didn't start. The name of its folder
fn unpack_proton(archive: &str, work: &str, dest: &str) -> Result<String, String> {
    let fresh = join(work, "new");
    fs::create_dir_all(&fresh).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("tar").args(["-xf", archive, "-C", &fresh]).env_clear().envs(runners::host_env())
        .stdout(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("tar: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let folder = util::listdir(&fresh).into_iter().find(|f| runners::proton_usable(&join(&fresh, f)))
        .ok_or("the download has no working Proton in it")?;
    let place = join(dest, &folder);
    // (one that's there is missing something, else it wasn't downloaded again)
    let old = join(work, "old");
    if util::lexists(&place) {
        fs::rename(&place, &old).map_err(|e| e.to_string())?;
    }
    if let Err(e) = fs::rename(join(&fresh, &folder), &place) {
        let _ = fs::rename(&old, &place);
        return Err(e.to_string());
    }
    Ok(folder)
}

/// the checksum a list has for a file: "sum  name", "sum *name", "SHA512 (name) = sum", or a sum alone when the
/// list is that file's own. The first one in it was taken, another build's in a list for all of them, and a
/// good download was called damaged (#1290). None: the list doesn't say, or says two things
fn sum_for(list: &str, name: &str, own: bool) -> Option<String> {
    let sum = |t: &str| (t.len() == 128 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_lowercase());
    let lines: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let mut found: Vec<String> = lines.iter().filter_map(|l| {
        let (s, n) = match l.split_once(") = ") {
            Some((n, s)) => (sum(s.trim())?, n.split_once(" (")?.1),
            None => l.split_once(char::is_whitespace).and_then(|(s, n)| Some((sum(s)?, n.trim_start().trim_start_matches('*'))))?,
        };
        (n.rsplit('/').next() == Some(name)).then_some(s)
    }).collect();
    if found.is_empty() && own && lines.len() == 1 {
        found.extend(sum(lines[0]));
    }
    found.dedup();
    if found.len() == 1 { found.pop() } else { None }
}

const WORK: &str = ".vessel-unpack-";

/// downloads one release (GitHub/Forgejo release JSON) of a Proton into compatibilitytools.d; returns its name
fn install_release(src: &ProtonSource, rel: &Value, report: Report) -> Result<String, String> {
    let _one = PROTON_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let name = |a: &Value| a["name"].as_str().unwrap_or("").to_string();
    let me = machine();
    let asset = &build_for(src, rel, &me).ok_or_else(|| format!("the release has no {} for {me}", src.suffix))?;
    let aname = name(asset);
    let folder = aname[..aname.len() - src.suffix.len()].to_string();
    let tag = proton_label(&folder);
    let dest = runners::proton_install_dir();
    // (one that's there but missing parts is downloaded again)
    if runners::proton_whole(&join(&dest, &folder)) {
        return Ok(tag);
    }
    let own = assets.iter().find(|a| name(a) == format!("{folder}.sha512sum") || name(a) == format!("{aname}.sha512sum"));
    let sums = own.or_else(|| assets.iter().find(|a| name(a).ends_with(".sha512sum") && arch_of(&name(a)).is_empty()));
    let mut expected = String::new();
    if let Some(s) = sums {
        let data = http_get(s["browser_download_url"].as_str().unwrap_or(""), &[], 20)?;
        expected = sum_for(&String::from_utf8_lossy(&data), &aname, own.is_some())
            .ok_or_else(|| format!("the release's list of checksums ({}) doesn't say which is {aname}'s, so it can't be checked", name(s)))?;
    }
    // what a Vessel that isn't running any more left half done (about 2 GB)
    for left in util::listdir(&dest) {
        if left.strip_prefix(WORK).is_some_and(|pid| !util::exists(&format!("/proc/{pid}")) || pid == std::process::id().to_string()) {
            let _ = fs::remove_dir_all(join(&dest, &left));
        }
    }
    let work = join(&dest, &format!("{WORK}{}", std::process::id()));
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let part = join(&work, &aname);
    let result = (|| {
        let url = asset["browser_download_url"].as_str().unwrap_or("");
        let (_, sha) = download(url, &part, asset["size"].as_u64().unwrap_or(0), &tag, report)?;
        if !expected.is_empty() && sha != expected {
            return Err("the download is damaged (checksum mismatch); try again".to_string());
        }
        report(Progress::Unpack(tag.clone()));
        unpack_proton(&part, &work, &dest)?;
        Ok(tag.clone())
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

pub const GE_LIST: &str = "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases?per_page=100";
/// the most releases one check downloads (each is about 500 MB, 1.6 GB unpacked); the rest wait for the next
const GE_CATCH_UP: usize = 5;

/// the newest GE-Proton on this PC ("" if there's none)
pub fn newest_ge() -> String {
    runners::proton_versions().into_iter().map(|v| v.name).find(|n| is_ge(n)).unwrap_or_default()
}

fn is_ge(name: &str) -> bool {
    name.to_lowercase().starts_with("ge-proton")
}

/// the GE-Proton releases one check installs: the oldest of the ones newer than `newest`, oldest first. The
/// newest one on this PC is where the next check goes on from, so nothing between is passed over
fn next_ge<'a>(list: &'a Value, newest: &str, src: &ProtonSource, me: &str) -> Vec<&'a Value> {
    let rels = || list.as_array().into_iter().flatten();
    newer_ge_tags(list, newest).iter().rev()
        .filter_map(|tag| rels().find(|r| r["tag_name"].as_str() == Some(tag)))
        // (one without a build for this PC would hold up all the later ones)
        .filter(|r| build_for(src, r, me).is_some())
        .take(GE_CATCH_UP).collect()
}

/// the GE-Proton release tags (newest first) newer than `newest`, from a GitHub release list; drafts and
/// pre-releases left out
fn newer_ge_tags(list: &Value, newest: &str) -> Vec<String> {
    let mut tags: Vec<String> = list.as_array().map(|a| a.as_slice()).unwrap_or_default().iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| r["tag_name"].as_str().map(String::from))
        .filter(|t| is_ge(t) && util::natural_cmp(t, newest) == std::cmp::Ordering::Greater)
        .collect();
    tags.sort_by(|a, b| util::natural_cmp(b, a));
    tags.dedup();
    tags
}

pub const DW_LIST: &str = "https://dawn.wine/api/v1/repos/dawn-winery/dwproton/releases?limit=30";

/// the DWProton release one check installs: only the newest (its versions come every week or two, 1.4 GB each
/// unpacked), and not when it or a newer one is here
fn next_dw<'a>(list: &'a Value, newest: &str, src: &ProtonSource, me: &str) -> Option<&'a Value> {
    let tag = |r: &Value| r["tag_name"].as_str().unwrap_or("").to_string();
    let on = |r: &Value, k: &str| r[k].as_bool().unwrap_or(false);
    let last = list.as_array()?.iter()
        .filter(|r| !on(r, "draft") && !on(r, "prerelease") && tag(r).to_lowercase().starts_with("dwproton"))
        .filter(|r| build_for(src, r, me).is_some())
        .max_by(|a, b| util::natural_cmp(&tag(a), &tag(b)))?;
    (newest.is_empty() || util::natural_cmp(&tag(last), newest) == std::cmp::Ordering::Greater).then_some(last)
}

/// the newest DWProton, when it's newer than the newest one on this PC or there is none yet (its switch is off
/// until someone turns it on, so they want one)
fn install_new_dw(report: Report) -> (Vec<String>, Option<String>) {
    let newest = runners::newest_of(runners::NEWEST_DW).map(|v| v.name).unwrap_or_default();
    let list = match http_json(DW_LIST, &[]) {
        Ok(l) => l,
        Err(e) => return (vec![], Some(e)),
    };
    let src = PROTON_SOURCES.iter().find(|p| p.key == "dw").expect("DWProton source");
    match next_dw(&list, &newest, src, &machine()).map(|r| install_release(src, r, report)) {
        None => (vec![], None),
        Some(Ok(name)) => (vec![name], None),
        Some(Err(e)) => (vec![], Some(e)),
    }
}

/// the GE-Proton releases newer than the newest one on this PC (the oldest GE_CATCH_UP of them);
/// nothing when there's no GE-Proton yet (that's the button in Settings). Returns the names installed and
/// the error that stopped it, if one did
pub fn install_new_ge(report: Report) -> (Vec<String>, Option<String>) {
    let newest = newest_ge();
    if newest.is_empty() {
        return (vec![], None);
    }
    let list = match http_json(GE_LIST, &[]) {
        Ok(l) => l,
        Err(e) => return (vec![], Some(e)),
    };
    let src = PROTON_SOURCES.iter().find(|p| p.key == "ge").expect("GE-Proton source");
    let mut done = vec![];
    for rel in next_ge(&list, &newest, src, &machine()) {
        match install_release(src, rel, report) {
            Ok(name) => done.push(name),
            Err(e) => return (done, Some(format!("{}: {e}", rel["tag_name"].as_str().unwrap_or("")))),
        }
    }
    (done, None)
}

/// what the automatic GE-Proton check is doing, for the window: (text, fraction) while it downloads
pub static GE_STATUS: std::sync::Mutex<Option<(String, Option<f32>)>> = std::sync::Mutex::new(None);
/// what it installed since the window last looked
pub static GE_INSTALLED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// how often Vessel looks for a new GE-Proton while it runs (in the tray too)
const GE_EVERY: Duration = Duration::from_secs(6 * 3600);

/// a switch was turned on: `watch_ge` looks now, not at its next time
static LOOK_NOW: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

pub fn look_now() {
    *LOOK_NOW.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    LOOK_NOW.1.notify_all();
}

/// a thread for the life of Vessel: a little after start and every few hours, installs new GE-Proton
/// and DWProton releases (Settings → "Get new … releases by themselves"). Games on "newest GE-Proton" move on to the
/// new one; a version picked by name stays picked, the newest one too
pub fn watch_ge(wake: std::sync::Arc<std::sync::Mutex<Option<egui::Context>>>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        loop {
            let s = store::settings();
            if s.auto_ge {
                check_once(&wake, "GE-Proton", install_new_ge);
            }
            if s.auto_dw {
                check_once(&wake, "DWProton", install_new_dw);
            }
            let asked = LOOK_NOW.0.lock().unwrap_or_else(|e| e.into_inner());
            let (mut asked, _) = LOOK_NOW.1.wait_timeout_while(asked, GE_EVERY, |a| !*a).unwrap_or_else(|e| e.into_inner());
            *asked = false;
        }
    });
}

type Installer = fn(Report) -> (Vec<String>, Option<String>);

fn check_once(wake: &std::sync::Arc<std::sync::Mutex<Option<egui::Context>>>, what: &str, install: Installer) {
    let repaint = || {
        if let Some(c) = wake.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            c.request_repaint();
        }
    };
    let report = |p: Progress| {
        let s = match p {
            Progress::Download(done, total, tag) if total > 0 => {
                (format!("Getting {tag}: {} / {} MB", done >> 20, total >> 20), Some(done as f32 / total as f32))
            }
            Progress::Download(done, _, tag) => (format!("Getting {tag}: {} MB", done >> 20), None),
            Progress::Unpack(tag) => (format!("Unpacking {tag}…"), None),
            _ => return,
        };
        *GE_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
        repaint();
    };
    let (done, err) = install(&report);
    *GE_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(e) = err {
        eprintln!("vessel: getting the new {what} failed: {e}");
    }
    if !done.is_empty() {
        GE_INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).extend(done);
    }
    repaint();
}

fn version_tuple(v: &str) -> Vec<u64> {
    crate::util::NUMBERS.find_iter(v).take(3).filter_map(|m| m.as_str().parse().ok()).collect()
}

#[derive(Clone, Debug, Default)]
pub struct UpdateInfo {
    pub version: String,
    pub newer: bool,
    pub url: String,
    pub size: u64,
    pub page: String,
    /// it has AppImages, none for this PC
    pub other_cpu: bool,
}

/// a release's AppImage for this PC (the first one was taken, whichever CPU it was for (#1288)), and whether
/// it has others alone
fn appimage_for(rel: &Value, me: &str) -> (Option<Value>, bool) {
    let name = |a: &Value| a["name"].as_str().unwrap_or("").to_string();
    let all: Vec<&Value> = rel["assets"].as_array().into_iter().flatten().filter(|a| name(a).ends_with(".AppImage")).collect();
    let found = for_cpu(&all.iter().map(|a| name(a)).collect::<Vec<_>>(), me).map(|i| all[i].clone());
    let other = found.is_none() && !all.is_empty();
    (found, other)
}

/// the newest Vessel release on GitHub
pub fn check_update() -> Result<UpdateInfo, String> {
    let rel = http_json(VESSEL_RELEASES, &[])?;
    let ver = rel["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    let (asset, other_cpu) = appimage_for(&rel, &machine());
    Ok(UpdateInfo {
        newer: version_tuple(&ver) > version_tuple(VERSION),
        url: asset.as_ref().and_then(|a| a["browser_download_url"].as_str()).unwrap_or("").into(),
        size: asset.as_ref().and_then(|a| a["size"].as_u64()).unwrap_or(0),
        page: rel["html_url"].as_str().filter(|p| !p.is_empty()).unwrap_or(VESSEL_PAGE).into(),
        version: ver,
        other_cpu,
    })
}

/// is it a program for this PC's CPU? (by the file itself)
fn runs_here(path: &str) -> bool {
    crate::files::elf_arch(path) == machine()
}

/// downloads the release's AppImage over the running one (beside it first, then swapped in); its version
pub fn install_update(info: &UpdateInfo, report: Report) -> Result<String, String> {
    let appimage = crate::appimage().filter(|a| util::isfile(a)).ok_or("Vessel isn't running from its AppImage")?;
    // (one at a time: the window closed while it downloaded and opened again, a second one wrote
    // into the first's file, and what was put in place could have a hole in it)
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = match BUSY.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(g)) => g.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return Err("the update is being downloaded already: give it a moment".into()),
    };
    let folder = util::dirname(&appimage);
    let probe = join(&folder, &format!(".vessel-write-{}", util::random_hex(6)));
    if fs::write(&probe, b"").is_err() {
        return Err(format!("can't write to {folder}"));
    }
    let _ = fs::remove_file(&probe);
    let part = join(&folder, &format!(".{}.part", util::basename(&appimage)));
    let result = (|| {
        let (got, _) = download(&info.url, &part, info.size, &info.version, report)?;
        let mut magic = [0u8; 4];
        fs::File::open(&part).and_then(|mut f| f.read_exact(&mut magic)).map_err(|e| e.to_string())?;
        if &magic != b"\x7fELF" {
            return Err("the download isn't an AppImage".to_string());
        }
        if info.size > 0 && got != info.size {
            return Err("the download is incomplete; try again".to_string());
        }
        // (put in this one's place, one for another CPU couldn't be started any more (#1288))
        if !runs_here(&part) {
            return Err(format!("the download is for another kind of CPU ({} here), so this Vessel stays. The release page may have the right one", machine()));
        }
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        // a new file, so the running copy keeps working until restart
        fs::rename(&part, &appimage).map_err(|e| e.to_string())?;
        Ok(info.version.clone())
    })();
    let _ = fs::remove_file(&part);
    result
}

pub fn install_winetricks() -> Result<String, String> {
    let data = http_get(WINETRICKS_URL, &[], 60)?;
    if !data.starts_with(b"#!") {
        return Err("unexpected download".into());
    }
    let bin = join(&store::tools_dir(), "bin");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let path = join(&bin, "winetricks");
    // (beside it, then in its place: one that runs now goes on with the old one, and a full drive doesn't
    // leave half of one)
    let new = format!("{path}.new");
    use std::os::unix::fs::PermissionsExt;
    let put = fs::write(&new, data).and_then(|_| fs::set_permissions(&new, fs::Permissions::from_mode(0o755))).and_then(|_| fs::rename(&new, &path));
    if let Err(e) = put {
        let _ = fs::remove_file(&new);
        return Err(e.to_string());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // (a slow server: 5 seconds for the body, none of its pauses as long as the time it may stand still)
    #[test]
    fn a_slow_download_is_not_cut_off() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/x", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for (n, s) in l.incoming().flatten().enumerate() {
                std::thread::spawn(move || {
                    let mut s = s;
                    let _ = s.read(&mut [0u8; 4096]);
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n");
                    for _ in 0..if n == 0 { 10 } else { 2 } {
                        let _ = s.write_all(b"x");
                        std::thread::sleep(Duration::from_millis(500));
                    }
                    // (the second one stands still)
                    std::thread::sleep(Duration::from_secs(if n == 0 { 0 } else { 9 }));
                });
            }
        });
        let part = std::env::temp_dir().join(format!("vessel-slow-{}", util::random_hex(6)));
        let p = util::path_str(&part);
        assert_eq!(download_with(patient(2), &at, &p, 0, "", &|_| {}).unwrap().0, 10);
        let t = std::time::Instant::now();
        assert!(download_with(patient(2), &at, &p, 0, "", &|_| {}).is_err());
        assert!(t.elapsed() < Duration::from_secs(6));
        let _ = fs::remove_file(&part);
    }

    #[test]
    fn newer_ge_releases() {
        let list = json!([
            {"tag_name": "GE-Proton11-16", "draft": false, "prerelease": false},
            {"tag_name": "GE-Proton11-15", "draft": false, "prerelease": true},
            {"tag_name": "GE-Proton11-14", "draft": true, "prerelease": false},
            {"tag_name": "GE-Proton11-13"},
            {"tag_name": "GE-Proton11-12"},
            {"tag_name": "GE-Proton11-9"},
            {"tag_name": "GE-Proton10-34"},
            {"tag_name": "7.0rc3-GE-1"},
        ]);
        assert_eq!(newer_ge_tags(&list, "GE-Proton11-12"), vec!["GE-Proton11-16", "GE-Proton11-13"]);
        assert_eq!(newer_ge_tags(&list, "GE-Proton10-34"), vec!["GE-Proton11-16", "GE-Proton11-13", "GE-Proton11-12", "GE-Proton11-9"]);
        assert!(newer_ge_tags(&list, "GE-Proton11-16").is_empty());
        assert!(newer_ge_tags(&json!({"message": "API rate limit exceeded"}), "GE-Proton11-12").is_empty());
    }

    #[test]
    fn a_place_that_is_down_keeps_the_others_covers() {
        let c = |l: &str| CoverCandidate { label: l.into(), url: "u".into(), thumb: "t".into(), fallback: String::new() };
        let down = || Err("HTTP Error 503".to_string());
        let labels = |l: Vec<CoverCandidate>| l.into_iter().map(|c| c.label).collect::<Vec<_>>().join(" ");
        let (l, note) = all_covers(vec![("SteamGridDB", vec![c("a"), c("b")], Ok(())), ("The Steam store", vec![], down())]).unwrap();
        assert_eq!((labels(l).as_str(), note.as_str()), ("a b", "The Steam store couldn't be asked (HTTP Error 503)."));
        // (one that broke off halfway: what it had found)
        let (l, note) = all_covers(vec![("SteamGridDB", vec![c("a")], down()), ("The Steam store", vec![c("b")], Ok(()))]).unwrap();
        assert!(labels(l) == "a b" && note.starts_with("SteamGridDB"));
        // nothing found is an answer, nobody there isn't
        assert!(all_covers(vec![("The Steam store", vec![], Ok(()))]).unwrap().1.is_empty());
        assert!(all_covers(vec![("SteamGridDB", vec![], down()), ("The Steam store", vec![], down())]).is_err());
    }

    #[test]
    fn a_build_is_this_pcs() {
        let _h = util::scratch::home();
        let rel = |names: &[&str]| json!({"assets": names.iter().map(|n| json!({"name": n})).collect::<Vec<_>>()});
        let app = |names: &[&str], me: &str| { let (a, o) = appimage_for(&rel(names), me); (a.map(|a| a["name"].as_str().unwrap().to_string()).unwrap_or_default(), o) };
        // (the AppImage, #1288)
        let both = ["Vessel-4-aarch64.AppImage", "Vessel-4-x86_64.AppImage", "Vessel-4.zsync"];
        assert_eq!(app(&both, "x86_64"), (both[1].into(), false));
        assert_eq!(app(&both, "aarch64"), (both[0].into(), false));
        assert_eq!(app(&both[..1], "x86_64"), (String::new(), true));
        assert_eq!(app(&["Vessel.AppImage"], "x86_64"), ("Vessel.AppImage".into(), false));
        assert_eq!(app(&["notes.txt"], "x86_64"), (String::new(), false));
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert!(runs_here(&me) && !runs_here("/etc/passwd"));
        // (made for the other CPU)
        let other = join(&util::home(), "other");
        let mut b = fs::read(&me).unwrap()[..64].to_vec();
        b[18] = if machine() == "x86_64" { 183 } else { 62 };
        fs::write(&other, b).unwrap();
        assert!(!runs_here(&other));
        // (what else they're called, #1289)
        let src = &PROTON_SOURCES[0];
        let ge = |names: &[&str], me: &str| build_for(src, &rel(&names.iter().map(|n| format!("GE-Proton11-9{n}{}", src.suffix)).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>()), me)
            .map(|a| a["name"].as_str().unwrap()[13..].trim_end_matches(src.suffix).to_string());
        assert_eq!(ge(&["-arm64", "-amd64"], "x86_64").as_deref(), Some("-amd64"));
        assert_eq!(ge(&["-arm64", "-amd64"], "aarch64").as_deref(), Some("-arm64"));
        assert_eq!(ge(&["-arm64"], "x86_64"), None);
        assert_eq!(ge(&["-i686", "-riscv64"], "x86_64"), None);
        assert_eq!(ge(&["-ARM64", ""], "x86_64").as_deref(), Some(""));
        assert_eq!(ge(&[""], "aarch64"), None);
        assert_eq!((runners::arch_of("Charm64-1"), runners::arch_of("Proton 11.0 (ARM64)"), runners::arch_of("x_x86-64.tar")), ("", "aarch64", "x86_64"));
        assert_eq!((proton_label("GE-Proton11-9-arm64").as_str(), proton_label("GE-Proton11-9-x86_64").as_str(), proton_label("GE-Proton11-9").as_str()), ("GE-Proton11-9", "GE-Proton11-9", "GE-Proton11-9"));
    }

    /// the download's own line in a list for more than one (#1290)
    #[test]
    fn a_checksum_is_the_files_own() {
        let (a, b) = ("a".repeat(128), "B".repeat(128));
        let list = format!("{a}  GE-9-aarch64.tar.gz\n{b} *./GE-9-x86_64.tar.gz\n");
        let low = b.to_lowercase();
        assert_eq!(sum_for(&list, "GE-9-x86_64.tar.gz", false).as_ref(), Some(&low));
        assert_eq!(sum_for(&list, "GE-9-aarch64.tar.gz", true).as_ref(), Some(&a));
        assert_eq!(sum_for(&list, "GE-9.tar.gz", true), None);
        assert_eq!(sum_for(&format!("SHA512 (x (1).tar.gz) = {b}\r\n"), "x (1).tar.gz", false).as_ref(), Some(&low));
        // (a sum alone: only in the file's own list)
        assert_eq!(sum_for(&format!("{a}\n"), "x", true).as_ref(), Some(&a));
        assert_eq!(sum_for(&format!("{a}\n"), "x", false), None);
        assert_eq!(sum_for(&format!("{a}  x\n{b}  x\n"), "x", true), None);
        assert_eq!(sum_for("not found", "x", true), None);
    }

    #[test]
    fn catching_up_passes_none_over() {
        let src = &PROTON_SOURCES[0];
        let rel = |n: u32, arch: &str| json!({"tag_name": format!("GE-Proton11-{n}"), "assets": [{"name": format!("GE-Proton11-{n}{arch}.tar.gz")}]});
        // seven newer ones (and one with nothing for this PC): the oldest five, then the other two
        let list = Value::Array((1..=9).rev().map(|n| rel(n, if n == 4 { "-aarch64" } else { "-x86_64" })).collect());
        let tags = |newest: &str| next_ge(&list, newest, src, "x86_64").iter().map(|r| r["tag_name"].as_str().unwrap()[12..].to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(tags("GE-Proton11-1"), "2 3 5 6 7");
        assert_eq!(tags("GE-Proton11-7"), "8 9");
        assert_eq!(tags("GE-Proton11-9"), "");
    }

    #[test]
    fn a_proton_is_there_whole_or_not_at_all() {
        let h = util::scratch::home();
        let dest = runners::proton_install_dir();
        let build = util::scratch::proton(&join(&h.dir, "make/GE-Proton11-9-x86_64"));
        // (enough in it that half the archive has the launcher but not the rest)
        let noise: String = (0..200_000).map(|_| util::random_hex(2)).collect();
        fs::write(join(&build, "files/share/zzz"), noise).unwrap();
        let tar = join(&h.dir, "ge.tar.gz");
        let names = ["GE-Proton11-9-x86_64/proton", "GE-Proton11-9-x86_64/files", "GE-Proton11-9-x86_64/version", "GE-Proton11-9-x86_64/toolmanifest.vdf"];
        assert!(std::process::Command::new("tar").args(["-czf", &tar, "-C", &join(&h.dir, "make")]).args(names).status().unwrap().success());
        let half = join(&h.dir, "half.tar.gz");
        let data = fs::read(&tar).unwrap();
        fs::write(&half, &data[..data.len() / 2]).unwrap();
        let (work, place) = (join(&dest, ".vessel-unpack-1"), join(&dest, "GE-Proton11-9-x86_64"));
        assert!(unpack_proton(&half, &work, &dest).is_err());
        assert!(util::isfile(&util::joins(&[&work, "new", "GE-Proton11-9-x86_64", "proton"])), "half of it was unpacked");
        assert!(!util::lexists(&place) && runners::proton_versions().is_empty());
        fs::remove_dir_all(&work).unwrap();
        // what an older Vessel left like that: not offered for games, and replaced
        util::scratch::script(&join(&place, "proton"), "exit 1");
        assert!(runners::proton_versions().is_empty() && !runners::proton_whole(&place));
        assert_eq!(unpack_proton(&tar, &work, &dest).unwrap(), "GE-Proton11-9-x86_64");
        assert!(runners::proton_whole(&place) && newest_ge() == "GE-Proton11-9");
    }

    #[test]
    fn a_proton_picked_by_name_stays() {
        let _h = util::scratch::home();
        let dir = runners::proton_install_dir();
        let nine = util::scratch::proton(&join(&dir, "GE-Proton11-9"));
        store::save_settings(&[("proton", nine.clone().into())]).unwrap();
        let ten = util::scratch::proton(&join(&dir, "GE-Proton11-10"));
        assert_eq!(newest_ge(), "GE-Proton11-10");
        assert_eq!(runners::default_proton(&store::settings()), nine);
        store::save_settings(&[("proton", "".into())]).unwrap();
        assert_eq!(runners::default_proton(&store::settings()), ten);
    }

    #[test]
    fn only_the_newest_dwproton() {
        let src = PROTON_SOURCES.iter().find(|p| p.key == "dw").unwrap();
        let rel = |n: u32, arch: &str| json!({"tag_name": format!("dwproton-11.0-{n}"), "draft": n == 22, "prerelease": n == 23,
            "assets": [{"name": format!("dwproton-11.0-{n}{arch}.sha512sum")}, {"name": format!("dwproton-11.0-{n}{arch}.tar.xz")}]});
        // (a draft, a try-out and one for another CPU don't count; 20 is newer than 9)
        let list = Value::Array([9, 20, 19, 22, 23, 21].map(|n| rel(n, if n == 21 { "-aarch64" } else { "-x86_64" })).to_vec());
        let next = |newest: &str| next_dw(&list, newest, src, "x86_64").map(|r| r["tag_name"].as_str().unwrap().to_string());
        assert_eq!(next("").as_deref(), Some("dwproton-11.0-20"));
        assert_eq!(next("dwproton-11.0-9").as_deref(), Some("dwproton-11.0-20"));
        assert_eq!((next("dwproton-11.0-20"), next("dwproton-12.0-1")), (None, None));
        assert!(next_dw(&json!({"message": "not now"}), "", src, "x86_64").is_none());
    }

    #[test]
    fn the_newest_dwproton_moves_on() {
        let _h = util::scratch::home();
        let dir = runners::proton_install_dir();
        let ge = util::scratch::proton(&join(&dir, "GE-Proton11-9"));
        let dw = |n: u32| util::scratch::proton(&join(&dir, &format!("dwproton-11.0-{n}-x86_64")));
        let e = store::Entry { id: "a".into(), runner: "proton".into(), version: runners::NEWEST_DW.into(), ..store::Entry::new() };
        let s = store::settings();
        // (none here: the default runs it, and that's said)
        assert_eq!(runners::runner_path(&e, &s), ge);
        assert!(runners::runs_with(&e, &s).1.contains("Newest DWProton"));
        let nine = dw(9);
        assert_eq!(runners::runner_path(&e, &s), nine);
        let ten = dw(10);
        assert_eq!((runners::runner_path(&e, &s), runners::runs_with(&e, &s).1), (ten.clone(), String::new()));
        // as the default, for games with nothing picked; a game's own "newest GE-Proton" stays one
        assert_eq!(runners::default_proton(&s), ge);
        store::save_settings(&[("proton", runners::NEWEST_DW.into())]).unwrap();
        let s = store::settings();
        let own = |v: &str| store::Entry { version: v.into(), ..e.clone() };
        assert_eq!((runners::runner_path(&own(""), &s), runners::runner_path(&own(runners::NEWEST_GE), &s)), (ten, ge));
    }

    /// the real check for DWProton, twice: `cargo test dw_live -- --ignored --nocapture` (downloads into a scratch home!)
    #[test]
    #[ignore]
    fn dw_live() {
        // (tar needs the PC's own xz)
        let path = std::env::var_os("PATH").unwrap();
        let _h = util::scratch::home();
        unsafe { std::env::set_var("PATH", path) };
        let (got, err) = install_new_dw(&|_| {});
        println!("{got:?} {err:?}");
        assert!(err.is_none() && got.len() == 1 && runners::newest_of(runners::NEWEST_DW).is_some_and(|v| v.name == got[0]));
        assert_eq!(install_new_dw(&|_| {}), (vec![], None));
    }

    /// the real automatic check, once: `cargo test ge_live -- --ignored --nocapture` (downloads!)
    #[test]
    #[ignore]
    fn ge_live() {
        println!("newest before: {}", newest_ge());
        check_once(&Default::default(), "GE-Proton", install_new_ge);
        println!("installed: {:?}", GE_INSTALLED.lock().unwrap());
        println!("newest after: {}, default proton setting: {:?}", newest_ge(), store::settings().proton);
    }
}
