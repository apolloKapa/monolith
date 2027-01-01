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
#[track_caller]
pub fn dirty() {
    DIRTY.store(true, Ordering::Relaxed);
    CHANGES.fetch_add(1, Ordering::Relaxed);
    if crate::part::on() {
        SAID_ALL.fetch_add(1, Ordering::Relaxed);
        let at = std::panic::Location::caller();
        let mut w = WHO.lock().unwrap_or_else(|e| e.into_inner());
        match w.iter_mut().find(|x| x.0 == at.file() && x.1 == at.line()) {
            Some(x) => x.2 += 1,
            None => w.push((at.file(), at.line(), 1)),
        }
    }
}

/// (for BEDROCK_REDRAW_LOG: who said so, by the line it was said at)
static WHO: std::sync::Mutex<Vec<(&'static str, u32, u64)>> = std::sync::Mutex::new(Vec::new());

fn who_said() -> String {
    let mut w = std::mem::take(&mut *WHO.lock().unwrap_or_else(|e| e.into_inner()));
    w.sort_by_key(|x| std::cmp::Reverse(x.2));
    w.iter().take(6).map(|(f, l, n)| format!(" {}:{l} {n}", f.rsplit('/').next().unwrap_or(f))).collect()
}

/// (for BEDROCK_REDRAW_LOG: how often something said the picture may have changed)
static SAID_ALL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);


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

/// How long after a refresh the next picture is drawn, in thousandths of the time between two
/// refreshes (`bedrock msg repaint-delay N`, BEDROCK_REPAINT_DELAY). 0: at once. It was 600, as
/// Anvil has it, to show an app's frame a little sooner: at 240 Hz that left 1.7 ms to draw and
/// hand over the picture, and it was missed for one refresh in ten (the owner's two 240 Hz
/// screens, measured 27 December: 9 to 12 % of the refreshes skipped with a new frame always
/// there). niri and Hyprland draw at once
pub static DELAY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// the delay from BEDROCK_REPAINT_DELAY, once at the start
pub fn delay_from_env() {
    if let Some(n) = std::env::var("BEDROCK_REPAINT_DELAY").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        DELAY.store(n.min(900), Ordering::Relaxed);
    }
}

/// A screen's refreshes counted (real ones, and the reckoned ones of a screen that draws nothing):
/// a surface is told to draw its next frame once in each, not at every pass. Kept with the
/// output; a screen without it (the nested window) tells at each pass, as before
pub struct Cycle(pub std::sync::atomic::AtomicU32);

/// which refresh `output` is in, if it counts them
pub fn cycle(output: &smithay::output::Output) -> Option<u32> {
    output.user_data().get::<Cycle>().map(|c| c.0.load(Ordering::Relaxed))
}

/// the next refresh of `output` has begun
pub fn next_cycle(output: &smithay::output::Output) {
    output.user_data().insert_if_missing_threadsafe(|| Cycle(std::sync::atomic::AtomicU32::new(0)));
    if let Some(c) = output.user_data().get::<Cycle>() {
        c.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// an app's new picture came for a screen that waits for a reckoned refresh (kept with the output)
struct Fresh(AtomicBool);

/// a new picture of an app took effect that `output` shows
pub fn fresh(output: &smithay::output::Output) {
    output.user_data().insert_if_missing_threadsafe(|| Fresh(AtomicBool::new(false)));
    if let Some(f) = output.user_data().get::<Fresh>() {
        f.0.store(true, Ordering::Relaxed);
    }
}

/// whether one came since the last ask
pub fn fresh_take(output: &smithay::output::Output) -> bool {
    output.user_data().get::<Fresh>().is_some_and(|f| f.0.swap(false, Ordering::Relaxed))
}

/// how many passes that turn out to draw nothing an app's pictures may bring within one refresh
const EARLY: u8 = 2;

/// A screen drew nothing at its last refresh and waits for when the next would be. Is it drawn now
/// all the same? When an app's new picture came (`fresh`): it's late for the last refresh and in
/// time for the next. It waited for that one to pass and was shown at the one after, and the app
/// was told to go on only then: a game a little slower than the screen got half its frames (#141:
/// 4.4 ms a frame on a 240 Hz screen, 227 a second possible, 120 shown). Nothing else (the mouse
/// on another screen), and not again and again for pictures with nothing new in them (`empty` so
/// far): that was 2000 passes a second
pub fn early(fresh: bool, empty: u8) -> bool {
    fresh && empty < EARLY
}

/// the frame log's counts for a screen since its last line: pictures handed to the screen, and
/// refreshes that went by without one although the next was drawn in time (a picture late)
static FLIPS: std::sync::Mutex<Vec<(String, u32, u32)>> = std::sync::Mutex::new(Vec::new());

/// a picture of `output` was shown; `skipped`: refreshes that passed between it and the one before
/// though it was handed over within one
pub fn shown(output: &str, skipped: u32) {
    if !FRAME_TRACE.load(Ordering::Relaxed) {
        return;
    }
    let mut f = FLIPS.lock().unwrap_or_else(|e| e.into_inner());
    match f.iter_mut().find(|x| x.0 == output) {
        Some(x) => { x.1 += 1; x.2 += skipped; }
        None => f.push((output.to_string(), 1, skipped)),
    }
}

fn shown_take(output: &str) -> (u32, u32) {
    let mut f = FLIPS.lock().unwrap_or_else(|e| e.into_inner());
    f.iter_mut().find(|x| x.0 == output).map(|x| { let r = (x.1, x.2); x.1 = 0; x.2 = 0; r }).unwrap_or((0, 0))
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
                let (flips, late) = shown_take(output);
                tracing::info!("frames: {output} {} passes in {:.1} s, {:.3} ms each, longest {:.2} ms, {} straight on screen (no drawing); {flips} pictures shown, {late} refreshes skipped with one due", s.2, now.duration_since(s.1).as_secs_f64(), ms(s.3) / s.2 as f64, ms(s.4), s.5);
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
        tracing::info!("loop: {n} passes in 5 s, their own work {:.1} ms in all ({:.1} µs each); a change said {} times (by{}){}", ns as f64 / 1e6, if n > 0 { ns as f64 / n as f64 / 1e3 } else { 0.0 }, SAID_ALL.swap(0, Ordering::Relaxed), who_said(), crate::part::say());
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

    /// One change, one picture: the next buffer being older isn't a reason to draw (vendored
    /// smithay, `only_new`), and what it lacks is drawn with the next change
    #[test]
    fn nothing_new_is_not_drawn_again() {
        use smithay::backend::renderer::damage::OutputDamageTracker;
        use smithay::backend::renderer::element::{solid::SolidColorRenderElement, Id, Kind};
        use smithay::utils::{Physical, Rectangle, Transform};
        let (id, other) = (Id::new(), Id::new());
        let boxed = |id: &Id, x: i32, n: usize| SolidColorRenderElement::new(id.clone(), Rectangle::<i32, Physical>::new((x, 0).into(), (10, 10).into()), n, [1.0f32, 0.0, 0.0, 1.0], Kind::Unspecified);
        for only_new in [false, true] {
            let mut t = OutputDamageTracker::new((100, 100), 1.0, Transform::Normal);
            t.only_new(only_new);
            let mut ask = |age: usize, a: usize, b: usize| {
                let els = [boxed(&id, 0, a), boxed(&other, 50, b)];
                t.damage_output(age, &els).unwrap().0.map(|d| d.iter().map(|r| r.loc.x).collect::<Vec<_>>())
            };
            // (new buffers: all of it, whatever the switch says)
            assert!(ask(0, 1, 1).is_some());
            assert!(ask(0, 1, 1).is_some());
            // a change: drawn. Then nothing: only the other buffer is behind
            assert_eq!(ask(2, 2, 1), Some(vec![0]));
            assert_eq!(ask(2, 2, 1), (!only_new).then(|| vec![0]));
            // another change: what that buffer lacked comes along
            if only_new {
                let mut d = ask(2, 2, 2).unwrap();
                d.sort();
                assert_eq!(d, vec![0, 50]);
                assert_eq!(ask(1, 2, 2), None);
            }
        }
    }

    /// An app's late picture is drawn at once; nothing else is, and empty ones only so often
    #[test]
    fn a_late_picture_is_drawn_at_once() {
        assert!(early(true, 0));
        assert!(!early(false, 0));
        assert!(!early(true, EARLY));
        let o = smithay::output::Output::new("T-1".into(), smithay::output::PhysicalProperties {
            size: (0, 0).into(), subpixel: smithay::output::Subpixel::Unknown, make: "".into(), model: "".into(),
        });
        assert!(!fresh_take(&o));
        fresh(&o);
        assert!(fresh_take(&o));
        assert!(!fresh_take(&o));
    }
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
