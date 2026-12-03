//! Timing for finding slow drawing (MONOLITH_BAR_PROFILE=1): each draw that takes 2 ms or more
//! printed with its time, to stderr (=all: every draw).
use std::time::Instant;

pub fn on() -> bool { static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ON.get_or_init(|| std::env::var_os("MONOLITH_BAR_PROFILE").is_some()) }
/// every draw printed, not only slow ones (MONOLITH_BAR_PROFILE=all)
fn all() -> bool { static ALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ALL.get_or_init(|| std::env::var("MONOLITH_BAR_PROFILE").is_ok_and(|v| v == "all")) }

pub struct Span { name: &'static str, t: Option<Instant> }
impl Span {
    pub fn new(name: &'static str) -> Span { Span { name, t: on().then(Instant::now) } }
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(t) = self.t { let ms = t.elapsed().as_secs_f64() * 1000.0; let (t, p) = (TEXT_NS.swap(0, std::sync::atomic::Ordering::Relaxed), PILL_NS.swap(0, std::sync::atomic::Ordering::Relaxed));
                if ms >= 2.0 || all() { eprintln!("prof {:>7.1} ms {} at {:.3} (text {:.1}, boxes {:.1})", ms, self.name, start().elapsed().as_secs_f64(), t as f64 / 1e6, p as f64 / 1e6); } }
    }
}

/// ms since the shell's first timing (the test session's log)
pub fn since_start_ms() -> f64 { start().elapsed().as_secs_f64() * 1000.0 }

fn start() -> Instant { static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); *T.get_or_init(Instant::now) }

/// time spent in the drawing primitives since the last report (ns): text, rounded boxes
pub static TEXT_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static PILL_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub struct Part(&'static std::sync::atomic::AtomicU64, Option<Instant>);
impl Part { pub fn new(c: &'static std::sync::atomic::AtomicU64) -> Part { Part(c, on().then(Instant::now)) } }
impl Drop for Part { fn drop(&mut self) { if let Some(t) = self.1 { self.0.fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed); } } }
