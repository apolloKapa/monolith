//! What held the main loop up, in the log: everything Bedrock does (a key, a picture, an app's
//! request) is one thing after another, so whatever takes long makes the rest wait, and is felt as
//! a hitch. Each of the parts that could says so by name when it took this long, as the shell's
//! "slow:" lines do: a choppy moment can be read back instead of guessed at.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// two pictures of a 60 Hz screen, seven of a 240 Hz one
const SLOW: Duration = Duration::from_millis(30);
/// so many lines a run (it can't fill the log)
const MOST: u32 = 300;

/// `let _slow = slow::span("…")`: timed till the end of the block
pub struct Span {
    what: &'static str,
    t: Instant,
}

pub fn span(what: &'static str) -> Span {
    Span { what, t: Instant::now() }
}

/// what's written for a thing that took `took`, the `n`th of this run (None: nothing is)
fn line(what: &str, took: Duration, n: impl FnOnce() -> u32) -> Option<String> {
    if took < SLOW {
        return None;
    }
    match n() {
        n if n < MOST => Some(format!("slow: {what} {} ms", took.as_millis())),
        n if n == MOST => Some("slow: (no more of these written this run)".into()),
        _ => None,
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        static N: AtomicU32 = AtomicU32::new(0);
        if let Some(l) = line(self.what, self.t.elapsed(), || N.fetch_add(1, Relaxed)) {
            tracing::warn!("{l}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_took_long_is_said_and_not_without_end() {
        assert_eq!(line("a key", Duration::from_millis(29), || panic!("not counted")), None);
        assert_eq!(line("a key", Duration::from_millis(90), || 0).as_deref(), Some("slow: a key 90 ms"));
        assert!(line("a key", Duration::from_millis(90), || MOST).unwrap().contains("no more"));
        assert_eq!(line("a key", Duration::from_millis(90), || MOST + 1), None);
    }
}
