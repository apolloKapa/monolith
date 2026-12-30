//! A stuck compositor ends itself: the main loop beats each turn; when it hasn't for a while
//! (a wait that never ends somewhere), Bedrock says so in its log and exits. The screens and keys
//! go back to the login screen instead of a frozen desktop that only the power button gets out of.
//!
//! How long "a while" is goes by what the loop is stuck in. Until 8.2.7 it was ten seconds whatever
//! the cause, which is also how long the kernel gives a graphics card that hangs before it resets
//! it: a game that hung the card froze the screen for ten seconds, and just as the card came back
//! Bedrock ended the session, every open app with it. The same for a screen slow to wake, a disk
//! that took its time, or a PC out of memory for a moment. Now: waiting for the kernel (the
//! graphics driver, a disk) it's left alone for two minutes, and only a wait for a lock nobody
//! holds, or a loop that never ends, is given up on quickly. A wait for the X11 server (which
//! draws on the same card, and waits with it) counts as the kernel's while that server is in the
//! kernel; when it just never answers, it's the X11 server that is ended first, and its apps with
//! it, not the session.
//!
//! What it says goes straight to the log's file, without the lock the rest of Bedrock writes
//! through (the loop may be stuck holding it), and it leaves with `_exit`: an ordinary exit runs
//! the graphics library's own clearing up, which waits for the very thing that is stuck, and
//! the screen stayed frozen for good.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static BEAT: AtomicU64 = AtomicU64::new(0);
/// the main loop's thread, to ask where it's stuck
static MAIN: AtomicU64 = AtomicU64::new(0);
/// the same thread as the kernel numbers it
static MAIN_TID: AtomicI64 = AtomicI64::new(0);
/// the loop has turned once (before that Bedrock is starting: screens set, pictures made)
static TURNED: AtomicBool = AtomicBool::new(false);
/// the loop is over, Bedrock is leaving
static DONE: AtomicBool = AtomicBool::new(false);

/// a line into the log (stderr), with no lock taken
fn say(line: &str) {
    let l = format!("bedrock: {line}\n");
    unsafe {
        libc::write(2, l.as_ptr() as *const libc::c_void, l.len());
    }
}

/// (on the stuck thread itself, from the watchdog's signal: where it is, into the log. Not
/// strictly safe inside a signal handler; it's the last thing Bedrock does, and says why it ends)
extern "C" fn where_stuck(_: libc::c_int) {
    let bt = std::backtrace::Backtrace::force_capture();
    say(&format!("the main loop is stuck here:\n{bt}"));
}

/// this long without a beat: looked at (and said in the log)
const STALL: u64 = 10;

/// what the main loop is stuck in
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stuck {
    /// waiting for a lock, nothing of Bedrock's in the kernel: nobody will ever let it go
    Lock,
    /// working without end
    Busy,
    /// asleep in some other wait (a pipe, a program it started)
    Asleep,
    /// in the kernel: the graphics driver (a card that hangs and is reset, a screen that wakes),
    /// a disk, memory being found. It comes back by itself, or nothing can be done from here
    Kernel,
}

impl Stuck {
    /// how long it's left before Bedrock gives up (seconds without a beat)
    pub fn patience(self) -> u64 {
        match self {
            Stuck::Lock => 20,
            Stuck::Busy => 15,
            Stuck::Asleep => 30,
            Stuck::Kernel => 120,
        }
    }
    fn says(self) -> &'static str {
        match self {
            Stuck::Lock => "waiting for a lock",
            Stuck::Busy => "working without end",
            Stuck::Asleep => "asleep in a wait",
            Stuck::Kernel => "waiting for the kernel (the graphics driver, a disk, memory)",
        }
    }
}

/// a thread as the kernel says it: its state (R running, S asleep, D waiting for the kernel),
/// and the kernel call it's in (None: none, or not known)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Thread {
    pub state: char,
    pub call: Option<i64>,
}

/// What the loop is stuck in. `main`: its thread; `cpu`: the share of the last seconds it spent
/// working (0 to 1); `others`: Bedrock's other threads (the graphics library hands its work to a
/// thread of its own, and the main one waits for that one on a lock) and the X11 server's (the
/// main one waits for its answers the same way)
pub fn stuck_in(main: Thread, cpu: f64, others: &[Thread], ioctl: i64, futex: i64) -> Stuck {
    let in_kernel = |t: &Thread| t.state == 'D' || t.call == Some(ioctl);
    if in_kernel(&main) || others.iter().any(in_kernel) {
        return Stuck::Kernel;
    }
    if main.state == 'R' {
        // (meant to run and hardly getting to: the PC is out of memory or of processor)
        return if cpu >= 0.5 { Stuck::Busy } else { Stuck::Kernel };
    }
    // (asleep outside any call: memory being read back in)
    if main.call == Some(-1) {
        return Stuck::Kernel;
    }
    if main.call == Some(futex) {
        return Stuck::Lock;
    }
    Stuck::Asleep
}

/// seconds since Bedrock started, on the monotonic clock (it stands still while the PC sleeps)
fn now() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs()
}

/// once a turn of the main loop
pub fn beat() {
    BEAT.store(now(), Ordering::Relaxed);
    TURNED.store(true, Ordering::Relaxed);
}

/// the loop is over: what's left is leaving. That gets twenty seconds, then Bedrock is gone
/// whatever still waits (a slow leaving was taken for a stuck loop, and said as an error)
pub fn done() {
    beat();
    DONE.store(true, Ordering::Relaxed);
}

/// (the test build only: the file named by BEDROCK_STALL_TEST says how the loop gets stuck once,
/// "sleep 14", "spin 20" or "lock")
#[cfg(feature = "cardtest")]
pub fn pretend() {
    let Some(f) = std::env::var_os("BEDROCK_STALL_TEST") else { return };
    let Ok(t) = std::fs::read_to_string(&f) else { return };
    let _ = std::fs::remove_file(&f);
    let mut w = t.split_whitespace();
    let (how, secs) = (w.next().unwrap_or(""), w.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0));
    tracing::warn!("test: the main loop gets stuck ({how} {secs})");
    match how {
        "sleep" => std::thread::sleep(Duration::from_secs(secs)),
        "spin" => {
            let t0 = Instant::now();
            let mut n = 0u64;
            while t0.elapsed() < Duration::from_secs(secs) {
                n = std::hint::black_box(n.wrapping_add(1));
            }
        }
        "lock" => {
            static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let a = L.lock();
            let b = L.lock();
            drop((a, b));
        }
        "panic" => panic!("test: a panic in the main loop"),
        _ => {}
    }
}

/// a thread of Bedrock's, read from /proc (Linux), and the processor time it has used (ticks)
#[cfg(target_os = "linux")]
fn thread(tid: i64) -> Option<(Thread, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/self/task/{tid}/stat")).ok()?;
    // (after the name, which may hold anything: state, then numbers; utime and stime are the 12th
    // and 13th after the state)
    let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let state = rest.first()?.chars().next()?;
    let ticks = rest.get(11)?.parse::<u64>().ok()? + rest.get(12)?.parse::<u64>().ok()?;
    let call = std::fs::read_to_string(format!("/proc/self/task/{tid}/syscall")).ok().and_then(|t| t.split_whitespace().next()?.parse::<i64>().ok());
    Some((Thread { state, call }, ticks))
}

#[cfg(target_os = "linux")]
fn tasks(of: &str) -> Vec<i64> {
    let Ok(dir) = std::fs::read_dir(format!("/proc/{of}/task")) else { return Vec::new() };
    dir.flatten().filter_map(|e| e.file_name().to_str()?.parse::<i64>().ok()).collect()
}

/// the X11 servers Bedrock started (its own children named Xwayland)
#[cfg(target_os = "linux")]
fn x_servers() -> Vec<i64> {
    let mut out = Vec::new();
    for t in tasks("self") {
        let Ok(kids) = std::fs::read_to_string(format!("/proc/self/task/{t}/children")) else { continue };
        for pid in kids.split_whitespace().filter_map(|p| p.parse::<i64>().ok()) {
            if std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "Xwayland") && !out.contains(&pid) {
                out.push(pid);
            }
        }
    }
    out
}

/// Bedrock's other threads, and the X11 server's
#[cfg(target_os = "linux")]
fn others(main: i64) -> Vec<Thread> {
    let mut out: Vec<Thread> = tasks("self").into_iter().filter(|t| *t != main).filter_map(|t| thread(t).map(|x| x.0)).collect();
    for x in x_servers() {
        for t in tasks(&x.to_string()) {
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{x}/task/{t}/stat")) else { continue };
            let Some(state) = stat.rsplit_once(')').and_then(|r| r.1.split_whitespace().next()?.chars().next()) else { continue };
            let call = std::fs::read_to_string(format!("/proc/{x}/task/{t}/syscall")).ok().and_then(|s| s.split_whitespace().next()?.parse::<i64>().ok());
            out.push(Thread { state, call });
        }
    }
    out
}

/// the X11 server ended, for a loop that waits for an answer it never gives: true when there was one
#[cfg(target_os = "linux")]
fn end_x_servers() -> bool {
    let all = x_servers();
    for pid in &all {
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGKILL);
        }
    }
    !all.is_empty()
}
#[cfg(not(target_os = "linux"))]
fn end_x_servers() -> bool {
    false
}

/// what it's stuck in now; `was`: the main thread's processor time when last asked, and when
#[cfg(target_os = "linux")]
fn look(was: &mut Option<(u64, Instant)>) -> Stuck {
    let tid = MAIN_TID.load(Ordering::Relaxed);
    let Some((main, ticks)) = thread(tid) else { return Stuck::Asleep };
    let per_s = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let cpu = match *was {
        Some((t0, at)) if at.elapsed() >= Duration::from_millis(500) => (ticks.saturating_sub(t0)) as f64 / per_s / at.elapsed().as_secs_f64(),
        _ => 0.0,
    };
    if was.is_none_or(|w| w.1.elapsed() >= Duration::from_secs(4)) {
        *was = Some((ticks, Instant::now()));
    }
    stuck_in(main, cpu, &others(tid), libc::SYS_ioctl as i64, libc::SYS_futex as i64)
}

/// (no /proc to ask: given half a minute, whatever it is)
#[cfg(not(target_os = "linux"))]
fn look(_: &mut Option<(u64, Instant)>) -> Stuck {
    Stuck::Asleep
}

/// the watching thread (BEDROCK_WATCHDOG=0: none)
pub fn start() {
    if std::env::var("BEDROCK_WATCHDOG").is_ok_and(|v| v == "0") {
        return;
    }
    BEAT.store(now(), Ordering::Relaxed);
    MAIN.store(unsafe { libc::pthread_self() } as u64, Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    MAIN_TID.store(unsafe { libc::syscall(libc::SYS_gettid) } as i64, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGUSR2, where_stuck as *const () as libc::sighandler_t);
    }
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(|| {
        // (what was last said about this stall, and the main thread's processor time a while ago)
        let mut said: Option<Stuck> = None;
        let mut was: Option<(u64, Instant)> = None;
        let mut longest = 0;
        // (the X11 server was ended for this stall, and when)
        let mut x_ended: Option<u64> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let last = BEAT.load(Ordering::Relaxed);
            let t = now();
            let stalled = t.saturating_sub(last);
            if DONE.load(Ordering::Relaxed) {
                if stalled >= 20 {
                    say("leaving took more than 20 s: gone now");
                    unsafe { libc::_exit(0) }
                }
                continue;
            }
            if stalled < STALL / 2 {
                if said.take().is_some() {
                    say(&format!("the main loop is back, after about {longest} s"));
                }
                was = None;
                longest = 0;
                x_ended = None;
                continue;
            }
            longest = stalled;
            // (from half the time on: how much the loop's thread works, for when it's asked)
            let what = look(&mut was);
            if stalled < STALL {
                continue;
            }
            // (still starting: the screens being set, the card's programs made; two minutes whatever it is)
            let patience = if TURNED.load(Ordering::Relaxed) { what.patience() } else { Stuck::Kernel.patience() };
            if said != Some(what) {
                say(&format!("the main loop hasn't turned for {stalled} s, {}: given {patience} s in all before Bedrock ends itself", what.says()));
                said = Some(what);
            }
            if stalled < patience.max(x_ended.map_or(0, |at| at + 10)) {
                continue;
            }
            // (a lock nobody lets go of may be the wait for an answer from the X11 server: that
            // one is ended first, with its apps, and the loop given ten seconds to come back)
            if what == Stuck::Lock && x_ended.is_none() && end_x_servers() {
                say(&format!("the main loop has been stuck for {stalled} s, perhaps waiting for the X11 server: that one is ended (its apps with it), the session is given 10 s more"));
                x_ended = Some(stalled);
                continue;
            }
            say(&format!("the main loop has been stuck for {stalled} s ({}): Bedrock ends itself (back to the login screen)", what.says()));
            unsafe {
                libc::pthread_kill(MAIN.load(Ordering::Relaxed) as libc::pthread_t, libc::SIGUSR2);
            }
            std::thread::sleep(Duration::from_secs(4));
            say(&format!("stuck for {stalled} s, exiting"));
            unsafe { libc::_exit(70) }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const IOCTL: i64 = 16;
    const FUTEX: i64 = 202;
    const POLL: i64 = 7;
    fn t(state: char, call: Option<i64>) -> Thread {
        Thread { state, call }
    }
    fn of(main: Thread, cpu: f64, others: &[Thread]) -> Stuck {
        stuck_in(main, cpu, others, IOCTL, FUTEX)
    }

    #[test]
    fn a_card_that_hangs_is_waited_for_and_a_lock_nobody_holds_is_not() {
        let idle = [t('S', Some(FUTEX)), t('S', Some(POLL))];
        // (in the driver itself; or waiting, on a lock, for the graphics library's own thread
        // that is: the card hangs for ten seconds before the kernel resets it)
        assert_eq!(of(t('D', Some(IOCTL)), 0.0, &idle), Stuck::Kernel);
        assert_eq!(of(t('S', Some(IOCTL)), 0.0, &idle), Stuck::Kernel);
        assert_eq!(of(t('S', Some(FUTEX)), 0.0, &[t('S', Some(POLL)), t('D', Some(IOCTL))]), Stuck::Kernel);
        // (memory being read back in, and a PC so short of it that the loop hardly runs)
        assert_eq!(of(t('D', Some(-1)), 0.0, &idle), Stuck::Kernel);
        assert_eq!(of(t('S', Some(-1)), 0.0, &idle), Stuck::Kernel);
        assert_eq!(of(t('R', None), 0.1, &idle), Stuck::Kernel);
        // (a lock with nobody at work for it, a loop without end, a wait for a pipe)
        assert_eq!(of(t('S', Some(FUTEX)), 0.0, &idle), Stuck::Lock);
        assert_eq!(of(t('R', None), 0.97, &idle), Stuck::Busy);
        assert_eq!(of(t('S', Some(POLL)), 0.0, &idle), Stuck::Asleep);
        // (the ten seconds a card gets from the kernel are well inside what's waited)
        assert!(Stuck::Kernel.patience() >= 60 && Stuck::Lock.patience() > STALL && Stuck::Busy.patience() > STALL && Stuck::Asleep.patience() > STALL);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_is_read_from_proc() {
        let tid = unsafe { libc::syscall(libc::SYS_gettid) } as i64;
        let (me, _) = thread(tid).expect("this thread");
        assert_eq!(me.state, 'R');
        // (one asleep in a wait of its own: seen as asleep, in a call)
        let (tx, rx) = std::sync::mpsc::channel();
        let h = std::thread::spawn(move || {
            tx.send(unsafe { libc::syscall(libc::SYS_gettid) } as i64).unwrap();
            std::thread::sleep(Duration::from_millis(400));
        });
        let other = rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let (o, _) = thread(other).expect("the other thread");
        assert_eq!(o.state, 'S');
        assert!(o.call.is_none_or(|c| c >= 0));
        assert!(others(tid).len() >= 1);
        h.join().unwrap();
    }
}
