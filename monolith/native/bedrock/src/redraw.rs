//! When the screens are drawn again. A screen is drawn after each change; when a pass finds
//! nothing changed and nothing is moving, it rests (one look every IDLE_POLL in case a change came
//! some way nobody said) instead of looking again at every refresh as Anvil did: 60 to 165 passes a
//! second per screen on a still desktop. Anything that may change the picture says so here; the
//! main loop then draws the resting screens at once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static DIRTY: AtomicBool = AtomicBool::new(false);

/// how often a resting screen looks anyway (the most a change nobody announced waits)
pub const IDLE_POLL: Duration = Duration::from_millis(200);

/// something may look different now: a client's request, input, an IPC command
pub fn dirty() {
    DIRTY.store(true, Ordering::Relaxed);
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// how often that was said so far: the same number again, and nothing was since (share.rs)
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// whether anything said so since the last ask
pub fn take() -> bool {
    DIRTY.swap(false, Ordering::Relaxed)
}

static MISSED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// a resting screen's own look found something to draw: a change nobody said (BEDROCK_REDRAW_LOG
/// reports them; each is a wake missing somewhere)
pub fn missed() {
    if std::env::var_os("BEDROCK_REDRAW_LOG").is_some() {
        let n = MISSED.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::info!("redraw: a resting screen's look found a change nobody said ({n} so far)");
    }
}

/// after a pass: rest, or look again next refresh. Rests only when the pass drew nothing and
/// nothing moves by itself (an animation, an animated pointer, a commit waiting for its time)
/// (BEDROCK_REDRAW_ALWAYS=1: never rests, every refresh looked at as before)
pub fn rest(drew: bool, moving: bool) -> bool {
    static ALWAYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !drew && !moving && !*ALWAYS.get_or_init(|| std::env::var_os("BEDROCK_REDRAW_ALWAYS").is_some_and(|v| v == "1"))
}

/// Bedrock's frame log, `bedrock msg debug-frames` (again: off): each screen's passes while
/// something moves, and any slow pass, said in the log with how long it took and how long since
/// that screen's last. For "it's laggy" on real screens, which a nested test doesn't show: a long
/// pass is the drawing; a long time since the last with short passes is the loop held elsewhere
pub static FRAME_TRACE: AtomicBool = AtomicBool::new(false);

/// a pass slower than this is said even when nothing moves
const SLOW: Duration = Duration::from_millis(4);

/// whether the last pass put a window's own picture straight on the screen (no drawing: a
/// fullscreen game), set by the udev pass for trace_frame
pub static SCANOUT: AtomicBool = AtomicBool::new(false);

pub fn trace_frame(output: &str, took: Duration, moving: bool) {
    if !FRAME_TRACE.load(Ordering::Relaxed) {
        return;
    }
    // (each second, each screen's passes summed up: a game's frames aren't "moving" ones, and a
    // line for each of 240 a second said nothing. How many, how long, how many straight on screen)
    {
        type Sum = (String, std::time::Instant, u32, Duration, Duration, u32);
        static SUMS: std::sync::Mutex<Vec<Sum>> = std::sync::Mutex::new(Vec::new());
        let mut sums = SUMS.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        if !sums.iter().any(|s| s.0 == output) {
            sums.push((output.to_string(), now, 0, Duration::ZERO, Duration::ZERO, 0));
        }
        if let Some(s) = sums.iter_mut().find(|s| s.0 == output) {
            s.2 += 1;
            s.3 += took;
            s.4 = s.4.max(took);
            s.5 += SCANOUT.swap(false, Ordering::Relaxed) as u32;
            if now.duration_since(s.1) >= Duration::from_secs(1) {
                let ms = |d: Duration| d.as_secs_f64() * 1000.0;
                tracing::info!("frames: {output} {} passes in {:.1} s, {:.3} ms each, longest {:.2} ms, {} straight on screen (no drawing)", s.2, now.duration_since(s.1).as_secs_f64(), ms(s.3) / s.2 as f64, ms(s.4), s.5);
                *s = (output.to_string(), now, 0, Duration::ZERO, Duration::ZERO, 0);
            }
        }
    }
    static LAST: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let since = match last.iter_mut().find(|(o, _)| o == output) {
        Some((_, t)) => Some(now.duration_since(std::mem::replace(t, now))),
        None => {
            last.push((output.to_string(), now));
            None
        }
    };
    if moving || took >= SLOW {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        tracing::info!("frames: {output} pass {:.2} ms, {} since its last{}", ms(took), since.map_or("first".into(), |d| format!("{:.1} ms", ms(d))), if moving { "" } else { " (nothing moving)" });
    }
}

/// the main loop's own work after its events (moving windows along, the scene's look): said when slow
/// BEDROCK_REDRAW_LOG: the main loop's own work per pass (the WM's tick, the space, the scene's
/// signature), summed and said every 5 s with the passes, to measure what each pass costs
pub fn loop_stats(took: Duration) {
    use std::sync::atomic::AtomicU64;
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("BEDROCK_REDRAW_LOG").is_some()) {
        return;
    }
    static N: AtomicU64 = AtomicU64::new(0);
    static NS: AtomicU64 = AtomicU64::new(0);
    static SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    N.fetch_add(1, Ordering::Relaxed);
    NS.fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
    let mut g = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let t = g.get_or_insert_with(std::time::Instant::now);
    if t.elapsed() >= Duration::from_secs(5) {
        let (n, ns) = (N.swap(0, Ordering::Relaxed), NS.swap(0, Ordering::Relaxed));
        tracing::info!("loop: {n} passes in 5 s, their own work {:.1} ms in all ({:.1} µs each)", ns as f64 / 1e6, if n > 0 { ns as f64 / n as f64 / 1e3 } else { 0.0 });
        *t = std::time::Instant::now();
    }
}

pub fn trace_loop(took: Duration) {
    if FRAME_TRACE.load(Ordering::Relaxed) && took >= SLOW {
        tracing::info!("frames: the main loop's own work took {:.2} ms", took.as_secs_f64() * 1000.0);
    }
}

/// what may go straight to a screen's own planes instead of being drawn into its picture
/// (`bedrock msg planes all|normal|none`): 2 all of them (Smithay's default: small surfaces such as
/// the bar on overlay planes too), 1 a fullscreen window and the pointer only (as niri), 0 nothing.
/// 1 by default: with overlay planes on, both screens' first rows flashed white under fullscreen video
pub static PLANES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// a mark in the frame log (what was just done: a workspace switch)
pub fn trace_note(what: &str) {
    if FRAME_TRACE.load(Ordering::Relaxed) {
        tracing::info!("frames: {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rests_only_when_still() {
        assert!(rest(false, false));
        assert!(!rest(true, false), "drew: the next vblank brings the next pass");
        assert!(!rest(false, true), "an animation between two drawn frames keeps looking");
        dirty();
        assert!(take());
        assert!(!take(), "said once, taken once");
    }
}
