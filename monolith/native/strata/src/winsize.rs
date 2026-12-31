//! The window's size from last time (monolith #125): it opened 1040 × 680 every time, whatever it
//! was dragged to before. Kept a moment after it changes, read at the next start. The window other
//! apps choose files in has a size of its own.

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const USUAL: [f32; 2] = [1040.0, 680.0];
pub const LEAST: [f32; 2] = [460.0, 320.0];

fn file(pick: bool) -> PathBuf { crate::util::state_dir().join("strata").join(if pick { "window-pick" } else { "window" }) }

/// "1280x760" as a size, when it is one a window can have
pub fn parse(t: &str) -> Option<[f32; 2]> {
    let (w, h) = t.trim().split_once('x')?;
    let (w, h): (f32, f32) = (w.parse().ok()?, h.parse().ok()?);
    (w.is_finite() && h.is_finite() && w >= LEAST[0] && h >= LEAST[1] && w <= 16384.0 && h <= 16384.0).then_some([w.round(), h.round()])
}

/// the size to open with
pub fn at_start(pick: bool) -> [f32; 2] { std::fs::read_to_string(file(pick)).ok().and_then(|t| parse(&t)).unwrap_or(USUAL) }

struct Seen { now: [f32; 2], since: Instant, kept: [f32; 2] }
thread_local! { static SEEN: std::cell::RefCell<Option<Seen>> = const { std::cell::RefCell::new(None) }; }

/// every frame: the size written down once it has stayed the same for a moment. Not while the
/// window fills the screen: that isn't a size to open with
pub fn frame(ctx: &egui::Context, pick: bool) {
    let (rect, big) = ctx.input(|i| { let v = i.viewport(); (v.inner_rect, v.maximized == Some(true) || v.fullscreen == Some(true)) });
    let Some(size) = rect.map(|r| [r.width().round(), r.height().round()]).filter(|s| s[0] >= LEAST[0] && s[1] >= LEAST[1]) else { return };
    if big { return; }
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        let seen = s.get_or_insert_with(|| Seen { now: size, since: Instant::now(), kept: at_start(pick) });
        if seen.now != size { seen.now = size; seen.since = Instant::now(); }
        if seen.kept == size { return; }
        let wait = Duration::from_millis(700);
        if seen.since.elapsed() < wait { ctx.request_repaint_after(wait); return; }
        let f = file(pick);
        // (it can't be written: not tried again for this size)
        if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(&f, format!("{}x{}\n", size[0], size[1]));
        seen.kept = size;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_kept_size_is_read_and_a_wrong_one_is_not() {
        assert_eq!(parse("1280x760\n"), Some([1280.0, 760.0]));
        assert_eq!(parse("1280.4x760.6"), Some([1280.0, 761.0]));
        for bad in ["", "x", "1280", "100x100", "1280x-5", "nanx700", "99999x700", "1280 760"] { assert_eq!(parse(bad), None, "{bad}"); }
    }
}
