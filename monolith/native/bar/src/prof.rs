//! Timing for finding slow drawing (MONOLITH_BAR_PROFILE=1): each draw that takes 2 ms or more
//! printed with its time, to stderr (=all: every draw).
use std::time::Instant;

pub fn on() -> bool { static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ON.get_or_init(|| std::env::var_os("MONOLITH_BAR_PROFILE").is_some()) }
/// every draw printed, not only slow ones (MONOLITH_BAR_PROFILE=all)
fn all() -> bool { static ALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ALL.get_or_init(|| std::env::var("MONOLITH_BAR_PROFILE").is_ok_and(|v| v == "all")) }

pub struct Span { name: &'static str, t: Instant }
impl Span {
    pub fn new(name: &'static str) -> Span { if on() { MARKS.with(|m| { let mut m = m.borrow_mut(); m.0 = Some(Instant::now()); m.1.clear(); }); } Span { name, t: Instant::now() } }
}
impl Drop for Span {
    fn drop(&mut self) {
        let ms = self.t.elapsed().as_secs_f64() * 1000.0;
        if on() {
            use std::sync::atomic::Ordering::Relaxed;
            let (t, p) = (TEXT_NS.swap(0, Relaxed), PILL_NS.swap(0, Relaxed));
            let (b, made, back) = (BLOB_NS.swap(0, Relaxed), BLOB_MADE.swap(0, Relaxed), BACK_NS.swap(0, Relaxed));
            let shadow = SHADOW_NS.swap(0, Relaxed);
            let marks = MARKS.with(|m| m.borrow().1.iter().map(|(n, v)| format!(" {n} {v:.2}")).collect::<String>());
            if ms >= 2.0 || all() { eprintln!("prof {:>7.1} ms {} at {:.3} (text {:.1}, boxes {:.1}, bubbles {:.1} made {}, back {:.1}, shadow {:.1}){}", ms, self.name, start().elapsed().as_secs_f64(), t as f64 / 1e6, p as f64 / 1e6, b as f64 / 1e6, made, back as f64 / 1e6, shadow as f64 / 1e6, marks); }
        } else if ms >= SLOW_MS { slow(self.name, ms); }
    }
}

/// A draw that held the shell this long is written to its log, always (no setting): the whole
/// shell draws on one thread, so nothing else moves meanwhile, and a choppy moment can then be
/// read back from ~/.local/state/monolith/shell.log instead of guessed at. Three frames of a
/// 60 Hz screen; a menu's first picture is the usual one near it
const SLOW_MS: f64 = 50.0;
/// one line of the log's "slow" notes, 300 a run at most (it can't fill the log)
pub fn slow(what: &str, ms: f64) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n < 300 { eprintln!("slow: {what} {ms:.0} ms"); } else if n == 300 { eprintln!("slow: (no more of these written this run)"); }
}

/// ms of processor time this thread has used: what a wait was spent on, work or waiting
pub fn worked_ms() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t); }
    t.tv_sec as f64 * 1000.0 + t.tv_nsec as f64 / 1e6
}

/// ms since the shell's first timing (the test session's log)
pub fn since_start_ms() -> f64 { start().elapsed().as_secs_f64() * 1000.0 }

fn start() -> Instant { static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); *T.get_or_init(Instant::now) }

/// time spent in the drawing primitives since the last report (ns): text, rounded boxes
pub static TEXT_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static PILL_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// of the boxes' time, the Fluid style's bubbles; and how many of them had to be worked out (not kept)
pub static BLOB_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static BLOB_MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the moving backgrounds (waves, lava, a panel's finish)
pub static BACK_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the shadows and glows (the time is counted once: none of their painters calls another that counts)
pub static SHADOW_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub struct Part(&'static std::sync::atomic::AtomicU64, Option<Instant>);
impl Part { pub fn new(c: &'static std::sync::atomic::AtomicU64) -> Part { Part(c, on().then(Instant::now)) } }
impl Drop for Part { fn drop(&mut self) { if let Some(t) = self.1 { self.0.fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed); } } }

thread_local! { static MARKS: std::cell::RefCell<(Option<Instant>, Vec<(&'static str, f64)>)> = const { std::cell::RefCell::new((None, Vec::new())) }; }
/// a stage of a draw ended here (profiling only): its time since the stage before, printed with the draw
pub fn mark(name: &'static str) {
    if !on() { return; }
    MARKS.with(|m| { let mut m = m.borrow_mut(); let now = Instant::now(); if let Some(t) = m.0 { m.1.push((name, now.duration_since(t).as_secs_f64() * 1000.0)); } m.0 = Some(now); });
}
