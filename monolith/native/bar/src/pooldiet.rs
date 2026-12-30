//! A surface's buffers kept to what it's drawn with. A pool of buffers starts with room for two
//! pictures and doubles whenever the screen still holds all of them (a busy moment at the start, a
//! slow frame); it never gets smaller, and what was once drawn in stays in memory. A Visualiser
//! across a 1440p screen had a pool of 38 MB that way, 18 of them in memory, and draws with 9. A
//! pool that grew is made anew here, small, the next time its surface is drawn; one that grows
//! straight back is left longer and longer

use std::time::{Duration, Instant};

pub struct Diet { since: Instant, tries: u8 }

const FIRST: Duration = Duration::from_secs(30);

/// the room one picture of `need` bytes takes in a pool (rounded up to 64 bytes)
pub fn room(need: usize) -> usize { (need + 63) & !63 }

impl Diet {
    pub fn new(now: Instant) -> Diet { Diet { since: now, tries: 0 } }

    /// the pool was made now
    pub fn made(&mut self, now: Instant) { self.since = now; }

    fn wait(&self) -> Duration { FIRST * (1 << self.tries.min(6)) }

    /// a pool of `len` bytes for pictures of `need` bytes each: would it be made anew now? (asked
    /// for a widget at rest, which is then drawn once more)
    pub fn due(&self, len: usize, need: usize, now: Instant) -> bool {
        let lived = now.saturating_duration_since(self.since);
        if let Some(every) = test_every() { return lived >= every; }
        need > 0 && len >= need.saturating_mul(4) && lived >= self.wait()
    }

    /// the same, asked as its surface is drawn: true, the pool is to be made anew now
    pub fn fat(&mut self, len: usize, need: usize, now: Instant) -> bool {
        if !self.due(len, need, now) { return false; }
        // (it stayed small for a long while: whatever made it grow isn't there all the time)
        self.tries = if now.saturating_duration_since(self.since) >= self.wait() * 8 { 1 } else { self.tries.saturating_add(1) };
        self.since = now;
        true
    }
}

/// (for the tests: MONOLITH_POOL_DIET=SECONDS makes every pool anew that often, whatever its size)
fn test_every() -> Option<Duration> {
    static TEST: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    *TEST.get_or_init(|| std::env::var("MONOLITH_POOL_DIET").ok().and_then(|v| v.parse::<f32>().ok()).filter(|v| *v > 0.0).map(Duration::from_secs_f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_that_grew_is_made_anew_and_one_that_keeps_growing_less_often() {
        let t = Instant::now();
        let mut d = Diet::new(t);
        let s = |n: u64| t + Duration::from_secs(n);
        // (as made, or grown once to hold a third picture: left)
        assert!(!d.fat(2000, 1000, s(100)));
        assert!(!d.fat(3999, 1000, s(100)));
        // (grown: not in its first half minute, then yes)
        assert!(!d.fat(4000, 1000, s(10)));
        assert!(!d.due(4000, 1000, s(29)) && d.due(4000, 1000, s(31)) && !d.due(3999, 1000, s(31)));
        assert!(d.fat(4000, 1000, s(31)));
        // (straight back: a minute this time, then two)
        assert!(!d.fat(8000, 1000, s(31 + 59)));
        assert!(d.fat(8000, 1000, s(31 + 61)));
        assert!(!d.fat(8000, 1000, s(31 + 61 + 119)));
        assert!(d.fat(8000, 1000, s(31 + 61 + 121)));
        // (small for hours, then once more: as the first time)
        let late = 31 + 61 + 121 + 3 * 3600;
        assert!(d.fat(4000, 1000, s(late)));
        assert!(!d.fat(4000, 1000, s(late + 20)));
        assert!(!d.fat(0, 0, s(late + 9000)));
        // (two pictures fit a new pool whatever their size; doubled once, it's four and more)
        for need in [4_785_264usize, 64, 100, 1] { assert!(room(need) >= need && room(need) % 64 == 0 && room(need) * 2 < need.max(64) * 4 && room(need) * 4 >= need * 4); }
    }
}
