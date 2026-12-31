//! Finding Proton and Wine, building the command that runs an entry, and what's running in a prefix.

use crate::store::{self, Entry, Settings};
use crate::util::{self, basename, dirname, isdir, isfile, join, joins, realpath};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{LazyLock, Mutex};

pub type Env = BTreeMap<String, String>;

pub const WINDOWS_EXT: &[&str] = &[".exe", ".msi", ".bat", ".cmd", ".lnk"];

pub fn steam_roots() -> Vec<String> {
    let h = util::home();
    vec![join(&h, ".steam/root"), join(&h, ".local/share/Steam"), join(&h, ".steam/steam"),
         join(&h, ".var/app/com.valvesoftware.Steam/.local/share/Steam")]
}

/// the environment for anything Vessel starts: without the AppImage's own paths
pub fn host_env() -> Env {
    let mut env: Env = util::env_vars().collect();
    for key in ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "VESSEL_BSDTAR"] {
        env.remove(key);
    }
    // Vessel's own tools (a downloaded winetricks) come last, after the system's
    let path = env.get("PATH").cloned().unwrap_or_else(|| "/usr/bin:/bin".into());
    env.insert("PATH".into(), format!("{path}:{}", join(&store::tools_dir(), "bin")));
    env
}

pub fn which(name: &str) -> Option<String> {
    util::which_in(name, &host_env()["PATH"])
}

/// a command run quietly to its end: its output, or None
pub fn output(cmd: &[&str], timeout_secs: u64) -> Option<(i32, String)> {
    let mut child = Command::new(cmd[0])
        .args(&cmd[1..])
        .env_clear()
        .envs(host_env())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        s
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    Some((code, reader.join().unwrap_or_default()))
}

/// runs a command quietly and waits: its exit code (None if it can't start)
pub fn quiet(cmd: &[&str]) -> Option<i32> {
    Command::new(cmd[0])
        .args(&cmd[1..])
        .env_clear()
        .envs(host_env())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .map(|s| s.code().unwrap_or(-1))
}

/// starts a command in its own session, not waited for
pub fn detach(cmd: &[String], env: &Env) -> std::io::Result<Child> {
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    c.spawn()
}

pub fn open_path(path: &str) {
    let _ = detach(&["xdg-open".into(), path.into()], &host_env()).map(reap);
}

/// waits for a detached child in the background, so it doesn't stay a zombie
pub fn reap(mut child: Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

pub fn notify(title: &str, body: &str) {
    let _ = quiet(&["notify-send", "-a", "Vessel", title, body]);
}

pub fn steam_root() -> Option<String> {
    steam_roots().into_iter().find(|r| isdir(&join(r, "steamapps"))).map(|r| realpath(&r))
}

static VDF_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""path"\s*"([^"]+)""#).unwrap());

pub fn steam_libraries() -> Vec<String> {
    let mut libs: Vec<String> = Vec::new();
    for root in steam_roots() {
        let Ok(text) = fs::read_to_string(joins(&[&root, "steamapps", "libraryfolders.vdf"])) else { continue };
        for c in VDF_PATH.captures_iter(&text) {
            let p = realpath(&c[1].replace("\\\\", "\\"));
            if !libs.contains(&p) {
                libs.push(p);
            }
        }
    }
    libs
}

/// True when a Windows game ships the Steamworks DLL (steam_api.dll / steam_api64.dll) beside its .exe or
/// in a Unity/Unreal plugin folder: many quit at once when Steam can't be reached
pub fn uses_steamworks(exe: &str) -> bool {
    if !isfile(exe) {
        return false;
    }
    let root = dirname(exe);
    let base = root.trim_end_matches('/').split('/').count();
    let mut found = false;
    util::walk(&root, |folder, dirs, files| {
        if files.iter().any(|f| matches!(f.to_lowercase().as_str(), "steam_api.dll" | "steam_api64.dll")) {
            found = true;
            return false;
        }
        if folder.trim_end_matches('/').split('/').count() - base >= 4 {
            dirs.clear();
        }
        true
    });
    found
}

/// what builds call the CPUs they're for (a name of its own, not a part of a word: "charm64"), and what
/// they're called here. Only two of these were known: a build "arm64" passed for an old x86_64 one, #1289
static ARCHES: LazyLock<[(regex::Regex, &str); 2]> = LazyLock::new(|| {
    let re = |names: &str| regex::Regex::new(&format!("(?i)(^|[^a-z0-9])({names})($|[^a-z0-9])")).unwrap();
    [(re("x86[_-]64|amd64|x64"), "x86_64"), (re("aarch64|arm64"), "aarch64")]
});

pub fn machine() -> String {
    let m = std::env::consts::ARCH;
    if arch_of(m).is_empty() { m.to_lowercase() } else { arch_of(m).into() }
}

/// the CPU a Proton build/archive name says it's for ("" when it doesn't say)
pub fn arch_of(name: &str) -> &'static str {
    ARCHES.iter().find(|(re, _)| re.is_match(name)).map_or("", |a| a.1)
}

pub fn proton_label(name: &str) -> String {
    static CPU: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)-(x86[_-]64|amd64|x64|aarch64|arm64)($|-)").unwrap());
    CPU.replace(name, "$2").into_owned()
}

/// where a downloaded GE-Proton goes: Steam's compatibilitytools.d, so Steam can use it too
pub fn proton_install_dir() -> String {
    match steam_root() {
        Some(root) => join(&root, "compatibilitytools.d"),
        None => join(&store::runners_dir(), "proton"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub name: String,
    pub path: String,
}

/// could this folder run a game? An install that broke off can leave Proton's script there without its Wine.
/// (Old Protons unpack theirs on their first start; a linked script is another tool's, which knows better)
pub fn proton_usable(dir: &str) -> bool {
    let script = join(dir, "proton");
    // (files/bin as a rule, bin-something in builds for more than one CPU)
    let server = |sub: &str| util::listdir(&join(dir, sub)).iter().any(|b| b.starts_with("bin") && isfile(&joins(&[dir, sub, b, "wineserver"])));
    isfile(&script) && (util::islink(&script) || server("files") || server("dist")
        || util::listdir(dir).iter().any(|f| f.starts_with("proton_dist.tar")))
}

/// is everything in this folder that a finished download has? (else getting it again replaces it)
pub fn proton_whole(dir: &str) -> bool {
    let has = |parts: &[&str]| ["files", "dist"].iter().any(|sub| isdir(&join(&join(dir, sub), &joins(parts))));
    proton_usable(dir) && isfile(&join(dir, "version")) && isfile(&join(dir, "toolmanifest.vdf"))
        && has(&["share", "default_pfx"]) && (has(&["lib", "wine"]) || has(&["lib64", "wine"]))
}

/// every Proton on this PC, newest GE-Proton first
pub fn proton_versions() -> Vec<Version> {
    let h = util::home();
    let mut dirs: Vec<String> = steam_roots().iter().map(|r| join(r, "compatibilitytools.d")).collect();
    dirs.extend(steam_libraries().iter().map(|l| joins(&[l, "steamapps", "common"])));
    dirs.push(join(&h, ".config/heroic/tools/proton"));
    dirs.push(join(&store::runners_dir(), "proton"));
    dirs.push("/usr/share/steam/compatibilitytools.d".into());
    let me = machine();
    let mut found: Vec<(String, Version)> = Vec::new();
    for d in dirs {
        for n in util::listdir(&d) {
            let p = join(&d, &n);
            let real = realpath(&p);
            let arch = arch_of(&n);
            // an ARM build on an x86 PC can't run (Exec format error)
            if proton_usable(&p) && !found.iter().any(|(r, _)| *r == real) && (arch.is_empty() || arch == me) {
                found.push((real, Version { name: proton_label(&n), path: p }));
            }
        }
    }
    let (mut ge, mut rest): (Vec<Version>, Vec<Version>) =
        found.into_iter().map(|(_, v)| v).partition(|v| v.name.to_lowercase().starts_with("ge-proton"));
    ge.sort_by(|a, b| util::natural_cmp(&b.name, &a.name));
    rest.sort_by(|a, b| util::natural_cmp(&b.name, &a.name));
    ge.extend(rest);
    ge
}

static WINE_LABEL: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// every Wine on this PC: the system's, then Lutris/Heroic/Bottles/Vessel runners
pub fn wine_versions() -> Vec<Version> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    if let Some(system) = which("wine") {
        let label = {
            let cached = WINE_LABEL.lock().unwrap().get(&system).cloned();
            match cached {
                Some(l) => l,
                None => {
                    let ver = output(&[&system, "--version"], 5).map(|(_, o)| o.trim().to_string()).unwrap_or_default();
                    let l = if ver.is_empty() { "System Wine".to_string() } else { format!("System Wine ({ver})") };
                    WINE_LABEL.lock().unwrap().insert(system.clone(), l.clone());
                    l
                }
            }
        };
        seen.push(realpath(&system));
        out.push(Version { name: label, path: system });
    }
    let h = util::home();
    for d in [join(&h, ".local/share/lutris/runners/wine"), join(&h, ".config/heroic/tools/wine"),
              join(&h, ".local/share/bottles/runners"), join(&h, ".var/app/com.usebottles.bottles/data/bottles/runners"),
              join(&store::runners_dir(), "wine")] {
        let mut names = util::listdir(&d);
        names.sort_by(|a, b| util::natural_cmp(b, a));
        for n in names {
            for b in ["wine", "wine64"] {
                let p = joins(&[&d, &n, "bin", b]);
                if isfile(&p) && !seen.contains(&realpath(&p)) {
                    seen.push(realpath(&p));
                    out.push(Version { name: n.clone(), path: p });
                    break;
                }
            }
        }
    }
    out
}

/// picked in place of a Proton's folder: whichever of these is newest when it starts
pub const NEWEST_GE: &str = "newest:ge";
pub const NEWEST_DW: &str = "newest:dw";

/// (its value, its name, how its folders begin)
const NEWEST: [(&str, &str, &str); 2] = [(NEWEST_GE, "Newest GE-Proton", "ge-proton"), (NEWEST_DW, "Newest DWProton", "dwproton")];

/// the newest one of a kind on this PC
pub fn newest_of(kind: &str) -> Option<Version> {
    let begins = NEWEST.iter().find(|n| n.0 == kind)?.2;
    // (each kind's newest is first in the list)
    proton_versions().into_iter().find(|v| v.name.to_lowercase().starts_with(begins))
}

/// "Newest DWProton" for its value, None for a folder
pub fn newest_name(version: &str) -> Option<&'static str> {
    NEWEST.iter().find(|n| n.0 == version).map(|n| n.1)
}

/// "Newest … (now …)" for the ones there are: (name, value)
pub fn newest_choices() -> Vec<(String, String)> {
    NEWEST.iter().filter_map(|n| Some((format!("{} (now {})", n.1, newest_of(n.0)?.name), n.0.to_string()))).collect()
}

pub fn default_proton(s: &Settings) -> String {
    let vs = proton_versions();
    if let Some(v) = newest_of(&s.proton) {
        return v.path;
    }
    if !s.proton.is_empty() && vs.iter().any(|v| v.path == s.proton) {
        return s.proton.clone();
    }
    vs.first().map(|v| v.path.clone()).unwrap_or_default()
}

pub fn default_wine(s: &Settings) -> String {
    let vs = wine_versions();
    if !s.wine.is_empty() && vs.iter().any(|v| v.path == s.wine) {
        return s.wine.clone();
    }
    vs.first().map(|v| v.path.clone()).unwrap_or_default()
}

/// the Proton folder or wine binary this entry runs with ("" if none)
pub fn runner_path(e: &Entry, s: &Settings) -> String {
    match e.runner.as_str() {
        "proton" => {
            if let Some(v) = newest_of(&e.version) {
                return v.path;
            }
            let arch = arch_of(&basename(&e.version));
            if !e.version.is_empty() && proton_usable(&e.version) && (arch.is_empty() || arch == machine()) {
                return e.version.clone();
            }
            default_proton(s)
        }
        "wine" => {
            if !e.version.is_empty() && isfile(&e.version) {
                return e.version.clone();
            }
            default_wine(s)
        }
        _ => String::new(),
    }
}

pub fn runner_name(r: &str) -> &'static str {
    match r {
        "proton" => "Proton",
        "wine" => "Wine",
        _ => "Native",
    }
}

/// `runner_label` for what is drawn each frame: kept a few seconds. Every game on show had every
/// Proton folder read for it, every frame (and a Steam library on a sleeping drive held it all up)
pub fn runner_label_kept(e: &Entry, s: &Settings) -> String {
    type Kept = (std::time::Instant, HashMap<[String; 5], String>);
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let key = [e.runner.clone(), e.version.clone(), s.proton.clone(), s.wine.clone(), s.windows_runner.clone()];
    let mut g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|k| k.0.elapsed() > std::time::Duration::from_secs(4)) {
        *g = Some((std::time::Instant::now(), HashMap::new()));
    }
    let kept = &mut g.as_mut().unwrap().1;
    kept.entry(key).or_insert_with(|| runner_label(e, s)).clone()
}

pub fn runner_label(e: &Entry, s: &Settings) -> String {
    if e.runner == "native" {
        return "Native".into();
    }
    let p = runner_path(e, s);
    if p.is_empty() {
        return format!("{} (missing)", runner_name(&e.runner));
    }
    if e.runner == "proton" {
        return proton_label(&basename(&p));
    }
    wine_versions().into_iter().find(|v| v.path == p).map(|v| v.name).unwrap_or_else(|| "Wine".into())
}

/// what launching the entry runs it with right now, and what's off about that ("" when nothing is)
pub fn runs_with(e: &Entry, s: &Settings) -> (String, String) {
    if e.runner == "native" {
        return ("Native (run it as a Linux program)".into(), String::new());
    }
    let kind = runner_name(&e.runner);
    let path = runner_path(e, s);
    let gone = if e.version.is_empty() || e.version == path || newest_of(&e.version).is_some() { String::new() } else { version_name(&e.runner, &e.version) };
    if path.is_empty() {
        return (format!("{kind}: none installed"), format!("Can't run: {} isn't here", if gone.is_empty() { kind.to_string() } else { gone }));
    }
    let note = if gone.is_empty() { String::new() } else { format!("Its own version ({gone}) is gone: this one runs it") };
    (format!("{kind}: {}", runner_label(e, s)), note)
}

/// a version's name from its path: the Proton folder's, or the one Wine's bin/wine is in
fn version_name(runner: &str, path: &str) -> String {
    if let Some(n) = newest_name(path) {
        return n.into();
    }
    if runner != "wine" {
        return proton_label(&basename(path));
    }
    let name = basename(&dirname(&dirname(path)));
    if ["", "usr", "local"].contains(&name.as_str()) { path.to_string() } else { name }
}

pub fn proton_bin(proton: &str, name: &str) -> String {
    for sub in ["files", "dist"] {
        let p = joins(&[proton, sub, "bin", name]);
        if isfile(&p) {
            return p;
        }
    }
    String::new()
}

pub fn prefix_of(e: &Entry, s: &Settings) -> String {
    if !e.prefix.is_empty() {
        util::expanduser(&e.prefix)
    } else {
        let (now, before) = (join(&util::expanduser(&s.prefix_root), &util::folder_slug(&e.name)), join(&util::expanduser(&s.prefix_root), &util::slug(&e.name)));
        // (a game in the library from before: its saves are where it ran then)
        if now != before && !e.id.is_empty() && !util::isdir(&now) && util::isdir(&before) { before } else { now }
    }
}

/// the WINEPREFIX itself: <prefix>/pfx (Proton's layout), or the folder if it's a plain wine prefix
pub fn wine_prefix(e: &Entry, s: &Settings) -> String {
    let p = prefix_of(e, s);
    if isdir(&join(&p, "drive_c")) && !isdir(&join(&p, "pfx")) { p } else { join(&p, "pfx") }
}

/// the entry with its prefix and its Proton/Wine written out, as it starts now: stopping it later reaches what
/// was started, whatever is edited meanwhile
pub fn pinned(e: &Entry, s: &Settings) -> Entry {
    let mut e = e.clone();
    if e.runner != "native" {
        e.version = runner_path(&e, s);
        e.prefix = prefix_of(&e, s);
    }
    e
}

/// entries without a prefix of their own get theirs from their name and the prefixes folder: the ones that
/// have one there get it written down, before either changes (else they'd start on a new one without their saves)
pub fn keep_prefixes(s: &Settings) -> Result<(), String> {
    for e in store::read_library().map_err(|e| e.to_string())? {
        let pfx = prefix_of(&e, s);
        if e.runner != "native" && e.prefix.is_empty() && isdir(&pfx) {
            store::update_entry(&e.id, |x| x.prefix = pfx)?;
        }
    }
    Ok(())
}

/// does Wine, Proton or a tool for them make something of this name at the top of a prefix?
fn of_a_prefix(name: &str) -> bool {
    const THEIRS: &[&str] = &["pfx", "drive_c", "dosdevices", "version", "tracked_files", "config_info", "creation_sync_guard", "gstreamer-1.0",
        "shadercache", ".update-timestamp", ".windows-serial", ".directory"];
    THEIRS.contains(&name) || [".reg", ".log", ".lock", ".cache", ".dxvk-cache", ".reg.bak", ".reg.old"].iter().any(|e| name.ends_with(e))
}

/// is the game itself in its prefix (an installer put it there)?
pub fn lives_in_prefix(e: &Entry, s: &Settings) -> bool {
    let exe = util::expanduser(&e.exe);
    e.runner != "native" && exe.starts_with('/') && util::within(&util::resolve(&exe), &util::resolve(&prefix_of(e, s)))
}

/// may this entry's prefix folder be deleted with it? (`lib`: the library, read just now.) Why not, if not
pub fn prefix_deletable(e: &Entry, lib: &[Entry], s: &Settings) -> Result<(), String> {
    let pfx = util::resolve(&prefix_of(e, s));
    if [util::home(), util::expanduser(&s.prefix_root), util::expanduser(&s.games_root)].iter()
        .any(|keep| util::within(&util::resolve(keep), &pfx)) {
        return Err("other things are in that folder too".into());
    }
    // (any folder can be picked as a prefix, one with other things in it too: those would all go)
    if let Some(x) = util::listdir(&pfx).into_iter().find(|n| !of_a_prefix(n)) {
        return Err(format!("other things are in that folder too ({x})"));
    }
    for x in lib.iter().filter(|x| x.id != e.id) {
        let uses = x.runner != "native" && util::within(&util::resolve(&prefix_of(x, s)), &pfx);
        let exe = util::expanduser(&x.exe);
        if uses || (exe.starts_with('/') && util::within(&util::resolve(&exe), &pfx)) {
            return Err(format!("{} uses it too", shown_name(x, s)));
        }
    }
    Ok(())
}

/// an entry's name for where it turns up on its own: an NSFW one that's hidden or locked isn't named
pub fn shown_name(e: &Entry, s: &Settings) -> String {
    if e.nsfw && (s.nsfw_hidden || s.has_password()) { "another entry".into() } else { e.name.clone() }
}

pub fn is_windows(path: &str) -> bool {
    let low = path.to_lowercase();
    WINDOWS_EXT.iter().any(|x| low.ends_with(x))
}

fn windows_cmd(target: &str) -> Vec<String> {
    let low = target.to_lowercase();
    if low.ends_with(".msi") {
        vec!["msiexec".into(), "/i".into(), target.into()]
    } else if low.ends_with(".bat") || low.ends_with(".cmd") {
        vec!["cmd".into(), "/c".into(), target.into()]
    } else if low.ends_with(".lnk") {
        vec!["start".into(), "/unix".into(), target.into()]
    } else {
        vec![target.into()]
    }
}

#[derive(Debug)]
pub struct LaunchError(pub String);

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<std::io::Error> for LaunchError {
    fn from(e: std::io::Error) -> Self {
        LaunchError(e.to_string())
    }
}

static ENV_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").unwrap());

pub struct LaunchOptions {
    pub env: Vec<(String, String)>,
    pub pre: Vec<String>,
    pub args: Vec<String>,
}

/// Steam-style launch options: 'VAR=1 OTHER=2 gamescope -f -- %command% -vr' puts VAR/OTHER in the
/// environment, gamescope in front of the game and -vr after it. Without %command%, leading VAR=value words
/// are the environment and the rest are arguments, so plain '-windowed -nointro' still works.
pub fn parse_launch_options(text: &str) -> Result<LaunchOptions, LaunchError> {
    let mut words = util::shlex_split(text).map_err(|e| LaunchError(format!("The launch options don't parse: {e}")))?;
    let mut env = Vec::new();
    let take_env = |words: &mut Vec<String>, env: &mut Vec<(String, String)>| {
        while !words.is_empty() && ENV_TOKEN.is_match(&words[0]) {
            let w = words.remove(0);
            let (k, v) = w.split_once('=').unwrap();
            env.push((k.to_string(), v.to_string()));
        }
    };
    if let Some(i) = words.iter().position(|w| w == "%command%") {
        let args: Vec<String> = words[i + 1..].iter().filter(|w| *w != "%command%").cloned().collect();
        let mut before: Vec<String> = words[..i].to_vec();
        take_env(&mut before, &mut env);
        Ok(LaunchOptions { env, pre: before, args })
    } else {
        take_env(&mut words, &mut env);
        Ok(LaunchOptions { env, pre: vec![], args: words })
    }
}

// ---- VR ------------------------------------------------------------------------------------------

fn xrizer_dirs() -> Vec<String> {
    let h = util::home();
    vec!["/opt/xrizer".into(), "/usr/lib/xrizer".into(), "/usr/share/xrizer".into(), join(&h, ".local/share/xrizer"),
         "/opt/opencomposite".into(), join(&h, ".local/share/OpenComposite")]
}

pub fn wivrn_json() -> Vec<String> {
    vec!["/usr/share/openxr/1/openxr_wivrn.json".into(), "/usr/local/share/openxr/1/openxr_wivrn.json".into(),
         join(&util::home(), ".local/share/openxr/1/openxr_wivrn.json")]
}

pub fn xrizer_dir() -> String {
    xrizer_dirs().into_iter().find(|d| isfile(&join(d, "bin/linux64/vrclient.so"))).unwrap_or_default()
}

pub fn wivrn_running() -> bool {
    quiet(&["pgrep", "-x", "wivrn-server"]) == Some(0)
}

/// starts the WiVRn server (its systemd user unit, or the binary); true if it was started
pub fn start_wivrn() -> bool {
    let Some(server) = which("wivrn-server") else { return false };
    if wivrn_running() {
        return false;
    }
    let has_unit = quiet(&["systemctl", "--user", "cat", "wivrn.service"]) == Some(0);
    if has_unit && quiet(&["systemctl", "--user", "start", "wivrn.service"]) == Some(0) {
        return true;
    }
    detach(&[server], &host_env()).map(reap).is_ok()
}

fn runtime_dir() -> String {
    std::env::var("XDG_RUNTIME_DIR").ok().filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() }))
}

/// environment for VR games: WiVRn's OpenXR runtime and xrizer for OpenVR games, as a fallback when WiVRn
/// hasn't set them as active (it does when a headset connects), and what Steam's container needs (umu)
fn vr_env() -> Vec<(String, String)> {
    let mut env = Vec::new();
    let ch = util::config_home();
    if !isfile(&join(&ch, "openxr/1/active_runtime.json")) {
        if let Some(wj) = wivrn_json().into_iter().find(|j| isfile(j)) {
            env.push(("XR_RUNTIME_JSON".into(), wj));
        }
    }
    if !isfile(&join(&ch, "openvr/openvrpaths.vrpath")) {
        let xr = xrizer_dir();
        if !xr.is_empty() {
            env.push(("VR_OVERRIDE".into(), xr));
        }
    }
    env.push(("PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES".into(), "1".into()));
    env.push(("PRESSURE_VESSEL_FILESYSTEMS_RW".into(), join(&runtime_dir(), "wivrn/comp_ipc")));
    env
}

const VR_LIBS: &[&str] = &["openvr_api.dll", "openxr_loader.dll", "xrsdkopenvr.dll", "unityopenxr.dll",
    "libopenvr_api.so", "libopenxr_loader.so", "vrclient.dll", "openvr_api.so"];

/// True when the program's folder ships OpenVR/OpenXR libraries
pub fn looks_vr(exe: &str) -> bool {
    let folder = dirname(exe);
    if !isdir(&folder) || folder == util::home() || folder == "/" {
        return false;
    }
    let base_depth = folder.matches('/').count();
    let mut seen = 0;
    let mut found = false;
    util::walk(&folder, |dirpath, dirs, files| {
        if dirpath.matches('/').count() - base_depth >= 4 {
            dirs.clear();
        }
        for f in files {
            seen += 1;
            if VR_LIBS.contains(&f.to_lowercase().as_str()) {
                found = true;
                return false;
            }
        }
        seen <= 30000
    });
    found
}

// ---- anti-cheat ----------------------------------------------------------------------------------

/// Steam's free anti-cheat runtimes: Proton's Wine loads the Linux side of EAC/BattlEye from the folder in
/// PROTON_EAC_RUNTIME / PROTON_BATTLEYE_RUNTIME
pub struct AntiCheat {
    pub key: &'static str,
    pub label: &'static str,
    pub var: &'static str,
    pub appid: u32,
    pub steam_dir: &'static str,
    pub heroic_dir: &'static str,
}

pub const ANTICHEATS: &[AntiCheat] = &[
    AntiCheat { key: "eac", label: "EasyAntiCheat", var: "PROTON_EAC_RUNTIME", appid: 1826330,
                steam_dir: "Proton EasyAntiCheat Runtime", heroic_dir: "eac_runtime" },
    AntiCheat { key: "battleye", label: "BattlEye", var: "PROTON_BATTLEYE_RUNTIME", appid: 1161040,
                steam_dir: "Proton BattlEye Runtime", heroic_dir: "battleye_runtime" },
];

/// the installed runtime folder ("" if none): Steam's, then Heroic's
pub fn anticheat_runtime(ac: &AntiCheat) -> String {
    let h = util::home();
    let mut dirs: Vec<String> = steam_libraries().iter().map(|l| joins(&[l, "steamapps", "common", ac.steam_dir])).collect();
    for heroic in [join(&h, ".config/heroic"), join(&h, ".var/app/com.heroicgameslauncher.hgl/config/heroic")] {
        dirs.push(joins(&[&heroic, "tools", "runtimes", ac.heroic_dir]));
    }
    dirs.into_iter().find(|d| isdir(d) && !util::listdir(d).is_empty()).unwrap_or_default()
}

/// (eac, battleye): what the program's folder ships
pub fn looks_anticheat(exe: &str) -> (bool, bool) {
    let folder = dirname(exe);
    let (mut eac, mut be) = (false, false);
    if !isdir(&folder) || folder == util::home() || folder == "/" {
        return (eac, be);
    }
    let base_depth = folder.matches('/').count();
    let mut seen = 0;
    util::walk(&folder, |dirpath, dirs, files| {
        if dirpath.matches('/').count() - base_depth >= 3 {
            dirs.clear();
        }
        for n in dirs.iter().chain(files.iter()) {
            let low = n.to_lowercase();
            seen += 1;
            if low == "easyanticheat" || low.starts_with("easyanticheat_") || low.starts_with("start_protected_game") {
                eac = true;
            }
            if low == "battleye" || low.starts_with("beservice") || low.starts_with("beclient") {
                be = true;
            }
        }
        !(seen > 5000 || (eac && be))
    });
    (eac, be)
}

fn entry_has(e: &Entry, key: &str) -> bool {
    match key {
        "eac" => e.eac,
        "battleye" => e.battleye,
        _ => false,
    }
}

fn anticheat_env(e: &Entry, env: &Env) -> Result<Vec<(String, String)>, LaunchError> {
    let mut out = Vec::new();
    let mut shared = Vec::new();
    for ac in ANTICHEATS {
        if !entry_has(e, ac.key) {
            continue;
        }
        let path = anticheat_runtime(ac);
        if path.is_empty() {
            return Err(LaunchError(format!(
                "{} needs the Proton {} Runtime. It's free: install it from Steam (search \"Proton {} Runtime\" with \
                 Tools shown in the library, or open steam://install/{}), or turn {} off in the game's settings.",
                e.name, ac.label, ac.label, ac.appid, ac.label)));
        }
        out.push((ac.var.to_string(), path.clone()));
        shared.push(path);
    }
    if !shared.is_empty() {
        // umu's Steam Runtime container only sees home by default; a Steam library elsewhere must be shared
        let old = env.get("PRESSURE_VESSEL_FILESYSTEMS_RO").cloned().unwrap_or_default();
        let mut all: Vec<String> = old.split(':').filter(|p| !p.is_empty()).map(String::from).collect();
        all.extend(shared);
        out.push(("PRESSURE_VESSEL_FILESYSTEMS_RO".into(), all.join(":")));
    }
    Ok(out)
}

/// the name of the monitor that has focus (niri), or ""
fn focused_output() -> String {
    if std::env::var("NIRI_SOCKET").map(|v| v.is_empty()).unwrap_or(true) || which("niri").is_none() {
        return String::new();
    }
    match output(&["niri", "msg", "-j", "focused-output"], 2) {
        Some((0, out)) => serde_json::from_str::<serde_json::Value>(&out).ok()
            .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(String::from))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub struct Launch {
    pub cmd: Vec<String>,
    pub env: Env,
    pub cwd: String,
}

/// a program as it's typed, a file's path written out in full: ~, and a path that starts at the folder
/// Vessel was started in (the folder it starts in would be put in front of that once more). A bare name
/// that is a command stays one (#994)
pub fn program_path(typed: &str) -> String {
    let p = util::expanduser(typed.trim());
    if p.starts_with('/') || !isfile(&p) || (!p.contains('/') && which(&p).is_some()) {
        return p;
    }
    util::abspath(&p)
}

/// the VR launch options of Settings: said to be those when they don't parse (#996)
pub fn parse_vr_options(text: &str) -> Result<LaunchOptions, LaunchError> {
    parse_launch_options(text).map_err(|e| LaunchError(e.0.replacen("The launch options", "The VR launch options in Settings", 1)))
}

/// the words of a game's command prefix
pub fn parse_wrapper(text: &str) -> Result<Vec<String>, LaunchError> {
    util::shlex_split(text).map_err(|x| LaunchError(format!("The command prefix doesn't parse: {x}")))
}

/// the entry's launch options, after the VR ones of Settings when it's a VR game
fn launch_options(e: &Entry, s: &Settings) -> Result<LaunchOptions, LaunchError> {
    let mut opts = parse_launch_options(&e.args)?;
    if e.vr {
        let vr = parse_vr_options(&s.vr_options)?;
        let mut env2 = vr.env;
        env2.extend(opts.env);
        opts.env = env2;
        let mut pre = vr.pre;
        pre.extend(opts.pre);
        opts.pre = pre;
        let mut args = vr.args;
        args.extend(opts.args);
        opts.args = args;
    }
    Ok(opts)
}

/// what the lines of an entry's Environment set
fn env_lines(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.contains('=') && !line.trim().starts_with('#') {
            let (k, v) = line.split_once('=').unwrap();
            if !k.trim().is_empty() {
                out.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    out
}

/// the PATH an entry's programs are looked for in, which is the one it is started with: the host's, or
/// the one its Environment or its launch options set (the last one counts) (#997)
fn search_path(e: &Entry, opts_env: &[(String, String)], host: &Env) -> String {
    let own = env_lines(&e.env).into_iter().chain(opts_env.iter().cloned()).filter(|(k, _)| k == "PATH").last();
    own.map(|(_, v)| v).unwrap_or_else(|| host.get("PATH").cloned().unwrap_or_default())
}

/// the folder an entry starts in: the one set for it, else its program's, else home
fn start_dir(e: &Entry, exe: &str, is_file: bool) -> String {
    let own = e.cwd.trim();
    if !own.is_empty() { util::abspath(&util::expanduser(own)) } else if is_file { dirname(exe) } else { util::home() }
}

/// why a native entry's command (not a file: `flatpak run …`) can't be run
#[derive(Debug, PartialEq)]
pub enum NoCommand {
    /// its quotes don't match: what's wrong with them
    Parse(String),
    /// its first word isn't a program: that word
    Missing(String),
}

/// the words of a command, its first one found the way starting it finds it: a path from the folder it
/// starts in, a name on the PATH it runs with (#997)
fn command_words(text: &str, cwd: &str, path: &str) -> Result<Vec<String>, NoCommand> {
    let mut cmd = util::shlex_split(text).map_err(NoCommand::Parse)?;
    let first = cmd.first().cloned().unwrap_or_default();
    if first.contains('/') {
        let full = util::normpath(&join(cwd, &util::expanduser(&first)));
        if isfile(&full) {
            cmd[0] = full;
            return Ok(cmd);
        }
    } else if !first.is_empty() && util::which_in(&first, path).is_some() {
        return Ok(cmd);
    }
    Err(NoCommand::Missing(if first.is_empty() { text.to_string() } else { first }))
}

/// can a native entry be started? Its program is a file, or a command that is there where starting it
/// looks: in the folder it starts in, on the PATH it runs with (#997)
pub fn check_native(e: &Entry, s: &Settings) -> Result<(), NoCommand> {
    let exe = program_path(&e.exe);
    if exe.starts_with('/') && isfile(&exe) {
        return Ok(());
    }
    // (launch options that don't parse are said on their own)
    let opts_env = launch_options(e, s).map(|o| o.env).unwrap_or_default();
    command_words(&exe, &start_dir(e, &exe, false), &search_path(e, &opts_env, &host_env())).map(|_| ())
}

/// the command, environment and working folder to run the entry, or `target` inside its prefix
pub fn build_command(e: &Entry, s: &Settings, target: Option<&str>, extra: Option<&[String]>, tool: bool)
                     -> Result<Launch, LaunchError> {
    let mut env = host_env();
    let exe = program_path(target.unwrap_or(&e.exe));
    if exe.is_empty() {
        return Err(LaunchError("No program set. Edit it and pick what to run.".into()));
    }
    let opts = launch_options(e, s)?;
    let args: Vec<String> = match extra {
        Some(x) => x.to_vec(),
        None => opts.args.clone(),
    };
    // (a bare name that is a command is one, also with a file of that name where Vessel was started)
    let is_file = exe.starts_with('/') && isfile(&exe);
    let cwd = start_dir(e, &exe, is_file);
    if target.is_none() && !e.cwd.trim().is_empty() && !isdir(&cwd) {
        // (a folder set by hand that's gone, its drive not connected: said, not swapped for home, where
        // the game would miss its files and write new settings, #995)
        return Err(LaunchError(format!("The folder it starts in isn't there: {cwd}. Connect its drive, or pick another under “Start in” in its settings.")));
    }
    let path = search_path(e, &opts.env, &env);
    let mut pre: Vec<String> = Vec::new();
    let mut cmd: Vec<String>;
    match e.runner.as_str() {
        "native" => {
            if is_file {
                if exe.ends_with(".sh") && !util::is_executable(&exe) {
                    cmd = vec!["sh".into(), exe.clone()];
                } else {
                    if !util::is_executable(&exe) {
                        use std::os::unix::fs::PermissionsExt;
                        let ok = fs::metadata(&exe).and_then(|m| {
                            let mut p = m.permissions();
                            p.set_mode(p.mode() | 0o111);
                            fs::set_permissions(&exe, p)
                        });
                        if ok.is_err() {
                            return Err(LaunchError(format!("{} isn't executable and can't be made so.", basename(&exe))));
                        }
                    }
                    cmd = vec![exe.clone()];
                }
            } else {
                cmd = command_words(&exe, &cwd, &path).map_err(|x| LaunchError(match x {
                    NoCommand::Parse(why) => format!("The command doesn't parse: {why}"),
                    NoCommand::Missing(_) => format!("Can't find {exe}"),
                }))?;
            }
            cmd.extend(args);
            if e.mangohud && util::which_in("mangohud", &path).is_some() {
                pre.push("mangohud".into());
            }
        }
        "proton" => {
            let proton = runner_path(e, s);
            if proton.is_empty() {
                return Err(LaunchError("No Proton found. Get GE-Proton in Settings.".into()));
            }
            if target.is_none() && !is_file {
                return Err(LaunchError(format!("{exe} doesn't exist.")));
            }
            let prefix = prefix_of(e, s);
            let mut run = windows_cmd(&exe);
            run.extend(args);
            let mut umu = if s.use_umu { which("umu-run") } else { None };
            if umu.is_some() && steam_root().is_some() && uses_steamworks(&exe) {
                // umu-run blanks STEAM_COMPAT_CLIENT_INSTALL_PATH, so Proton never puts its Steam bridge
                // (steamclient64.dll) into the prefix and SteamAPI_Init fails: such games open and close again
                // (Granny: Legacy). Plain Proton with the Steam folder set reaches the Steam client you're running
                umu = None;
            }
            if let Some(umu) = umu {
                env.insert("WINEPREFIX".into(), join(&prefix, "pfx"));
                env.insert("PROTONPATH".into(), proton.clone());
                env.insert("GAMEID".into(), "umu-0".into());
                env.insert("STORE".into(), "none".into());
                cmd = vec![umu];
                cmd.extend(run);
            } else {
                env.insert("STEAM_COMPAT_DATA_PATH".into(), prefix.clone());
                env.insert("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), steam_root().unwrap_or_else(|| prefix.clone()));
                env.insert("STEAM_COMPAT_INSTALL_PATH".into(), if isdir(&cwd) { cwd.clone() } else { prefix.clone() });
                env.insert("SteamAppId".into(), "0".into());
                env.insert("SteamGameId".into(), "0".into());
                env.insert("STEAM_COMPAT_APP_ID".into(), "0".into());
                cmd = vec![join(&proton, "proton"), if tool { "run" } else { "waitforexitandrun" }.into()];
                cmd.extend(run);
            }
            if e.mangohud {
                env.insert("MANGOHUD".into(), "1".into());
            }
            for (k, v) in anticheat_env(e, &env)? {
                env.insert(k, v);
            }
            if store::wayland_on(s) && !e.vr {
                // a native Wayland window: X11 windows get lost on monitors at negative positions (niri). Not for
                // VR games: Proton's OpenVR/DXVK bridge needs X11 (D3D11 fails to create its device otherwise)
                env.insert("PROTON_ENABLE_WAYLAND".into(), "1".into());
                // Wine takes the topmost monitor as the main one, so fullscreen games jumped to it: make the main
                // one the monitor you launch from (GE-Proton's Wayland driver reads this; the game's own env wins)
                let focused = focused_output();
                if !focused.is_empty() {
                    env.entry("WAYLANDDRV_PRIMARY_MONITOR".into()).or_insert(focused);
                }
            }
        }
        "wine" => {
            let wine = runner_path(e, s);
            if wine.is_empty() {
                return Err(LaunchError("No Wine found. Install wine, or pick Proton instead.".into()));
            }
            if target.is_none() && !is_file {
                return Err(LaunchError(format!("{exe} doesn't exist.")));
            }
            env.insert("WINEPREFIX".into(), wine_prefix(e, s));
            let path = format!("{}:{}", dirname(&wine), env["PATH"]);
            env.insert("PATH".into(), path);
            env.entry("WINEDEBUG".into()).or_insert_with(|| "-all".into());
            cmd = vec![wine.clone()];
            cmd.extend(windows_cmd(&exe));
            cmd.extend(args);
            if e.mangohud {
                env.insert("MANGOHUD".into(), "1".into());
            }
            // only Proton-based Wine builds (GE/soda) read these
            for (k, v) in anticheat_env(e, &env)? {
                env.insert(k, v);
            }
        }
        other => return Err(LaunchError(format!("Unknown runner {other}"))),
    }
    if e.gamemode && util::which_in("gamemoderun", &path).is_some() {
        pre.insert(0, "gamemoderun".into());
    }
    if extra.is_none() {
        let mut p = opts.pre.clone();
        p.extend(pre);
        pre = p;
    }
    if !e.wrapper.trim().is_empty() {
        let mut w = parse_wrapper(&e.wrapper)?;
        w.extend(pre);
        pre = w;
    }
    if e.vr {
        for (k, v) in vr_env() {
            env.insert(k, v);
        }
    }
    for (k, v) in env_lines(&e.env) {
        env.insert(k, v);
    }
    for (k, v) in opts.env {
        env.insert(k, v);
    }
    pre.extend(cmd);
    let cwd = if isdir(&cwd) { cwd } else { util::home() };
    Ok(Launch { cmd: pre, env, cwd })
}

pub fn start_process(e: &Entry, s: &Settings, target: Option<&str>, extra: Option<&[String]>, tool: bool,
                     log_name: Option<&str>) -> Result<Child, LaunchError> {
    let l = build_command(e, s, target, extra, tool)?;
    // (its drive isn't connected: a new, empty prefix was made in its place, and the game started without its
    // saves and wrote new ones where the drive goes)
    if e.runner != "native" && e.last_played > 0 {
        let pfx = prefix_of(e, s);
        if !util::within(&pfx, &util::home()) && !isdir(&pfx) && !isdir(&util::dirname(&pfx)) {
            return Err(LaunchError(format!("Its prefix, with its saves, isn't there: {pfx}. Connect its drive, or pick another prefix in its settings.")));
        }
    }
    if e.runner == "proton" {
        fs::create_dir_all(prefix_of(e, s))?;
    } else if e.runner == "wine" {
        fs::create_dir_all(&l.env["WINEPREFIX"])?;
    }
    // (beside the last log, which stays until this start really runs, #957)
    // (no room for one, or a drive that can only be read: no reason for the game not to start)
    let log = store::new_log(log_name.unwrap_or(&e.id)).and_then(|mut log| {
        write!(log.file, "# {}\n# {}\n# in {}\n\n", util::ctime(util::now_secs()), util::shlex_join(&l.cmd), l.cwd)?;
        log.file.flush()?;
        Ok(log)
    });
    let log = match log {
        Ok(l) => l,
        Err(x) => {
            eprintln!("vessel: no log of {} this time: {x}", e.name);
            store::NewLog::nowhere()?
        }
    };
    let (out, err) = (log.file.try_clone()?, log.file.try_clone()?);
    let mut c = Command::new(&l.cmd[0]);
    c.args(&l.cmd[1..]).env_clear().envs(&l.env).current_dir(&l.cwd)
        .stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err));
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match c.spawn() {
        Ok(child) => {
            if let Err(x) = log.started() {
                eprintln!("vessel: the log of {} couldn't take its place: {x}", e.name);
            }
            Ok(child)
        }
        Err(x) => {
            let why = format!("{}: {x}", l.cmd[0]);
            log.failed(&why);
            Err(LaunchError(why))
        }
    }
}

/// the log of one run of a program that isn't in the library: a name of its own each time, so what one
/// run said is never taken for another's (#954). (Old ones go with the other old logs)
pub fn quick_log(e: &Entry) -> String {
    format!("{}-{}", e.id, util::random_hex(6))
}

/// (environment, wineserver) for wine tools (winetricks, wineserver -k) on the entry's prefix
pub fn wine_tool_env(e: &Entry, s: &Settings) -> (Env, String) {
    let mut env = host_env();
    let path = runner_path(e, s);
    let (wine, server);
    if e.runner == "proton" {
        wine = proton_bin(&path, "wine");
        server = proton_bin(&path, "wineserver");
        env.insert("WINEPREFIX".into(), join(&prefix_of(e, s), "pfx"));
    } else {
        wine = path.clone();
        let beside = join(&dirname(&path), "wineserver");
        server = if isfile(&beside) { beside } else { which("wineserver").unwrap_or_default() };
        env.insert("WINEPREFIX".into(), wine_prefix(e, s));
    }
    if !wine.is_empty() {
        env.insert("WINE".into(), wine.clone());
        let p = format!("{}:{}", dirname(&wine), env["PATH"]);
        env.insert("PATH".into(), p);
    }
    if !server.is_empty() {
        env.insert("WINESERVER".into(), server.clone());
    }
    (env, server)
}

pub fn kill_prefix(e: &Entry, s: &Settings) {
    if e.runner == "native" {
        return;
    }
    let (env, server) = wine_tool_env(e, s);
    if !server.is_empty() && isdir(&env["WINEPREFIX"]) {
        let _ = detach(&[server, "-k".into()], &env).map(reap);
    }
}

fn environ(pid: &str) -> Vec<Vec<u8>> {
    match fs::read(format!("/proc/{pid}/environ")) {
        Ok(b) => b.split(|c| *c == 0).map(|x| x.to_vec()).collect(),
        Err(_) => Vec::new(),
    }
}

/// does a process environment point into the prefix folder `root` (realpath, ending in /)?
fn in_prefix(env: &[Vec<u8>], root: &str) -> bool {
    for kv in env {
        for key in [&b"WINEPREFIX="[..], &b"STEAM_COMPAT_DATA_PATH="[..]] {
            if let Some(v) = kv.strip_prefix(key) {
                let v = String::from_utf8_lossy(v);
                if !v.is_empty() && format!("{}/", realpath(&v).trim_end_matches('/')).starts_with(root) {
                    return true;
                }
            }
        }
    }
    false
}

fn prefix_root(e: &Entry, s: &Settings) -> String {
    format!("{}/", realpath(&prefix_of(e, s)).trim_end_matches('/'))
}

/// do these two run in the same prefix folder?
pub fn same_prefix(a: &Entry, of_a: &Settings, b: &Entry, of_b: &Settings) -> bool {
    a.runner != "native" && b.runner != "native" && prefix_root(a, of_a) == prefix_root(b, of_b)
}

fn pids() -> Vec<String> {
    util::listdir("/proc").into_iter().filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).collect()
}

/// pids of what's running in the entry's prefix: its Windows programs, wineserver, Proton's script (from
/// their environment). Proton's waitforexitandrun waits for all of it to end first, so a run that crashed or
/// hung there kept every new start from loading
pub fn prefix_procs(e: &Entry, s: &Settings) -> Vec<i32> {
    if e.runner == "native" {
        return Vec::new();
    }
    let root = prefix_root(e, s);
    let me = std::process::id().to_string();
    pids().into_iter().filter(|d| *d != me && in_prefix(&environ(d), &root)).filter_map(|d| d.parse().ok()).collect()
}

/// is a program without a prefix running, whoever started it (a menu shortcut, a Vessel that has quit)? Its
/// output goes into its log
pub fn native_runs(e: &Entry) -> bool {
    e.runner == "native" && !e.id.is_empty() && pids().iter().filter_map(|p| p.parse().ok()).any(|p| log_owner(p).as_deref() == Some(e.id.as_str()))
}

/// who has a prefix in use
#[derive(Default)]
pub struct PrefixUse {
    /// other entries that run there (or left something behind)
    pub others: Vec<Entry>,
    /// nobody can say whose it is: the other entries with the same prefix
    pub maybe: Vec<Entry>,
}

/// what's running in the entry's prefix, if anything is
pub fn prefix_use(e: &Entry, s: &Settings) -> Option<PrefixUse> {
    let procs = prefix_procs(e, s);
    if procs.is_empty() {
        return None;
    }
    let mut ids: Vec<String> = procs.iter().filter_map(|p| log_owner(*p)).collect();
    ids.sort();
    ids.dedup();
    let own = ids.iter().any(|i| *i == e.id || (i == "quick" && e.id.starts_with("quick-")));
    let lib = store::library();
    let others: Vec<Entry> = lib.iter().filter(|x| x.id != e.id && ids.contains(&x.id)).cloned().collect();
    let root = prefix_root(e, s);
    let maybe = if own || !others.is_empty() { Vec::new() }
                else { lib.into_iter().filter(|x| x.id != e.id && x.runner != "native" && prefix_root(x, s) == root).collect() };
    Some(PrefixUse { others, maybe })
}

/// the entry a process was started for, whichever Vessel did: its output goes into that entry's log
fn log_owner(pid: i32) -> Option<String> {
    let logs = format!("{}/", realpath(&store::logs_dir()));
    ["1", "2"].iter().find_map(|fd| {
        let to = util::path_str(&fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok()?);
        let name = to.strip_prefix(&logs)?.strip_suffix(".log")?;
        // (a log that hasn't taken its place yet, store::new_log)
        let name = name.strip_suffix(".new").and_then(|n| n.rsplit_once('.')).map_or(name, |n| n.0);
        let name = name.strip_suffix("-tool").unwrap_or(name);
        // (a run of something outside the library: after its id come that run's own letters, #954)
        match name.strip_prefix("quick-").and_then(|r| r.split_once('-')) {
            Some((id, _)) => Some(format!("quick-{id}")),
            None => Some(name.to_string()),
        }
    })
}

/// waits up to `secs` for the entry's prefix to be free; false: something still runs in it
pub fn wait_free(e: &Entry, s: &Settings, secs: f64) -> bool {
    // (by a clock that only runs forward: the PC's own can be set while this waits, #919)
    let t0 = std::time::Instant::now();
    while !prefix_procs(e, s).is_empty() {
        if t0.elapsed().as_secs_f64() >= secs {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    true
}

/// stops everything in the entry's prefix (politely, then for good), waiting up to `wait` seconds
pub fn stop_prefix(e: &Entry, s: &Settings, wait: f64) {
    kill_prefix(e, s);
    for pid in prefix_procs(e, s) {
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_secs_f64() < wait && !prefix_procs(e, s).is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    for pid in prefix_procs(e, s) {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

/// Bedrock's socket, when this desktop is Bedrock (as `bedrock ipc` finds it)
fn bedrock_socket() -> Option<String> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let named = var("BEDROCK_SOCKET").or_else(|| {
        let display = var("WAYLAND_DISPLAY")?;
        Some(format!("{}/bedrock-{}.sock", var("XDG_RUNTIME_DIR")?, display.rsplit('/').next().unwrap_or(&display)))
    });
    named.filter(|p| util::exists(p))
}

/// the pids of the windows Bedrock has, asked at its socket; None when it doesn't answer (#939)
fn bedrock_window_pids(socket: &str) -> Option<Vec<i64>> {
    use std::io::{BufRead, Read};
    let mut s = std::os::unix::net::UnixStream::connect(socket).ok()?;
    let patience = Some(std::time::Duration::from_secs(2));
    s.set_read_timeout(patience).ok()?;
    s.set_write_timeout(patience).ok()?;
    s.write_all(b"{\"cmd\":\"windows\"}\n").ok()?;
    let mut line = String::new();
    std::io::BufReader::new(s).take(4 << 20).read_line(&mut line).ok()?;
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    Some(v.get("ok")?.as_array()?.iter().map(|w| w.get("pid").and_then(|p| p.as_i64()).unwrap_or(0)).collect())
}

/// the pids of the windows on screen, from the compositor (Hyprland, niri, Bedrock); None when it can't say
pub fn window_pids() -> Option<Vec<i64>> {
    let set = |k: &str| std::env::var(k).is_ok_and(|v| !v.is_empty());
    let (cmd, key): (&[&str], &str) = if set("HYPRLAND_INSTANCE_SIGNATURE") && which("hyprctl").is_some() {
        (&["hyprctl", "clients", "-j"], "pid")
    } else if set("NIRI_SOCKET") && which("niri").is_some() {
        (&["niri", "msg", "-j", "windows"], "pid")
    } else {
        return bedrock_window_pids(&bedrock_socket()?);
    };
    let (_, out) = output(cmd, 2)?;
    let v: serde_json::Value = serde_json::from_str(if out.trim().is_empty() { "[]" } else { &out }).ok()?;
    Some(v.as_array()?.iter().map(|c| c.get(key).and_then(|p| p.as_i64()).unwrap_or(0)).collect())
}

fn parents() -> HashMap<i64, i64> {
    let mut out = HashMap::new();
    for d in pids() {
        if let Ok(stat) = fs::read_to_string(format!("/proc/{d}/stat")) {
            if let Some(rest) = stat.rsplit_once(')').map(|x| x.1) {
                if let (Ok(pid), Some(Ok(pp))) = (d.parse::<i64>(), rest.split_whitespace().nth(1).map(|x| x.parse::<i64>())) {
                    out.insert(pid, pp);
                }
            }
        }
    }
    out
}

/// Some(true) once the entry's program shows a window (one of its prefix's, or a child of root_pid);
/// None when the compositor can't be asked
pub fn has_window(e: &Entry, root_pid: Option<u32>, s: &Settings) -> Option<bool> {
    Some(has_window_in(&window_pids()?, e, root_pid, s))
}

/// the same, among windows the compositor was already asked for (once for all that are starting, #922)
pub fn has_window_in(pids: &[i64], e: &Entry, root_pid: Option<u32>, s: &Settings) -> bool {
    if e.runner != "native" {
        let root = prefix_root(e, s);
        if pids.iter().any(|p| *p != 0 && in_prefix(&environ(&p.to_string()), &root)) {
            return true;
        }
    }
    if let Some(root_pid) = root_pid {
        let par = parents();
        for &p0 in pids {
            let mut p = p0;
            let mut seen = 0;
            while p != 0 && p != 1 && seen < 64 {
                if p == root_pid as i64 {
                    return true;
                }
                p = par.get(&p).copied().unwrap_or(0);
                seen += 1;
            }
        }
    }
    false
}

pub fn kill_group(pid: u32, sig: i32) {
    unsafe { libc::killpg(pid as i32, sig) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_says_which_windows_are_up() {
        use std::io::{BufRead, BufReader};
        let h = util::scratch::home();
        let path = join(&h.dir, "run/bedrock-test.sock");
        let l = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // (a compositor that isn't one: a list of windows, then an error)
        let server = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for answer in ["{\"ok\":[{\"id\":\"win-1\",\"pid\":4242,\"title\":\"A\"},{\"id\":\"win-2\",\"pid\":null}]}\n", "{\"err\":\"locked\"}\n"] {
                let (s, _) = l.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&s).read_line(&mut line).unwrap();
                asked.push(line);
                (&s).write_all(answer.as_bytes()).unwrap();
            }
            asked
        });
        assert_eq!(bedrock_window_pids(&path), Some(vec![4242, 0]));
        assert_eq!(bedrock_window_pids(&path), None);
        assert_eq!(server.join().unwrap(), ["{\"cmd\":\"windows\"}\n"; 2]);
        // (nobody there)
        assert_eq!(bedrock_window_pids(&join(&h.dir, "run/none.sock")), None);
    }

    #[test]
    fn launch_options() {
        let o = parse_launch_options("VAR=1 OTHER=2 gamescope -f -- %command% -vr").unwrap();
        assert_eq!(o.env, vec![("VAR".into(), "1".into()), ("OTHER".into(), "2".into())]);
        assert_eq!(o.pre, vec!["gamescope", "-f", "--"]);
        assert_eq!(o.args, vec!["-vr"]);
        let o = parse_launch_options("A=b -windowed -nointro").unwrap();
        assert_eq!(o.env.len(), 1);
        assert_eq!(o.args, vec!["-windowed", "-nointro"]);
    }

    fn entry(id: &str, prefix: &str) -> Entry {
        Entry { id: id.into(), name: id.into(), runner: "proton".into(), prefix: prefix.into(), ..Entry::new() }
    }

    /// something running in a prefix, its output going to `log` as a game's does
    fn runs(prefix: &str, log: &str) -> Child {
        fs::create_dir_all(store::logs_dir()).unwrap();
        let to = if log.is_empty() { Stdio::null() } else { fs::File::create(join(&store::logs_dir(), log)).unwrap().into() };
        let child = Command::new("sleep").arg("60").env("WINEPREFIX", join(prefix, "pfx")).stdout(to).spawn().unwrap();
        let pid = child.id().to_string();
        util::scratch::wait("sleep starts", || in_prefix(&environ(&pid), &format!("{prefix}/")) && fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "sleep"));
        child
    }

    #[test]
    fn who_is_in_the_prefix() {
        let h = util::scratch::home();
        let s = store::settings();
        let (shared, other) = (util::realpath(&h.dir) + "/shared", util::realpath(&h.dir) + "/other");
        fs::create_dir_all(join(&shared, "pfx")).unwrap();
        let (a, b, c) = (entry("a", &shared), entry("b", &(h.dir.clone() + "/shared")), entry("c", &other));
        for e in [&a, &b, &c] {
            store::put_entry(e).unwrap();
        }
        assert!(prefix_use(&b, &s).is_none());
        let ids = |l: &[Entry]| l.iter().map(|e| e.id.clone()).collect::<Vec<_>>().join(" ");
        // A runs (from a shortcut or the window, or it's a tool of its): playing B names A
        for log in ["a.log", "a-tool.log"] {
            let mut run = runs(&shared, log);
            let u = prefix_use(&b, &s).unwrap();
            assert_eq!((ids(&u.others).as_str(), u.maybe.len()), ("a", 0), "{log}");
            // for A itself it's A's own
            let u = prefix_use(&a, &s).unwrap();
            assert!(u.others.is_empty() && u.maybe.is_empty());
            assert!(prefix_use(&c, &s).is_none() && !wait_free(&b, &s, 0.0));
            run.kill().unwrap();
            run.wait().unwrap();
        }
        // nobody knows whose it is: the ones that share it are named
        let mut run = runs(&shared, "");
        let u = prefix_use(&b, &s).unwrap();
        assert_eq!((u.others.len(), ids(&u.maybe).as_str()), (0, "a"));
        run.kill().unwrap();
        run.wait().unwrap();
        assert!(wait_free(&b, &s, 0.0));
    }

    fn native(id: &str, exe: &str) -> Entry {
        Entry { id: id.into(), name: id.into(), runner: "native".into(), exe: exe.into(), ..Entry::new() }
    }

    #[test]
    fn a_program_named_from_another_folder_starts_where_it_is() {
        let h = util::scratch::home();
        let s = store::settings();
        // a script that isn't executable, named from the folder Vessel was started in
        let script = util::normpath(&util::scratch::put(&join(&h.dir, "games/demo.sh"), "exit 0\n"));
        let typed = format!("{}{}", "../".repeat(40), &script[1..]);
        assert!(isfile(&typed) && !typed.starts_with('/'));
        assert_eq!(program_path(&format!(" {typed} ")), script);
        let l = build_command(&native("g", &typed), &s, None, None, false).unwrap();
        assert_eq!((l.cmd, l.cwd), (vec!["sh".to_string(), script.clone()], dirname(&script)));
        // a command and its words stay as typed, ~ is written out
        assert_eq!(program_path("sh -c true"), "sh -c true");
        assert_eq!(program_path("sh"), "sh");
        assert_eq!(program_path("~/games/demo.sh"), join(&h.dir, "games/demo.sh"));
        assert_eq!(program_path(""), "");
    }

    #[test]
    fn a_start_folder_that_is_gone_is_said() {
        let h = util::scratch::home();
        let s = store::settings();
        let exe = util::normpath(&util::scratch::script(&join(&h.dir, "g/run"), "exit 0"));
        let mut e = Entry { cwd: util::normpath(&join(&h.dir, "drive/game")), ..native("g", &exe) };
        let err = build_command(&e, &s, None, None, false).err().unwrap().0;
        assert!(err.contains("isn't there") && err.contains(&e.cwd), "{err}");
        // (a tool run in its prefix isn't the game: that still starts)
        assert!(build_command(&e, &s, Some(&exe), Some(&[]), true).is_ok());
        // once it's back the game starts there; with none set, in its program's folder
        fs::create_dir_all(&e.cwd).unwrap();
        assert_eq!(build_command(&e, &s, None, None, false).unwrap().cwd, e.cwd);
        e.cwd.clear();
        assert_eq!(build_command(&e, &s, None, None, false).unwrap().cwd, dirname(&exe));
    }

    #[test]
    fn a_command_is_looked_for_where_the_game_runs() {
        let h = util::scratch::home();
        let s = store::settings();
        let tools = util::normpath(&join(&h.dir, "opt/tools"));
        util::scratch::script(&join(&tools, "mygame"), "exit 0");
        let mut e = native("g", "mygame --fast");
        let build = |e: &Entry| build_command(e, &s, None, None, false);
        assert_eq!(check_native(&e, &s), Err(NoCommand::Missing("mygame".into())));
        assert!(build(&e).is_err());
        // its own PATH, under Environment: found when saving and when starting
        e.env = format!("# its tools\nPATH={tools}:{}", host_env()["PATH"]);
        assert_eq!(check_native(&e, &s), Ok(()));
        let l = build(&e).unwrap();
        assert!(l.cmd == ["mygame", "--fast"] && l.env["PATH"].starts_with(&tools));
        // the launch options' PATH counts last, as it does in what the game gets
        e.args = "PATH=/nowhere %command%".into();
        assert!(check_native(&e, &s).is_err() && build(&e).is_err());
        // a path is looked for from the folder it starts in, both times
        e = native("g", "./mygame --fast");
        assert!(check_native(&e, &s).is_err() && build(&e).is_err());
        e.cwd = tools.clone();
        assert_eq!(check_native(&e, &s), Ok(()));
        assert_eq!(build(&e).unwrap().cmd, [join(&tools, "mygame"), "--fast".to_string()]);
        // a quote that isn't closed is said as that
        e.exe = "mygame 'oops".into();
        assert!(matches!(check_native(&e, &s), Err(NoCommand::Parse(_))));
        assert!(build(&e).err().unwrap().0.contains("doesn't parse"));
    }

    #[test]
    fn quoting_slips_are_named_by_their_field() {
        let h = util::scratch::home();
        let mut s = store::settings();
        assert!(parse_wrapper("gamescope -f --").is_ok());
        assert!(parse_wrapper("gamescope \"-f").err().unwrap().0.starts_with("The command prefix doesn't parse"));
        assert!(parse_vr_options("A=1 %command% -vr").is_ok());
        assert!(parse_vr_options("A='1 %command%").err().unwrap().0.starts_with("The VR launch options in Settings don't parse"));
        // (and that is what a VR game says when it can't start for them)
        s.vr_options = "A='1 %command%".into();
        let exe = util::scratch::script(&join(&h.dir, "g/run"), "exit 0");
        let e = Entry { vr: true, ..native("g", &exe) };
        assert!(build_command(&e, &s, None, None, false).err().unwrap().0.contains("VR launch options in Settings"));
    }

    #[test]
    fn a_start_that_never_runs_leaves_the_last_session_in_the_log() {
        let h = util::scratch::home();
        let s = store::settings();
        let exe = util::scratch::script(&join(&h.dir, "g/run"), "echo played");
        let e = native("g", &exe);
        start_process(&e, &s, None, None, false, None).unwrap().wait().unwrap();
        let log = join(&store::logs_dir(), "g.log");
        assert!(fs::read_to_string(&log).unwrap().ends_with("\n\nplayed\n"));
        // what runs it is gone: the log still has the last session, and why this start failed
        fs::write(&exe, "#!/nowhere/sh\n").unwrap();
        let err = start_process(&e, &s, None, None, false, None).err().unwrap().0;
        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("\nplayed\n") && text.ends_with(&format!("# It didn't start: {err}\n")), "{text}");
        assert_eq!(util::listdir(&store::logs_dir()), ["g.log"]);
    }

    #[test]
    fn each_quick_run_has_a_log_of_its_own() {
        let h = util::scratch::home();
        let s = store::settings();
        let pfx = util::realpath(&h.dir) + "/q";
        fs::create_dir_all(join(&pfx, "pfx")).unwrap();
        let (q, other) = (entry("quick-0123456789", &pfx), entry("quick-aaaaaaaaaa", &pfx));
        let (one, two) = (quick_log(&q), quick_log(&q));
        assert!(one != two && one.starts_with("quick-0123456789-"));
        // two runs write two files
        let exe = util::scratch::script(&join(&h.dir, "g/run"), "echo $1");
        for (name, word) in [(&one, "first"), (&two, "second")] {
            start_process(&native(&q.id, &exe), &s, None, Some(&[word.to_string()]), false, Some(name)).unwrap().wait().unwrap();
        }
        let said = |name: &str| fs::read_to_string(join(&store::logs_dir(), &format!("{name}.log"))).unwrap();
        assert!(said(&one).ends_with("first\n") && said(&two).ends_with("second\n"));
        // what still runs is known as its program's by its log, and not as another program's
        let mut run = runs(&pfx, &format!("{one}.log"));
        assert_eq!(log_owner(run.id() as i32).as_deref(), Some("quick-0123456789"));
        let u = prefix_use(&q, &s).unwrap();
        assert!(u.others.is_empty() && u.maybe.is_empty());
        store::put_entry(&entry("lib", &pfx)).unwrap();
        assert_eq!(prefix_use(&other, &s).unwrap().maybe.len(), 1);
        run.kill().unwrap();
        run.wait().unwrap();
    }

    #[test]
    fn a_window_is_found_among_pids_asked_for_once() {
        let h = util::scratch::home();
        let s = store::settings();
        let pfx = util::realpath(&h.dir) + "/p";
        fs::create_dir_all(join(&pfx, "pfx")).unwrap();
        let (mut a, mut b) = (runs(&pfx, ""), runs(&pfx, ""));
        let (me, kid) = (std::process::id(), a.id() as i64);
        let game = native("n", "");
        // the window of something it started; not another program's, not with no windows at all
        assert!(has_window_in(&[0, kid], &game, Some(me), &s));
        assert!(!has_window_in(&[0, kid], &game, Some(b.id()), &s));
        assert!(!has_window_in(&[], &game, Some(me), &s));
        // a window of its prefix, whoever started it
        assert!(has_window_in(&[kid], &entry("p", &pfx), None, &s));
        assert!(!has_window_in(&[kid], &entry("p", &(pfx.clone() + "2")), None, &s));
        for c in [&mut a, &mut b] {
            c.kill().unwrap();
            c.wait().unwrap();
        }
    }

    #[test]
    fn prefixes_that_must_stay() {
        let h = util::scratch::home();
        let s = store::settings();
        let dir = |p: &str| join(&h.dir, p);
        let e = entry("e", &dir("p/e"));
        fs::create_dir_all(&e.prefix).unwrap();
        std::os::unix::fs::symlink(&e.prefix, dir("link")).unwrap();
        assert!(prefix_deletable(&e, std::slice::from_ref(&e), &s).is_ok());
        assert!(prefix_deletable(&e, &[e.clone(), entry("x", &dir("p/e2"))], &s).is_ok());
        // another's: the same folder, the same through a link, one inside it, a program in it
        let inside = Entry { runner: "native".into(), exe: dir("p/e/pfx/drive_c/x.exe"), ..entry("x", "") };
        for x in [entry("x", &dir("p/e")), entry("x", &dir("link")), entry("x", &dir("p/e/more")), inside] {
            assert!(prefix_deletable(&e, &[x.clone()], &s).is_err(), "{x:?}");
        }
        // what Wine and Proton put there is no reason to keep it, anything else in it is
        for f in ["pfx/drive_c/x", "version", "pfx.lock", "user.reg", "tracked_files", "winetricks.log"] {
            util::scratch::put(&join(&e.prefix, f), "x");
        }
        assert!(prefix_deletable(&e, &[], &s).is_ok());
        util::scratch::put(&join(&e.prefix, "Photos/a.jpg"), "x");
        assert!(prefix_deletable(&e, &[], &s).unwrap_err().contains("Photos"));
        // home, all prefixes, the games folder, everything
        for p in [h.dir.clone(), dir("Games/Vessel/prefixes"), dir("Games"), "/".into()] {
            assert!(prefix_deletable(&entry("e", &p), &[], &s).is_err(), "{p}");
        }
    }

    #[test]
    fn what_it_really_runs_with() {
        let h = util::scratch::home();
        let s = store::settings();
        let mut e = Entry { runner: "wine".into(), version: join(&h.dir, "lutris/wine-ge-8/bin/wine"), ..entry("e", "") };
        // its Wine is gone and there's no other: a Proton that's there isn't what it runs with
        util::scratch::proton(&join(&proton_install_dir(), "GE-Proton11-9"));
        assert_eq!(runs_with(&e, &s), ("Wine: none installed".into(), "Can't run: wine-ge-8 isn't here".into()));
        // with another Wine, that one is named, and why
        let other = util::scratch::script(&join(&store::runners_dir(), "wine/wine-9/bin/wine"), "exit 0");
        assert_eq!(runs_with(&e, &s), ("Wine: wine-9".into(), "Its own version (wine-ge-8) is gone: this one runs it".into()));
        assert_eq!(runner_path(&e, &s), other);
        e.version = String::new();
        assert_eq!(runs_with(&e, &s), ("Wine: wine-9".into(), String::new()));
        e.runner = "proton".into();
        e.version = "/gone/GE-Proton10-1".into();
        assert_eq!(runs_with(&e, &s), ("Proton: GE-Proton11-9".into(), "Its own version (GE-Proton10-1) is gone: this one runs it".into()));
    }

    #[test]
    fn prefixes_are_written_down_before_their_folder_changes() {
        let h = util::scratch::home();
        let s = store::settings();
        let old = join(&s.prefix_root, "old-one");
        fs::create_dir_all(&old).unwrap();
        for (id, name) in [("a", "Old one"), ("b", "Never ran")] {
            store::put_entry(&Entry { name: name.into(), ..entry(id, "") }).unwrap();
        }
        keep_prefixes(&s).unwrap();
        store::save_settings(&[("prefix_root", join(&h.dir, "elsewhere").into())]).unwrap();
        let of = |id: &str| prefix_of(&store::get_entry(id).unwrap(), &store::settings());
        assert_eq!((of("a"), of("b")), (old, join(&h.dir, "elsewhere/never-ran")));
    }
}
