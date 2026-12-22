//! ffmpeg and ffprobe, run so they're never in the way (#77): only for one still or one fact about
//! a file, below everything else on the computer, and never for longer than a time given (a broken
//! file, or one on a drive that went away, kept them running, and what waited for them with them).
//! Without them the shell works the same: only those pictures are missing, and it says why.

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// the longest one picture may take (a slow computer and a 4K video: a few seconds)
pub const STILL: Duration = Duration::from_secs(30);
/// …and one fact about a file (asked while something waits for it)
pub const FACT: Duration = Duration::from_secs(3);

/// started in a group of its own, below everything else (its reading from the disk goes by it too)
fn start(c: &mut Command) -> Option<Child> {
    use std::os::unix::process::CommandExt;
    let child = c.stdin(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().ok()?;
    lower(child.id());
    Some(child)
}

/// a program just started in a group of its own, and all of its threads, below everything else
pub fn lower(pid: u32) { unsafe { libc::setpriority(libc::PRIO_PGRP, pid as libc::id_t, 15); } }

/// waited for, `most` long: then ended, with what it started
fn wait(child: &mut Child, most: Duration) -> bool {
    let end = Instant::now() + most;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// run to its end: it went well
pub fn done(c: &mut Command, most: Duration) -> bool {
    start(c.stdout(Stdio::null())).is_some_and(|mut k| wait(&mut k, most))
}

/// what it says (a line or two: ffprobe's answer), "" when it can't be told
pub fn said(c: &mut Command, most: Duration) -> String {
    use std::io::Read;
    let Some(mut k) = start(c.stdout(Stdio::piped())) else { return String::new() };
    if !wait(&mut k, most) { return String::new(); }
    let mut t = String::new();
    if let Some(o) = k.stdout.take() { let _ = o.take(4096).read_to_string(&mut t); }
    t.trim().to_string()
}

/// ffmpeg isn't there (looked for again after a while: it may be installed meanwhile)
pub fn missing() -> bool {
    static SEEN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, m)) = *s { if at.elapsed() < Duration::from_secs(5) { return m; } }
    let m = !crate::launcher::on_path("ffmpeg");
    *s = Some((Instant::now(), m));
    m
}

/// a file that shows nothing because ffmpeg isn't there (all but PNG, JPEG and SVG are read with it)
pub fn needed_for(f: &std::path::Path) -> bool {
    let ext = f.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "svg") && missing()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ended_when_it_takes_too_long() {
        let t = Instant::now();
        assert!(!done(Command::new("sh").args(["-c", "sleep 30 & sleep 30"]), Duration::from_millis(200)));
        assert_eq!(said(Command::new("sleep").arg("30"), Duration::from_millis(200)), "");
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    }
    #[test]
    fn its_answer_and_its_place() {
        assert_eq!(said(Command::new("echo").arg("30/1"), FACT), "30/1");
        assert!(!done(&mut Command::new("no-such-program-here"), FACT));
        assert!(!done(&mut Command::new("false"), FACT));
        // (below everything else: asked a moment after it started)
        assert_eq!(said(Command::new("sh").args(["-c", "sleep 0.2; exec nice"]), FACT), "15");
    }
}
