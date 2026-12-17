//! Programs that just started, for apps that run only once (FeatherPad, LibreWolf, many editors).
//! Started again with a file, the new copy hands it to the one that's running and ends; that one
//! then asks to be brought forward (xdg-activation), but has no click or key of yours to show for
//! it: you clicked in the file manager. It was turned down, and with its window on another
//! workspace the file seemed not to open at all. A second copy of it started a moment ago is the
//! proof that you did ask; an app that comes forward by itself has none, and still can't.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// how long after its second copy started an app may come forward
const FRESH: Duration = Duration::from_secs(5);

/// which program a process runs
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    exe: PathBuf,
    /// what runs in it, when the program runs others (python3, electron, java)
    inside: Option<String>,
}

#[derive(Debug)]
struct Start {
    at: Instant,
    pid: i32,
    program: Program,
    /// what started it, and what started that
    parents: Vec<i32>,
}

#[derive(Debug, Default)]
pub struct Started(Vec<Start>);

/// programs that run others: two of them are the same app only with the same thing inside
fn runs_others(name: &str) -> bool {
    ["python", "electron", "java", "gjs", "node", "perl", "ruby", "mono", "wine", "lua", "qml", "bash", "sh"].iter().any(|n| name.strip_prefix(n).is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-')))
}

fn program(pid: i32) -> Option<Program> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let name = exe.file_name()?.to_string_lossy().into_owned();
    let inside = if runs_others(&name) {
        let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        // (its first word that isn't a switch; none: can't be told apart from others)
        Some(cmd.split(|b| *b == 0).skip(1).map(|a| String::from_utf8_lossy(a).into_owned()).find(|a| !a.is_empty() && !a.starts_with('-'))?)
    } else {
        None
    };
    Some(Program { exe, inside })
}

fn parent(pid: i32) -> Option<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // (the name is in brackets and may hold anything: the fields after the last one)
    s.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

impl Started {
    /// a program connected
    pub fn note(&mut self, pid: i32) {
        let Some(program) = program(pid) else {
            tracing::info!("a program (pid {pid}) connected and was gone before it was looked at");
            return;
        };
        let parents = std::iter::successors(parent(pid), |p| parent(*p)).take_while(|p| *p > 1).take(6).collect();
        self.push(Start { at: Instant::now(), pid, program, parents });
    }

    fn push(&mut self, s: Start) {
        self.0.retain(|x| x.at.elapsed() < FRESH);
        self.0.push(s);
    }

    /// another copy of this one's program was started a moment ago (not by itself: an app's own
    /// helpers are the same program too)
    pub fn again(&self, pid: i32) -> bool {
        program(pid).is_some_and(|p| self.again_of(pid, &p))
    }

    fn again_of(&self, pid: i32, p: &Program) -> bool {
        self.0.iter().any(|x| x.at.elapsed() < FRESH && x.pid != pid && x.program == *p && !x.parents.contains(&pid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(exe: &str, inside: Option<&str>) -> Program {
        Program { exe: exe.into(), inside: inside.map(String::from) }
    }

    fn start(pid: i32, p: Program, parents: &[i32]) -> Start {
        Start { at: Instant::now(), pid, program: p, parents: parents.to_vec() }
    }

    #[test]
    fn a_second_copy_lets_the_first_come_forward() {
        let pad = prog("/usr/bin/featherpad", None);
        let mut s = Started::default();
        assert!(!s.again_of(10, &pad));
        // (its own start isn't a second copy)
        s.push(start(10, pad.clone(), &[]));
        assert!(!s.again_of(10, &pad));
        s.push(start(20, pad.clone(), &[7]));
        assert!(s.again_of(10, &pad));
        assert!(!s.again_of(30, &prog("/usr/bin/other", None)));
    }

    #[test]
    fn its_own_helper_is_no_second_copy() {
        let chat = prog("/opt/discord/Discord", None);
        let mut s = Started::default();
        s.push(start(20, chat.clone(), &[15, 10]));
        assert!(!s.again_of(10, &chat));
    }

    #[test]
    fn two_scripts_are_two_apps() {
        assert!(runs_others("python3.14") && runs_others("electron40") && runs_others("sh"));
        assert!(!runs_others("pythonista") && !runs_others("shotwell") && !runs_others("nodered"));
        let mut s = Started::default();
        s.push(start(20, prog("/usr/bin/python3.14", Some("/usr/bin/a")), &[]));
        assert!(!s.again_of(10, &prog("/usr/bin/python3.14", Some("/usr/bin/b"))));
        assert!(s.again_of(10, &prog("/usr/bin/python3.14", Some("/usr/bin/a"))));
    }

    #[test]
    fn this_very_process_is_read() {
        let me = std::process::id() as i32;
        assert!(program(me).is_some());
        assert!(parent(me).is_some_and(|p| p > 0));
        let mut s = Started::default();
        s.note(me);
        assert!(!s.again(me));
    }
}
