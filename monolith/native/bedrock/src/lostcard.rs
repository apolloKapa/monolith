//! A graphics card that lost what Bedrock drew with. A card whose memory is full refuses a drawing,
//! and one that hung is reset: either way everything drawn from then on goes nowhere, and the driver
//! ended the program unless told not to (vendor: `EGLContext::new_internal`). One app that filled
//! the card's memory ended the whole session (30 December 2026). The way to draw is made anew here
//! instead (`udev.rs`: `card_ok`), the apps staying as they are; while the memory is still full it's
//! tried again, less and less often

use std::time::{Duration, Instant};

/// this long without another loss: over, the next one is a new one
const OVER: Duration = Duration::from_secs(10);
const LONGEST: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Lost {
    last: Option<Instant>,
    /// losses (or tries that failed) one after another
    row: u32,
    /// a try is on its way: nothing is drawn till then
    pub waiting: bool,
    /// when the card was last asked
    asked: Option<Instant>,
    /// a drawing failed: asked before the next one
    pub suspect: bool,
}

/// how often the card is asked while all is well (a drawing that fails asks at once)
const ASK: Duration = Duration::from_millis(50);

impl Lost {
    /// lost again: how long to wait before it's set up anew (none for the first)
    pub fn wait(&mut self, now: Instant) -> Duration {
        self.row = match self.last {
            Some(t) if now.saturating_duration_since(t) < OVER => self.row.saturating_add(1),
            _ => 0,
        };
        self.last = Some(now);
        match self.row {
            0 => Duration::ZERO,
            n => (Duration::from_millis(50) * (1 << n.min(6))).min(LONGEST),
        }
    }

    /// time to ask the card whether it lost anything
    pub fn due(&mut self, now: Instant) -> bool {
        if !std::mem::take(&mut self.suspect) && self.asked.is_some_and(|t| now.saturating_duration_since(t) < ASK) {
            return false;
        }
        self.asked = Some(now);
        true
    }

    /// worth a line in the log: the first few, then now and then
    pub fn worth_a_line(&self) -> bool {
        self.row < 3 || self.row % 20 == 0
    }
}

/// (a test build's stand-in for a card that fails: the file BEDROCK_CARD_TEST names holds how many
/// more times it's lost and how many tries to set it up fail, "2 3")
#[cfg(feature = "cardtest")]
pub fn pretend(renewing: bool) -> bool {
    let Some(f) = std::env::var_os("BEDROCK_CARD_TEST") else { return false };
    let Ok(t) = std::fs::read_to_string(&f) else { return false };
    let mut n: Vec<u32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    n.resize(2, 0);
    let i = renewing as usize;
    // (still lost while a try would fail)
    if n[i] == 0 {
        return !renewing && n[1] > 0;
    }
    n[i] -= 1;
    let _ = std::fs::write(&f, format!("{} {}", n[0], n[1]));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_up_at_once_then_less_and_less_often() {
        let mut l = Lost::default();
        let t = Instant::now();
        assert_eq!(l.wait(t), Duration::ZERO);
        let waits: Vec<_> = (1..200u64).map(|i| l.wait(t + Duration::from_millis(i))).collect();
        assert_eq!(waits[0], Duration::from_millis(100));
        assert!(waits.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*waits.last().unwrap(), LONGEST);
        // (ten quiet seconds: the next is a new one)
        assert_eq!(l.wait(t + Duration::from_secs(60)), Duration::ZERO);
    }

    #[test]
    fn asked_now_and_then_and_after_a_failed_drawing() {
        let mut l = Lost::default();
        let t = Instant::now();
        assert!(l.due(t));
        assert!(!l.due(t + Duration::from_millis(4)));
        l.suspect = true;
        assert!(l.due(t + Duration::from_millis(5)));
        assert!(!l.due(t + Duration::from_millis(9)));
        assert!(l.due(t + Duration::from_millis(60)));
    }
}
