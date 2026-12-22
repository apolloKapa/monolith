//! Folders kept in git: each file's state (changed, new, …) as a small badge, the branch in the
//! status bar, and the usual commands from the menu (as Thunar's git plugin). The state is read
//! on a thread; commands run as jobs, never asking for a password (GIT_TERMINAL_PROMPT=0).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use crate::i18n::{tr, trf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Changed,
    Added,
    New,
    Deleted,
    Conflict,
}

impl State {
    pub fn says(self) -> &'static str {
        match self {
            State::Changed => tr("Changed (git)"),
            State::Added => tr("Added, not committed (git)"),
            State::New => tr("New, not in git"),
            State::Deleted => tr("Deleted (git)"),
            State::Conflict => tr("In conflict (git)"),
        }
    }
    pub fn colour(self) -> egui::Color32 {
        match self {
            State::Changed => egui::Color32::from_rgb(255, 167, 38),
            State::Added => egui::Color32::from_rgb(102, 187, 106),
            State::New => egui::Color32::from_rgb(120, 144, 156),
            State::Deleted | State::Conflict => egui::Color32::from_rgb(239, 83, 80),
        }
    }
    pub fn letter(self) -> &'static str {
        match self {
            State::Changed => "M",
            State::Added => "A",
            State::New => "?",
            State::Deleted => "D",
            State::Conflict => "!",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Repo {
    pub root: PathBuf,
    pub branch: String,
    /// files by their whole path; folders get the state of what changed inside them
    pub states: HashMap<PathBuf, State>,
    pub changed: usize,
    /// the files themselves (no folders), and whether each is added (staged) already: what a
    /// commit takes (#259)
    pub files: Vec<(PathBuf, State, bool)>,
    /// the renamed ones: (its name now, its old one)
    pub renamed: Vec<(PathBuf, PathBuf)>,
}

/// git's settings that make it run a program: never taken from a folder Strata is only showing
/// (no repo's own fsmonitor, no bare repo found by just being inside it). And names as they are,
/// never patterns: taking back "take?.txt" took back "take1.txt" too (#802)
const SAFE: [&str; 7] = ["-c", "core.fsmonitor=false", "-c", "safe.bareRepository=explicit", "-c", "core.untrackedCache=false", "--literal-pathspecs"];

pub fn git(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.args(SAFE).arg("-C").arg(dir).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::null());
    c
}

/// A repo whose own settings (its .git/config, what that includes) name a program for git to run:
/// a filter, a pager, hooks somewhere else, an alias that runs a shell… Such a repo can come from
/// anywhere (an archive, a USB stick, a share) and only showing its folder ran `git status` there,
/// which runs its filters (and its fsmonitor): code run by opening a folder. Strata leaves it alone:
/// no badges, no git menu. (Reading the settings runs nothing.)
pub fn risky(root: &Path) -> bool {
    let Some(out) = crate::util::output_within(git(root).args(["config", "--list", "--includes", "--show-scope"]).stderr(Stdio::null()), std::time::Duration::from_secs(10)) else { return true };
    if !out.status.success() {
        return true;
    }
    risky_settings(&String::from_utf8_lossy(&out.stdout))
}

/// `git config --list --show-scope`'s lines: whether the repo's own ones run anything
fn risky_settings(listed: &str) -> bool {
    listed.lines().any(|l| {
        let Some((scope, kv)) = l.split_once('\t') else { return false };
        if scope != "local" && scope != "worktree" {
            return false;
        }
        let (key, value) = kv.split_once('=').unwrap_or((kv, ""));
        let key = key.to_ascii_lowercase();
        let part = |k: &str| key.split('.').next_back() == Some(k);
        value.trim_start().starts_with('!')
            || ["filter.", "alias.", "credential.", "include.", "includeif.", "pager.", "gpg.", "browser.", "difftool.", "mergetool.", "core.fsmonitor", "core.pager", "core.hookspath", "core.sshcommand", "core.editor", "core.askpass", "core.worktree", "core.gitproxy", "diff.external", "sequence.editor", "web.browser", "uploadpack.", "ssh."]
                .iter()
                .any(|p| key.starts_with(p))
            || (key.starts_with("diff.") && (part("textconv") || part("command")))
            || (key.starts_with("merge.") && part("driver"))
            || (key.starts_with("remote.") && (part("uploadpack") || part("receivepack") || part("proxy")))
            || (key.starts_with("submodule.") && part("update"))
    })
}

/// the repo a folder is in, with what changed (None: not in one, no git, or one whose settings run
/// programs: risky)
pub fn read(dir: &Path) -> Option<Repo> {
    let out = crate::util::output_within(git(dir).args(["rev-parse", "--show-toplevel"]).stderr(Stdio::null()), std::time::Duration::from_secs(10)).filter(|o| o.status.success())?;
    // (its name as it is, only the line's end off: "project " was read as "project", and its
    // neighbour got the commands (#804))
    let root = PathBuf::from(bytes(out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout)));
    let real = std::fs::canonicalize(dir).ok()?;
    if !std::fs::canonicalize(&root).is_ok_and(|r| real.starts_with(r)) {
        return None;
    }
    if risky(&root) {
        return None;
    }
    let mut st = git(&root);
    st.args(["status", "--porcelain=v1", "-z", "--branch", "--untracked-files=all", "--ignore-submodules=all"]).stderr(Stdio::null());
    // (the badges: a repository that never answers (a dead network drive) isn't waited for for ever)
    let st = crate::util::output_within(&mut st, std::time::Duration::from_secs(30)).filter(|o| o.status.success())?;
    Some(parse(&root, &st.stdout))
}

fn bytes(b: &[u8]) -> std::ffi::OsString {
    std::os::unix::ffi::OsStringExt::from_vec(b.to_vec())
}

fn parse(root: &Path, out: &[u8]) -> Repo {
    let mut repo = Repo { root: root.to_path_buf(), ..Default::default() };
    let mut parts = out.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(p) = parts.next() {
        if let Some(b) = p.strip_prefix(b"## ") {
            let b = &*String::from_utf8_lossy(b);
            repo.branch = b.split("...").next().unwrap_or(b).trim_start_matches("No commits yet on ").to_string();
            continue;
        }
        if p.len() < 4 {
            continue;
        }
        let (x, y) = (p[0], p[1]);
        let path = root.join(bytes(&p[3..]));
        // (a rename: its old name comes next)
        if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            let old = parts.next();
            if let Some(old) = old.filter(|_| x != b'C' && y != b'C') {
                repo.renamed.push((path.clone(), root.join(bytes(old))));
            }
        }
        let state = match (x, y) {
            (b'?', b'?') => State::New,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => State::Conflict,
            (b'D', _) | (_, b'D') => State::Deleted,
            (b'A', b' ') => State::Added,
            _ => State::Changed,
        };
        repo.changed += 1;
        repo.files.push((path.clone(), state, x != b' ' && x != b'?'));
        // (the folders up to the repo's top: changed inside; a conflict shows over anything else,
        // whichever git said first (#260))
        let mut up = path.parent();
        while let Some(d) = up {
            if !d.starts_with(root) || d == root {
                break;
            }
            let e = repo.states.entry(d.to_path_buf()).or_insert(state);
            if state == State::Conflict {
                *e = State::Conflict;
            } else if *e == State::New && state != State::New {
                *e = State::Changed;
            }
            up = d.parent();
        }
        repo.states.insert(path, state);
    }
    repo
}

/// the repos of the folders on show, read on a thread as they are asked for
pub struct Repos {
    pub by_dir: HashMap<PathBuf, Option<Repo>>,
    asked: HashSet<PathBuf>,
    /// asked for afresh while being read: read again once that is in, so a change isn't lost to
    /// an older reading (#261)
    again: HashSet<PathBuf>,
    /// how many times each folder was asked for and read: a commit waits for a reading begun after
    /// its question was asked (#806)
    begun: HashMap<PathBuf, u64>,
    read: HashMap<PathBuf, u64>,
    tx: Sender<(PathBuf, Option<Repo>)>,
    rx: Receiver<(PathBuf, Option<Repo>)>,
    ctx: egui::Context,
}

impl Repos {
    pub fn new(ctx: &egui::Context) -> Repos {
        let (tx, rx) = channel();
        Repos { by_dir: HashMap::new(), asked: HashSet::new(), again: HashSet::new(), begun: HashMap::new(), read: HashMap::new(), tx, rx, ctx: ctx.clone() }
    }

    /// the folder's repo (read again when `fresh`)
    pub fn ask(&mut self, dir: &Path, fresh: bool) {
        if fresh && self.asked.contains(dir) {
            self.again.insert(dir.to_path_buf());
            return;
        }
        if !crate::util::has("git") || (!fresh && (self.by_dir.contains_key(dir) || self.asked.contains(dir))) {
            return;
        }
        self.asked.insert(dir.to_path_buf());
        *self.begun.entry(dir.to_path_buf()).or_default() += 1;
        let (tx, d, ctx) = (self.tx.clone(), dir.to_path_buf(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = read(&d);
            let _ = tx.send((d, r));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        while let Ok((d, r)) = self.rx.try_recv() {
            self.asked.remove(&d);
            self.read.insert(d.clone(), self.begun.get(&d).copied().unwrap_or(0));
            if self.again.remove(&d) {
                self.ask(&d, true);
            }
            self.by_dir.insert(d, r);
        }
    }

    /// read afresh from now; the number `read_since` waits for
    pub fn ask_now(&mut self, dir: &Path) -> u64 {
        self.ask(dir, true);
        self.begun.get(dir).copied().unwrap_or(0) + self.again.contains(dir) as u64
    }

    pub fn read_since(&self, dir: &Path, n: u64) -> bool {
        self.read.get(dir).is_some_and(|r| *r >= n)
    }

    pub fn of(&self, dir: &Path) -> Option<&Repo> {
        self.by_dir.get(dir).and_then(|r| r.as_ref())
    }

    pub fn state(&self, dir: &Path, path: &Path) -> Option<State> {
        self.of(dir).and_then(|r| r.states.get(path).copied())
    }
}

/// the paths as git is given them: from the repo's top, as they are
fn rel(root: &Path, ps: &[PathBuf]) -> Vec<OsString> {
    ps.iter().map(|p| p.strip_prefix(root).unwrap_or(p).as_os_str().to_owned()).map(|r| if r.is_empty() { ".".into() } else { r }).collect()
}

/// the files two changes met in and nobody settled yet, under these (none: anywhere)
fn unsettled(root: &Path, under: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let out = git(root).args(["ls-files", "-u", "-z", "--"]).args(rel(root, under)).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(tr("Couldn't ask git what is still in conflict").into());
    }
    let mut v: Vec<PathBuf> = out.stdout.split(|b| *b == 0).filter_map(|l| l.iter().position(|b| *b == b'\t').map(|t| root.join(bytes(&l[t + 1..])))).collect();
    v.dedup();
    Ok(v)
}

/// whether a file still has the marks git leaves where two changes met
fn has_marks(p: &Path) -> bool {
    std::fs::read(p).is_ok_and(|t| {
        let at = |m: &[u8]| t.split(|b| *b == b'\n').any(|l| l.starts_with(m));
        at(b"<<<<<<< ") && at(b">>>>>>> ")
    })
}

fn named(ps: &[PathBuf]) -> String {
    let n: Vec<String> = ps.iter().take(3).map(|p| format!("“{}”", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).collect();
    if ps.len() > 3 { trf("{} and {} more", &[&(n.join(", ")), &(ps.len() - 3)]) } else { n.join(", ") }
}

/// the git commands the menu has
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Add(Vec<PathBuf>),
    /// commit what was added (everything changed first, when `all`)
    Commit { message: String, all: bool },
    Pull,
    Push,
    /// changes taken back to the last commit (asked first)
    Restore(Vec<PathBuf>),
}

impl Cmd {
    pub fn title(&self) -> &'static str {
        match self {
            Cmd::Add(_) => tr("Adding to git"),
            Cmd::Commit { .. } => tr("Committing"),
            Cmd::Pull => tr("Pulling"),
            Cmd::Push => tr("Pushing"),
            Cmd::Restore(_) => tr("Taking the changes back"),
        }
    }

    pub fn argv(&self, root: &Path) -> Vec<Vec<OsString>> {
        let v = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        match self {
            Cmd::Add(ps) => vec![[v(&["add", "--"]), rel(root, ps)].concat()],
            Cmd::Commit { message, all } => {
                let mut out = Vec::new();
                if *all {
                    out.push(v(&["add", "--all"]));
                }
                out.push(vec!["commit".into(), "-m".into(), message.into()]);
                out
            }
            Cmd::Pull => vec![v(&["pull", "--ff-only"])],
            Cmd::Push => vec![v(&["push"])],
            // (run in its own steps: restore_keeping_new)
            Cmd::Restore(ps) => vec![[v(&["restore", "--staged", "--"]), rel(root, ps)].concat()],
        }
    }
}

/// a git command as a job
pub fn start(ctx: &egui::Context, root: PathBuf, cmd: Cmd) -> crate::ops::JobRef {
    crate::ops::spawn(cmd.title(), ctx, move |job| {
        if risky(&root) {
            return Err(tr("This repository's own settings run programs: Strata leaves it alone").into());
        }
        if let Cmd::Restore(ps) = &cmd {
            return restore_keeping_new(job, &root, ps);
        }
        // (adding everything settles a conflict as it stands, git's marks in the text and all:
        // each one is settled on purpose first (#803))
        match &cmd {
            Cmd::Commit { .. } => {
                let v = unsettled(&root, &[])?;
                if !v.is_empty() {
                    return Err(trf("Still in conflict: {}. Settle each one, then Add to the next commit", &[&(named(&v))]));
                }
            }
            Cmd::Add(ps) => {
                let v: Vec<PathBuf> = unsettled(&root, ps)?.into_iter().filter(|p| has_marks(p)).collect();
                if !v.is_empty() {
                    return Err(trf("The marks git left (<<<<<<<) are still in {}", &[&named(&v)]));
                }
            }
            _ => {}
        }
        for args in cmd.argv(&root) {
            let mut c = git(&root);
            c.args(&args);
            crate::ops::run(job, &mut c, |l| job.note(l)).map_err(|e| {
                if e.contains("could not read Username") || e.contains("terminal prompts disabled") {
                    tr("Git wants a password here: use a terminal (or an SSH key)").to_string()
                } else {
                    e
                }
            })?;
        }
        Ok(())
    })
}

/// changes taken back to the last commit, new files kept: first taken out of what is to be
/// committed (an added file stays on the disk, untracked), then the tracked ones put back as the
/// commit has them. `restore --source=HEAD --worktree` deleted a newly added file, which the
/// question promises to leave alone (#257)
fn restore_keeping_new(job: &crate::ops::Job, root: &Path, ps: &[PathBuf]) -> Result<(), String> {
    // (a renamed one: its old name comes back as well, or it stayed "to be deleted" (#805))
    let st = git(root).args(["status", "--porcelain=v1", "-z", "--untracked-files=no", "--ignore-submodules=all"]).stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).ok_or(tr("Couldn't ask git what changed"))?;
    let mut all = ps.to_vec();
    all.extend(parse(root, &st.stdout).renamed.into_iter().filter(|(now, _)| ps.iter().any(|p| now.starts_with(p))).map(|r| r.1));
    let rel = rel(root, &all);
    let mut c = git(root);
    c.args(["restore", "--staged", "--"]).args(&rel);
    crate::ops::run(job, &mut c, |l| job.note(l))?;
    // (only what git still knows (tracked) is put back: an untracked one alone matched nothing)
    let out = git(root).args(["ls-files", "-z", "--"]).args(&rel).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
    let tracked: Vec<PathBuf> = out.stdout.split(|b| *b == 0).filter(|x| !x.is_empty()).map(|x| PathBuf::from(bytes(x))).collect();
    let keep: Vec<&OsString> = rel.iter().filter(|r| r.as_os_str() == "." || tracked.iter().any(|t| t.starts_with(r))).collect();
    if keep.is_empty() {
        return Ok(());
    }
    let mut c = git(root);
    c.args(["restore", "--worktree", "--"]).args(keep);
    crate::ops::run(job, &mut c, |l| job.note(l))
}

/// a terminal showing a git command's output, kept open until Enter
pub fn in_terminal(root: &Path, args: &str) -> Result<(), String> {
    let mut argv = crate::open::terminal_argv();
    if argv.is_empty() {
        return Err(tr("No terminal found").into());
    }
    if risky(root) {
        return Err(tr("This repository's own settings run programs: Strata leaves it alone").into());
    }
    let script = format!("cd {} && git {} {args}; printf '\\n%s' {}; read x", crate::util::shell_quote(&root.to_string_lossy()), SAFE.join(" "), crate::util::shell_quote(tr("(Enter closes this)")));
    argv.extend(["sh".to_string(), "-c".to_string(), script]);
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]);
    crate::util::spawn_detached(&mut c).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_read() {
        let out = b"## main...origin/main [ahead 1]\0 M src/a.rs\0?? notes/new.txt\0A  b.rs\0R  c.rs\0old.rs\0UU d.rs\0";
        let r = parse(Path::new("/r"), out);
        assert_eq!(r.branch, "main");
        assert_eq!(r.states.get(Path::new("/r/src/a.rs")), Some(&State::Changed));
        assert_eq!(r.states.get(Path::new("/r/src")), Some(&State::Changed));
        assert_eq!(r.states.get(Path::new("/r/notes")), Some(&State::New));
        assert_eq!(r.states.get(Path::new("/r/b.rs")), Some(&State::Added));
        assert_eq!(r.states.get(Path::new("/r/c.rs")), Some(&State::Changed));
        assert!(!r.states.contains_key(Path::new("/r/old.rs")));
        assert_eq!(r.states.get(Path::new("/r/d.rs")), Some(&State::Conflict));
        assert_eq!(r.changed, 5);
        // (what a commit of only the added ones takes (#259))
        let staged: Vec<_> = r.files.iter().filter(|f| f.2).map(|f| f.0.clone()).collect();
        assert_eq!(staged, [PathBuf::from("/r/b.rs"), PathBuf::from("/r/c.rs"), PathBuf::from("/r/d.rs")]);
        // (a conflict after a change in the same folder still shows on the folder (#260))
        let r = parse(Path::new("/r"), b" M f/a.rs UU f/b.rs ");
        assert_eq!(r.states.get(Path::new("/r/f")), Some(&State::Conflict));
    }

    #[test]
    fn settings_that_run_programs_are_seen() {
        assert!(!risky_settings("system\tfilter.lfs.clean=git-lfs clean -- %f\nglobal\talias.st=!git status\nlocal\tcore.bare=false\nlocal\tremote.origin.url=https://x\nlocal\tbranch.main.remote=origin\ncommand\tcore.fsmonitor=false"), "yours and Strata's own settings are fine");
        for bad in ["local\tcore.fsmonitor=sh -c 'touch x'", "local\tfilter.x.clean=evil", "local\tFilter.X.Process=evil", "local\talias.st=!sh", "local\tcore.pager=evil", "local\tcore.hooksPath=/x", "worktree\tdiff.x.textconv=evil", "local\tremote.o.uploadpack=evil", "local\tinclude.path=../evil", "local\tsubmodule.s.update=!evil", "local\tsomething.else=!evil"] {
            assert!(risky_settings(bad), "{bad}");
        }
    }

    /// a repo from an archive or a stick whose settings run a program: showing its folder runs nothing
    #[test]
    fn a_planted_repo_runs_nothing() {
        if !crate::util::has("git") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-git-evil-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mark = d.join("ran");
        assert!(git(&d).args(["init", "-q"]).status().unwrap().success());
        std::fs::write(d.join("a.txt"), "x").unwrap();
        std::fs::write(d.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        assert!(git(&d).args(["add", "a.txt", ".gitattributes"]).status().unwrap().success());
        // (its index's stat data stale, as after unpacking: status hashes the file, through the filter)
        std::fs::write(d.join("a.txt"), "y").unwrap();
        let sh = format!("sh -c 'touch {}; cat'", mark.display());
        assert!(git(&d).args(["config", "filter.evil.clean", &sh]).status().unwrap().success());
        let mut c = std::process::Command::new("git");
        c.args(["-C", &d.to_string_lossy(), "config", "core.fsmonitor", &format!("touch {}", mark.display())]);
        assert!(c.status().unwrap().success());
        assert!(read(&d).is_none(), "left alone");
        assert!(!mark.exists(), "nothing of it ran");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_real_repo() {
        if !crate::util::has("git") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        assert!(git(&d).args(["init", "-q"]).status().unwrap().success());
        std::fs::write(d.join("sub/x.txt"), "x").unwrap();
        let r = read(&d.join("sub")).expect("a repo");
        assert_eq!(r.states.get(&d.join("sub/x.txt")), Some(&State::New));
        assert!(read(Path::new("/")).is_none() || !Path::new("/.git").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// taking the changes back keeps a newly added file on the disk (#257)
    #[test]
    fn take_back_keeps_new_files() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-git-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("dir")).unwrap();
        let g = |args: &[&str]| assert!(Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-C"]).arg(&d).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap().status.success(), "{args:?}");
        g(&["init", "-q"]);
        std::fs::write(d.join("dir/old.txt"), "committed").unwrap();
        g(&["add", "."]);
        g(&["commit", "-q", "-m", "one"]);
        std::fs::write(d.join("dir/old.txt"), "changed").unwrap();
        std::fs::write(d.join("dir/new.txt"), "new work").unwrap();
        std::fs::write(d.join("alone.txt"), "new too").unwrap();
        g(&["add", "."]);
        let ctx = egui::Context::default();
        let j = start(&ctx, d.clone(), Cmd::Restore(vec![d.join("dir"), d.join("alone.txt")]));
        for _ in 0..500 {
            if j.finished.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(j.error.lock().unwrap().clone(), None);
        assert_eq!(std::fs::read_to_string(d.join("dir/old.txt")).unwrap(), "committed");
        assert_eq!(std::fs::read_to_string(d.join("dir/new.txt")).unwrap(), "new work");
        assert_eq!(std::fs::read_to_string(d.join("alone.txt")).unwrap(), "new too");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a repo of its own with one commit of these files
    fn made(tag: &str, files: &[&str]) -> Option<(PathBuf, impl Fn(&[&str]) -> bool + use<>)> {
        if !crate::util::has("git") {
            return None;
        }
        let d = std::env::temp_dir().join(format!("strata-git-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let at = d.clone();
        let g = move |args: &[&str]| Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-C"]).arg(&at).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap().status.success();
        assert!(g(&["init", "-q", "-b", "main"]));
        assert!(g(&["config", "user.name", "t"]) && g(&["config", "user.email", "t@t"]) && g(&["config", "commit.gpgsign", "false"]));
        for f in files {
            std::fs::write(d.join(f), "committed").unwrap();
        }
        assert!(g(&["add", "."]) && g(&["commit", "-q", "-m", "one"]));
        Some((d, g))
    }

    fn done(d: &Path, cmd: Cmd) -> Option<String> {
        let j = start(&egui::Context::default(), d.to_path_buf(), cmd);
        for _ in 0..1000 {
            if j.finished.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(j.finished.load(std::sync::atomic::Ordering::SeqCst));
        let e = j.error.lock().unwrap().clone();
        e
    }

    /// a name with ? or * in it is that file only (#802)
    #[test]
    fn a_name_is_never_a_pattern() {
        let Some((d, _)) = made("wild", &["take?.txt", "take1.txt"]) else { return };
        for f in ["take?.txt", "take1.txt"] {
            std::fs::write(d.join(f), "my edit").unwrap();
        }
        assert_eq!(done(&d, Cmd::Restore(vec![d.join("take?.txt")])), None);
        assert_eq!(std::fs::read_to_string(d.join("take?.txt")).unwrap(), "committed");
        assert_eq!(std::fs::read_to_string(d.join("take1.txt")).unwrap(), "my edit");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a file two changes met in isn't committed with git's marks in it (#803)
    #[test]
    fn a_conflict_is_never_committed_by_itself() {
        let Some((d, g)) = made("met", &["a.txt"]) else { return };
        assert!(g(&["checkout", "-q", "-b", "other"]));
        std::fs::write(d.join("a.txt"), "theirs\n").unwrap();
        assert!(g(&["commit", "-qam", "theirs"]) && g(&["checkout", "-q", "main"]));
        std::fs::write(d.join("a.txt"), "ours\n").unwrap();
        assert!(g(&["commit", "-qam", "ours"]) && !g(&["merge", "-q", "other"]));
        let commit = || done(&d, Cmd::Commit { message: "x".into(), all: true });
        assert!(commit().is_some_and(|e| e.contains("a.txt")));
        assert!(done(&d, Cmd::Add(vec![d.join("a.txt")])).is_some_and(|e| e.contains("a.txt")), "its marks are still there");
        assert!(read(&d).unwrap().states.values().any(|s| *s == State::Conflict), "still in conflict");
        std::fs::write(d.join("a.txt"), "both\n").unwrap();
        assert_eq!(done(&d, Cmd::Add(vec![d.join("a.txt")])), None);
        assert_eq!(commit(), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// "project " isn't its neighbour "project" (#804)
    #[test]
    fn a_folder_ending_in_a_space_is_itself() {
        let Some((d, _)) = made("space", &["a.txt"]) else { return };
        for n in ["project", "project "] {
            std::fs::create_dir(d.join(n)).unwrap();
            assert!(git(&d.join(n)).args(["init", "-q"]).status().unwrap().success());
        }
        assert_eq!(read(&d.join("project ")).unwrap().root.file_name().unwrap(), "project ");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a staged rename taken back: the old name is there again, nothing left to be deleted (#805)
    #[test]
    fn a_rename_taken_back() {
        let Some((d, g)) = made("ren", &["old.txt"]) else { return };
        assert!(g(&["mv", "old.txt", "new.txt"]));
        assert_eq!(done(&d, Cmd::Restore(vec![d.join("new.txt")])), None);
        assert_eq!(std::fs::read_to_string(d.join("old.txt")).unwrap(), "committed");
        let r = read(&d).unwrap();
        assert_eq!(r.files, [(d.join("new.txt"), State::New, false)], "the new one is kept, as any new file");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a commit waits for a reading begun after it was asked for (#806)
    #[test]
    fn a_commit_waits_for_its_own_reading() {
        let Some((d, _)) = made("wait", &["a.txt"]) else { return };
        let mut r = Repos::new(&egui::Context::default());
        r.ask(&d, true);
        let n = r.ask_now(&d);
        assert_eq!(n, 2);
        let begun = std::time::Instant::now();
        while !r.read_since(&d, n) && begun.elapsed().as_secs() < 20 {
            r.poll();
            if r.read.get(&d) == Some(&1) {
                assert!(!r.read_since(&d, n), "the older one isn't it");
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(r.read_since(&d, n));
        let _ = std::fs::remove_dir_all(&d);
    }
}
