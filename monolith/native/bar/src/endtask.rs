//! End task (the dock's and the taskbar's app menu): the app's programs ended outright (SIGKILL),
//! not its windows asked to close. From each of its windows' process up to the app's own first
//! process (the same program, from the same install, or the Flatpak sandbox around it), then that
//! one and everything it started. Never the shell, the compositor, a terminal or a shell the app
//! was started from, nor anyone else's processes.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
struct Proc { ppid: i32, uid: u32, exe: String, comm: String }

/// (no /proc, as on OpenBSD: ps says the same, the program's path from its first word when it's one)
#[cfg(not(target_os = "linux"))]
fn procs() -> HashMap<i32, Proc> {
    let mut out = HashMap::new();
    let Ok(o) = std::process::Command::new("ps").args(["-axww", "-o", "pid=,ppid=,uid=,comm=,args="]).output() else { return out };
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        let mut w = l.split_whitespace();
        let (Some(pid), Some(ppid), Some(uid), Some(comm)) = (w.next().and_then(|x| x.parse().ok()), w.next().and_then(|x| x.parse().ok()), w.next().and_then(|x| x.parse().ok()), w.next()) else { continue };
        let exe = w.next().filter(|a| a.starts_with('/')).unwrap_or("").to_string();
        out.insert(pid, Proc { ppid, uid, exe, comm: comm.to_string() });
    }
    out
}

#[cfg(target_os = "linux")]
fn procs() -> HashMap<i32, Proc> {
    let mut out = HashMap::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        // (its name is in brackets and may hold spaces: what's after the last ')')
        let Some(close) = stat.rfind(')') else { continue };
        let comm = stat[stat.find('(').map_or(0, |i| i + 1)..close].to_string();
        let ppid = stat[close + 1..].split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let uid = std::fs::metadata(format!("/proc/{pid}")).map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(u32::MAX);
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string()).unwrap_or_default();
        out.insert(pid, Proc { ppid, uid, exe, comm });
    }
    out
}

/// programs a window's app is never climbed into (what it was started from)
const KEEP: &[&str] = &["systemd", "init", "dbus-daemon", "dbus-broker", "Hyprland", "niri", "mango", "sway", "kwin_wayland", "gamescope", "monolith-bar", "quickshell",
    "bash", "sh", "zsh", "fish", "dash", "nu", "kitty", "foot", "alacritty", "wezterm", "wezterm-gui", "konsole", "gnome-terminal-", "ghostty", "xterm", "tmux: server", "screen",
    "sudo", "doas", "login", "sshd", "uwsm", "start-hyprland", "dbus-run-session", "flatpak-portal", "xdg-desktop-portal", "gamemoded", "pipewire", "wireplumber"];

/// folders where unrelated programs live side by side: sharing one says nothing
fn generic(dir: &str, home: &str) -> bool {
    let d = dir.trim_end_matches('/');
    ["", "/usr", "/usr/bin", "/usr/sbin", "/usr/local", "/usr/local/bin", "/bin", "/sbin", "/usr/lib", "/usr/lib64", "/usr/libexec", "/usr/share", "/opt", "/app", "/app/bin", "/nix/store"].contains(&d)
        || d == home || [".local", ".local/bin", ".local/share", ".local/lib", ".cargo/bin", "Applications", "Appimages", "bin", ".var", ".var/app"].iter().any(|s| d == format!("{home}/{s}"))
}
/// the folder two programs share (their paths' common start, whole folders)
fn shared_dir(a: &str, b: &str) -> String {
    let (pa, pb): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
    let n = pa.iter().zip(&pb).take_while(|(x, y)| x == y).count();
    // (never the program's own name: up to its folder)
    pa[..n.min(pa.len().saturating_sub(1)).min(pb.len().saturating_sub(1))].join("/")
}

/// the same app as its child: the same program, from the same install, or the sandbox around it
fn same_app(child: &Proc, parent: &Proc, home: &str) -> bool {
    if parent.comm == "bwrap" || parent.exe.ends_with("/bwrap") { return true; }
    if parent.exe.is_empty() || child.exe.is_empty() { return false; }
    if parent.exe == child.exe { return true; }
    let d = shared_dir(&child.exe, &parent.exe);
    // (deep enough to be the app's own folder: /usr/lib/firefox, ~/.local/share/Steam)
    !generic(&d, home) && d.matches('/').count() >= 2
}

/// what's ended for windows of these processes: each app's root and all it started
fn targets(pids: &[i32], all: &HashMap<i32, Proc>, me: i32, uid: u32, home: &str) -> Vec<i32> {
    // (the shell and everything above it: never)
    let mut ours = HashSet::new();
    let mut p = me;
    while p > 0 && ours.insert(p) { p = all.get(&p).map_or(0, |x| x.ppid); }
    let mut kids: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, x) in all { kids.entry(x.ppid).or_default().push(*pid); }
    let mut out: Vec<i32> = Vec::new();
    let mut seen = HashSet::new();
    for &w in pids {
        let Some(mut cur) = all.get(&w).filter(|x| x.uid == uid).map(|_| w) else { continue };
        if ours.contains(&cur) || cur <= 1 { continue; }
        // up to the app's first process
        loop {
            let (Some(c), Some(pp)) = (all.get(&cur), all.get(&cur).and_then(|c| all.get(&c.ppid))) else { break };
            let parent = c.ppid;
            // (a game Steam started: Steam isn't part of it)
            if c.comm == "reaper" && c.exe.contains("/Steam/") || pp.comm == "steam" && c.exe.contains("/steamapps/") { break; }
            if parent <= 1 || ours.contains(&parent) || pp.uid != uid || KEEP.contains(&pp.comm.as_str()) || !same_app(c, pp, home) { break; }
            cur = parent;
        }
        // that one and everything below it
        let mut stack = vec![cur];
        while let Some(p) = stack.pop() {
            if !seen.insert(p) || ours.contains(&p) { continue; }
            if all.get(&p).is_some_and(|x| x.uid == uid) { out.push(p); }
            if let Some(k) = kids.get(&p) { stack.extend(k); }
        }
    }
    out
}

/// these windows (ids as the shell keeps them) and each one's process, as the compositor says
fn pids_of(wins: &[u64]) -> Vec<(u64, i32)> {
    let ask = |cmd: &[&str]| std::process::Command::new(cmd[0]).args(&cmd[1..]).output().ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
    let one = |f: fn(&[u64]) -> Vec<(u64, i32)>| f(wins);
    let mut out: Vec<(u64, i32)> = Vec::new();
    if crate::hypr::here() {
        for c in ask(&["hyprctl", "clients", "-j"]).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let a = c["address"].as_str().and_then(|a| u64::from_str_radix(a.trim_start_matches("0x"), 16).ok());
            if let (Some(a), Some(p)) = (a.filter(|a| wins.contains(a)), c["pid"].as_i64()) { out.push((a, p as i32)); }
        }
    } else if crate::mango::here() {
        out = one(crate::mango::window_pids);
    } else if crate::drift::here() {
        out = one(crate::drift::window_pids);
    } else if crate::sway::here() {
        out = one(crate::sway::window_pids);
    } else if crate::umbriel::here() {
        out = one(crate::umbriel::window_pids);
    } else {
        for c in ask(&["niri", "msg", "-j", "windows"]).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            if let (Some(i), Some(p)) = (c["id"].as_u64().filter(|i| wins.contains(i)), c["pid"].as_i64()) { out.push((i, p as i32)); }
        }
    }
    out.retain(|p| p.1 > 1);
    out
}
fn window_pids(wins: &[u64]) -> Vec<i32> { pids_of(wins).into_iter().map(|p| p.1).collect() }

/// each window's app: its processes and their memory (winmem.rs)
pub fn uses(wins: &[u64]) -> HashMap<u64, crate::winmem::Use> {
    let all = procs();
    let home = std::env::var("HOME").unwrap_or_default();
    let uid = unsafe { libc::getuid() };
    let reach: HashMap<u64, Vec<i32>> = pids_of(wins).into_iter().map(|(w, p)| (w, targets(&[p], &all, std::process::id() as i32, uid, &home))).collect();
    let mut had: HashMap<i32, u64> = HashMap::new();
    crate::winmem::own(&reach).into_iter().map(|(w, pids)| {
        let bytes = pids.iter().map(|p| *had.entry(*p).or_insert_with(|| memory(*p))).sum();
        (w, crate::winmem::Use { bytes, pids })
    }).collect()
}

/// a process's share of the memory (what others use too: only its part of that)
#[cfg(target_os = "linux")]
fn memory(pid: i32) -> u64 {
    let kb = |t: &str, k: &str| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok());
    if let Some(p) = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok().and_then(|t| Some(kb(&t, "Pss:")? + kb(&t, "SwapPss:").unwrap_or(0))) { return p * 1024; }
    // (one that doesn't let itself be read so: what's in memory, less what it shares)
    let s = std::fs::read_to_string(format!("/proc/{pid}/statm")).unwrap_or_default();
    let mut n = s.split_whitespace().skip(1).filter_map(|x| x.parse::<u64>().ok());
    let (all, shared) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
    all.saturating_sub(shared) * unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64
}
#[cfg(not(target_os = "linux"))]
fn memory(pid: i32) -> u64 {
    std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok()).unwrap_or(0) * 1024
}

/// these processes asked to end, and after three seconds made to (those still the same ones)
pub fn end_softly(pids: Vec<i32>) {
    std::thread::spawn(move || {
        let (was, me) = (procs(), std::process::id() as i32);
        let list: Vec<i32> = pids.into_iter().filter(|p| *p > 1 && *p != me && was.contains_key(p)).collect();
        for p in &list { unsafe { libc::kill(*p, libc::SIGTERM); } }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if list.iter().all(|p| unsafe { libc::kill(*p, 0) } != 0) { return; }
        }
        let now = procs();
        for p in &list { if now.get(p).is_some_and(|x| was.get(p).is_some_and(|w| w.exe == x.exe && w.comm == x.comm)) { unsafe { libc::kill(*p, libc::SIGKILL); } } }
    });
}

/// these windows' app ended (on a thread: /proc read, the compositor asked); how many processes
pub fn end(wins: Vec<u64>) {
    std::thread::spawn(move || {
        let pids = window_pids(&wins);
        if pids.is_empty() { return; }
        let all = procs();
        let home = std::env::var("HOME").unwrap_or_default();
        let uid = unsafe { libc::getuid() };
        let list = targets(&pids, &all, std::process::id() as i32, uid, &home);
        // (stopped first, so nothing restarts what's ended a moment before it is itself)
        for p in &list { unsafe { libc::kill(*p, libc::SIGSTOP); } }
        for p in &list { unsafe { libc::kill(*p, libc::SIGKILL); } }
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("end task: windows {wins:?} pids {pids:?} ended {list:?}"); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(ppid: i32, exe: &str, comm: &str) -> Proc { Proc { ppid, uid: 1000, exe: exe.into(), comm: comm.into() } }

    #[test]
    fn ends_the_whole_app_not_what_started_it() {
        let h = "/home/u";
        let mut all = HashMap::new();
        all.insert(1, pr(0, "/usr/lib/systemd/systemd", "systemd"));
        all.insert(10, pr(1, "/usr/bin/Hyprland", "Hyprland"));
        all.insert(20, pr(10, "/home/u/.local/bin/monolith-bar", "monolith-bar"));
        // Steam: started by the shell; its window is a helper's
        all.insert(30, pr(20, "/home/u/.local/share/Steam/ubuntu12_32/steam", "steam"));
        all.insert(31, pr(30, "/home/u/.local/share/Steam/ubuntu12_64/steamwebhelper", "steamwebhelper"));
        all.insert(32, pr(31, "/home/u/.local/share/Steam/ubuntu12_64/steamwebhelper", "steamwebhelper"));
        // a game Steam started: part of it too
        all.insert(33, pr(30, "/home/u/.local/share/Steam/steamapps/common/G/game", "game"));
        all.insert(35, pr(30, "/home/u/.local/share/Steam/ubuntu12_32/reaper", "reaper"));
        all.insert(36, pr(35, "/home/u/.local/share/Steam/steamapps/common/H/h", "h"));
        // an app started from a terminal: the terminal stays
        all.insert(40, pr(10, "/usr/bin/kitty", "kitty"));
        all.insert(41, pr(40, "/usr/bin/fish", "fish"));
        all.insert(42, pr(41, "/usr/bin/mpv", "mpv"));
        // a Flatpak: the sandbox goes with it
        all.insert(50, pr(20, "/usr/bin/bwrap", "bwrap"));
        all.insert(51, pr(50, "/usr/bin/bwrap", "bwrap"));
        all.insert(52, pr(51, "/app/bin/vesktop", "vesktop"));
        // someone else's
        all.insert(60, Proc { ppid: 42, uid: 0, exe: "/usr/bin/x".into(), comm: "x".into() });
        let mut t = targets(&[32], &all, 20, 1000, h); t.sort();
        assert_eq!(t, vec![30, 31, 32, 33, 35, 36]);
        // (the game itself: Steam stays)
        assert_eq!(targets(&[33], &all, 20, 1000, h), vec![33]);
        let mut t = targets(&[36], &all, 20, 1000, h); t.sort();
        assert_eq!(t, vec![35, 36]);
        let mut t = targets(&[42], &all, 20, 1000, h); t.sort();
        assert_eq!(t, vec![42]);
        let mut t = targets(&[52], &all, 20, 1000, h); t.sort();
        assert_eq!(t, vec![50, 51, 52]);
        // (the shell itself, or the compositor: never)
        assert!(targets(&[20], &all, 20, 1000, h).is_empty());
        assert!(targets(&[10], &all, 20, 1000, h).is_empty());
    }
}
