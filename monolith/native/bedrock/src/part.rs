//! Where a pass's time goes, for measuring (`BEDROCK_REDRAW_LOG`): named parts summed, and said in
//! the log every 5 s next to the loop's passes. Without the variable a span is one read of a flag

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub const NAMES: [&str; 14] = [
    "the list of what's shown",
    "  its panels",
    "  its windows",
    "  behind the glass",
    "what changed + drawing",
    "the picture handed over",
    "apps told to go on",
    "the windows' turn",
    "the space looked over",
    "the scene's signature",
    "apps written to",
    "memory + captures",
    "which screen each is on",
    "once a second: the settings read",
];

static NS: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];
static N: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];

pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BEDROCK_REDRAW_LOG").is_some())
}

pub struct Span(Option<(usize, Instant)>);

pub fn span(i: usize) -> Span {
    Span(on().then(|| (i, Instant::now())))
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((i, t)) = self.0 {
            NS[i].fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
            N[i].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// the parts since the last time, each with how often and how long (µs each, ms in all)
pub fn say() -> String {
    let mut s = String::new();
    for (i, name) in NAMES.iter().enumerate() {
        let (n, ns) = (N[i].swap(0, Ordering::Relaxed), NS[i].swap(0, Ordering::Relaxed));
        if n > 0 {
            s.push_str(&format!("\n    {name}: {n} times, {:.1} µs each, {:.2} ms in all", ns as f64 / n as f64 / 1e3, ns as f64 / 1e6));
        }
    }
    s
}
