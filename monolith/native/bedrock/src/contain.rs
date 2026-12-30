//! A panic in the main loop's own work (a screen's frame, a timer, the keyboard, a screen plugged
//! in) ended the session, every open app with it. It's caught instead: it's in the log as before,
//! with a line saying the session goes on, and the screens are set up and drawn again in case the
//! panic left one half done. So many in a row that something lasting must be broken: Bedrock ends,
//! as it did at the first. (What handles an app's request is caught closer by, in the vendored
//! wayland-backend: `contained`. There only that app is closed.)

use std::time::Instant;

/// how many caught panics in how many seconds are too many
const TOO_MANY: (usize, u64) = (5, 30);

/// the times of the last ones, the old ones forgotten: true when that's too many
fn note(when: &mut Vec<Instant>, now: Instant) -> bool {
    when.retain(|t| now.saturating_duration_since(*t).as_secs() < TOO_MANY.1);
    when.push(now);
    when.len() >= TOO_MANY.0
}

/// one turn of the loop; None: it panicked, and was caught
pub fn turn<R>(f: impl FnOnce() -> R) -> Option<R> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            static WHEN: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
            let mut when = WHEN.lock().unwrap_or_else(|e| e.into_inner());
            if note(&mut when, Instant::now()) {
                tracing::error!("{} panics within {} s: Bedrock ends itself (back to the login screen)", when.len(), TOO_MANY.1);
                eprintln!("bedrock: too many panics, exiting");
                std::process::abort();
            }
            tracing::error!("that panic came in the main loop: a bug in Bedrock. The session goes on, the screens are set up again (please report the lines above)");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn one_panic_is_caught_and_only_many_in_a_row_end_it() {
        // (the panic's own lines stay out of the test's output)
        let was = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let got = turn(|| -> u32 { panic!("a bug") });
        std::panic::set_hook(was);
        assert_eq!(got, None);
        assert_eq!(turn(|| 7), Some(7));
        let t = Instant::now();
        let mut when = Vec::new();
        // (four in a row: on; a fifth: no more. A minute later it counts from one again)
        for i in 0..4 {
            assert!(!note(&mut when, t + Duration::from_secs(i)));
        }
        assert!(note(&mut when, t + Duration::from_secs(5)));
        assert!(!note(&mut when, t + Duration::from_secs(70)));
        assert_eq!(when.len(), 1);
    }
}
