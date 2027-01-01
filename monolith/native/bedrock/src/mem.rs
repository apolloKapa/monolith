//! Bedrock's memory: kept small, and looked at.
//!
//! - `tune()`: the allocator set up once at the start (glibc only; elsewhere nothing).
//! - `rest()`: free memory handed back to the system when the desktop has gone quiet.
//! - `report()`: what `bedrock ipc mem` answers.
//!
//! BEDROCK_MEM_TUNE=0 leaves all of it out (to compare).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
/// how many times free memory was handed back, and how much in all (kB)
static RESTS: AtomicU64 = AtomicU64::new(0);
static GIVEN: AtomicU64 = AtomicU64::new(0);
/// the longest a hand-back took (microseconds)
static REST_US: AtomicU64 = AtomicU64::new(0);

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod gnu {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub struct Mallinfo2 {
        pub arena: usize,
        pub ordblks: usize,
        pub smblks: usize,
        pub hblks: usize,
        pub hblkhd: usize,
        pub usmblks: usize,
        pub fsmblks: usize,
        pub uordblks: usize,
        pub fordblks: usize,
        pub keepcost: usize,
    }
    extern "C" {
        pub fn mallinfo2() -> Mallinfo2;
        pub fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
        pub fn malloc_trim(pad: usize) -> libc::c_int;
    }
    pub const M_TRIM_THRESHOLD: libc::c_int = -1;
    pub const M_TOP_PAD: libc::c_int = -2;
    pub const M_MMAP_THRESHOLD: libc::c_int = -3;
    pub const M_ARENA_MAX: libc::c_int = -8;
}

/// The allocator set up for a program that runs for days: called first thing, before any thread.
///
/// glibc's own way keeps what a big short-lived buffer needed (a screenshot is 15 MB, a window's
/// picture for Alt+Tab, a font file) inside the heap for good once the first one was freed (its
/// limit for "big" grows to that size), and gives every thread its own heap that never shrinks.
/// Here: a buffer of 128 kB or more always gets memory of its own, gone the moment it's freed; the
/// heap's free end goes back to the system past 256 kB; two heaps at most.
pub fn tune() {
    if std::env::var("BEDROCK_MEM_TUNE").is_ok_and(|v| v == "0") {
        return;
    }
    ON.store(true, Ordering::Relaxed);
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        // (no M_MMAP_THRESHOLD or M_TOP_PAD: every big buffer of every frame came fresh from the
        // system, zeroed page by page, and workspace switches lagged; rest() gives memory back)
        gnu::mallopt(gnu::M_TRIM_THRESHOLD, 256 * 1024);
        gnu::mallopt(gnu::M_ARENA_MAX, 2);
    }
}

/// Free memory inside the heap handed back to the system. A few milliseconds at most: called when
/// nothing is being drawn (redraw.rs), never while a frame waits. Answers the kB given back
pub fn rest() -> u64 {
    if !ON.load(Ordering::Relaxed) {
        return 0;
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let before = unsafe { gnu::mallinfo2() };
        let t = std::time::Instant::now();
        unsafe { gnu::malloc_trim(64 * 1024) };
        REST_US.fetch_max(t.elapsed().as_micros() as u64, Ordering::Relaxed);
        let after = unsafe { gnu::mallinfo2() };
        // (what the heap holds from the system went down by this much: its end cut off. Free pages
        // in its middle are given back too, but only the system's own count shows those)
        let kb = (before.arena.saturating_sub(after.arena) / 1024) as u64;
        RESTS.fetch_add(1, Ordering::Relaxed);
        GIVEN.fetch_add(kb, Ordering::Relaxed);
        return kb;
    }
    #[allow(unreachable_code)]
    0
}

/// how many times code read once was let go of, how much in all (kB), the longest one (µs)
static CODE_RESTS: AtomicU64 = AtomicU64::new(0);
static CODE_KB: AtomicU64 = AtomicU64::new(0);
static CODE_US: AtomicU64 = AtomicU64::new(0);

/// Program code that was read once and isn't needed again, let go of (coderest.rs): the kB it
/// went down by. Starting up runs the graphics driver's and its compiler's code (LLVM: 33 MB of
/// the 68 a task manager counted as Bedrock's from files on the owner's computer), read once and
/// never again. A few milliseconds of looking through the address space: `code_tick` does it on
/// a thread of its own, so no frame ever waits for it
pub fn code_rest() -> u64 {
    if !ON.load(Ordering::Relaxed) {
        return 0;
    }
    let t = std::time::Instant::now();
    let kb = crate::coderest::rest();
    CODE_US.fetch_max(t.elapsed().as_micros() as u64, Ordering::Relaxed);
    CODE_RESTS.fetch_add(1, Ordering::Relaxed);
    CODE_KB.fetch_add(kb, Ordering::Relaxed);
    kb
}
use crate::coderest::file_kb;

thread_local! {
    /// (when code was last let go of, and what was counted from files once things had settled after)
    static CODE: std::cell::Cell<(Option<std::time::Instant>, Option<u64>)> = const { std::cell::Cell::new((None, None)) };
    static BORN: std::time::Instant = std::time::Instant::now();
}
/// (on its own thread, behind everything else: the loop goes on meanwhile)
pub fn code_rest_aside() {
    let _ = std::thread::Builder::new().name("code-rest".into()).spawn(|| {
        code_rest();
    });
}
/// At a quiet turn of the loop: half a minute after the start (what starting up needed), then
/// when what's counted from files has grown by 8 MB over what it settled at, once a minute at most
fn code_tick(now: std::time::Instant) {
    let (last, base) = CODE.get();
    let Some(last) = last else {
        if BORN.with(|b| b.elapsed().as_secs()) >= 30 {
            code_rest_aside();
            CODE.set((Some(now), None));
        }
        return;
    };
    let since = now.duration_since(last).as_secs();
    if since < 20 {
        return;
    }
    let Some(base) = base else {
        CODE.set((Some(last), Some(file_kb())));
        return;
    };
    if since < 60 {
        return;
    }
    if file_kb() >= base + 8192 {
        code_rest_aside();
        CODE.set((Some(now), None));
    } else {
        // (looked at again in a minute)
        CODE.set((Some(now), Some(base)));
    }
}

thread_local! {
    /// (the main loop's: when the apps' buffers were last looked at, when free memory was last
    /// handed back, whether anything happened since)
    static TICK: std::cell::Cell<Option<(std::time::Instant, std::time::Instant, bool)>> = const { std::cell::Cell::new(None) };
}
/// how many of the apps' buffers were let go of, and their kB in all
static POOLS: AtomicU64 = AtomicU64::new(0);
static POOL_KB: AtomicU64 = AtomicU64::new(0);

/// how often the apps' buffers are looked at: one not read between two looks is let go of
// (two minutes: at ten seconds the windows of another workspace were let go of and read
// again at each switch)
const LOOK: std::time::Duration = std::time::Duration::from_secs(120);
/// free memory is handed back no more often than this, at a turn of the loop where nothing changed
/// (a clock with seconds changes something every second: a longer quiet never came)
const REST: std::time::Duration = std::time::Duration::from_secs(60);

/// Called by the main loop each time round (`busy`: something changed on the desktop this time).
/// Costs a look at the clock. Every ten seconds the apps' picture buffers that weren't read since
/// the last look are let go of (their pages are the apps'; Bedrock's hold on them comes back at the
/// next read); once a minute, if something happened since and nothing does right now, free memory
/// goes back to the system
pub fn tick(busy: bool) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let now = std::time::Instant::now();
    let (mut looked, mut rested, mut dirty) = TICK.get().unwrap_or((now, now, true));
    if busy {
        dirty = true;
    }
    if now.duration_since(looked) >= LOOK {
        looked = now;
        let (pools, bytes) = smithay::wayland::shm::rest_unread();
        POOLS.fetch_add(pools as u64, Ordering::Relaxed);
        POOL_KB.fetch_add((bytes / 1024) as u64, Ordering::Relaxed);
    }
    if dirty && !busy && now.duration_since(rested) >= REST {
        rested = now;
        dirty = false;
        rest();
    }
    if !busy {
        code_tick(now);
    }
    TICK.set(Some((looked, rested, dirty)));
}

/// a line of /proc/self/status or smaps_rollup as kB
fn kb_of(text: &str, key: &str) -> u64 {
    text.lines().find_map(|l| l.strip_prefix(key)).and_then(|r| r.trim_start_matches(':').split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

/// What `bedrock ipc mem` answers, all in kB:
/// `rss` what's in memory now (`anon` its own data, `file` program and library code, `shm` the
/// apps' picture buffers it reads), `pss` its fair share, `swap`, `peak`; `heap` what the
/// allocator holds from the system, `used` what's in use of it, `free` what's free inside it,
/// `big` buffers with memory of their own; `threads`; `rests` times free memory went back and
/// `given_back` how much (`rest_us` the longest one took, microseconds); `buffers_let_go` the apps'
/// buffers not read for a while; `code_rests` times code read once was let go of, `code_let_go_kb`
/// how much in all, `code_rest_us` the longest one; `glass` the pictures kept of what's behind glass (`glass_kb` on
/// the graphics card, `glass_draws` times one was drawn again)
pub fn report() -> serde_json::Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let roll = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let mut v = serde_json::json!({
        "rss": kb_of(&status, "VmRSS"), "anon": kb_of(&status, "RssAnon"), "file": kb_of(&status, "RssFile"), "shm": kb_of(&status, "RssShmem"),
        "swap": kb_of(&status, "VmSwap"), "peak": kb_of(&status, "VmHWM"), "pss": kb_of(&roll, "Pss"),
        "threads": kb_of(&status, "Threads"), "tuned": ON.load(Ordering::Relaxed),
        "rests": RESTS.load(Ordering::Relaxed), "given_back": GIVEN.load(Ordering::Relaxed), "rest_us": REST_US.load(Ordering::Relaxed),
        "buffers_let_go": POOLS.load(Ordering::Relaxed), "buffers_let_go_kb": POOL_KB.load(Ordering::Relaxed),
        "code_rests": CODE_RESTS.load(Ordering::Relaxed), "code_let_go_kb": CODE_KB.load(Ordering::Relaxed), "code_rest_us": CODE_US.load(Ordering::Relaxed),
    });
    // (the pictures kept for glass and see-through windows, behind.rs: the graphics card's memory)
    let glass = crate::behind::kept();
    v["glass_kb"] = glass.iter().map(|(_, _, s)| s.w as u64 * s.h as u64 * 4 / 1024).sum::<u64>().into();
    v["frost_kb"] = crate::behind::frosts_kb().into();
    v["glass"] = glass.iter().map(|(n, l, s)| format!("{n} {l:?} {}x{}", s.w, s.h)).collect::<Vec<_>>().into();
    v["glass_draws"] = crate::behind::draws().into();
    // (whose graphics driver: NVIDIA's counts its own memory as this program's)
    v["drivers"] = crate::nvpool::drivers().into();
    if crate::nvpool::nvidia() {
        v["nvidia_pool_off"] = std::env::var_os("HOME").is_some_and(|h| crate::nvpool::file(std::path::Path::new(&h)).exists()).into();
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let m = unsafe { gnu::mallinfo2() };
        v["heap"] = (m.arena / 1024).into();
        v["used"] = (m.uordblks / 1024).into();
        v["free"] = (m.fordblks / 1024).into();
        v["big"] = (m.hblkhd / 1024).into();
        v["big_count"] = m.hblks.into();
    }
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_report_has_its_numbers() {
        let v = super::report();
        assert!(v["rss"].as_u64().unwrap_or(0) > 0, "{v}");
        assert!(v["threads"].as_u64().unwrap_or(0) >= 1, "{v}");
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        assert!(v["used"].as_u64().unwrap_or(0) > 0, "{v}");
    }

    // (an app's buffer that isn't read for a while is let go of, and nothing of it is lost)
    #[test]
    #[cfg(target_os = "linux")]
    fn an_unread_buffer_is_let_go_and_keeps_its_data() {
        smithay::wayland::shm::rest_unread_selftest().unwrap();
    }

    #[test]
    fn a_rest_without_the_tune_does_nothing() {
        // (the tests run without tune(): nothing is trimmed, nothing counted)
        if !super::ON.load(std::sync::atomic::Ordering::Relaxed) {
            assert_eq!(super::rest(), 0);
        }
    }
}
