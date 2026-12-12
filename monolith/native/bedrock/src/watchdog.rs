//! A stuck compositor ends itself: the main loop beats each turn; when it hasn't for
//! STALL seconds (a wait that never ends somewhere), Bedrock says so in its log and exits. The
//! screens and keys go back to the login screen instead of a frozen desktop that only the power
//! button gets out of.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static BEAT: AtomicU64 = AtomicU64::new(0);
/// the main loop's thread, to ask where it's stuck
static MAIN: AtomicU64 = AtomicU64::new(0);

/// (on the stuck thread itself, from the watchdog's signal: where it is, into the log. Not
/// strictly safe inside a signal handler; it's the last thing Bedrock does, and says why it ends)
extern "C" fn where_stuck(_: libc::c_int) {
    let bt = std::backtrace::Backtrace::force_capture();
    eprintln!("bedrock: the main loop is stuck here:\n{bt}");
}
const STALL: u64 = 10;

/// seconds since Bedrock started, on the monotonic clock (it stands still while the PC sleeps)
fn now() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs()
}

/// once a turn of the main loop
pub fn beat() {
    BEAT.store(now(), Ordering::Relaxed);
}

/// the watching thread (BEDROCK_WATCHDOG=0: none)
pub fn start() {
    if std::env::var("BEDROCK_WATCHDOG").is_ok_and(|v| v == "0") {
        return;
    }
    beat();
    MAIN.store(unsafe { libc::pthread_self() } as u64, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGUSR2, where_stuck as *const () as libc::sighandler_t);
    }
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(|| loop {
        std::thread::sleep(Duration::from_secs(1));
        let last = BEAT.load(Ordering::Relaxed);
        let t = now();
        if t - last >= STALL {
            tracing::error!("the main loop has been stuck for {} s: Bedrock ends itself (back to the login screen)", t - last);
            eprintln!("bedrock: stuck for {} s, exiting", t - last);
            unsafe {
                libc::pthread_kill(MAIN.load(Ordering::Relaxed) as libc::pthread_t, libc::SIGUSR2);
            }
            std::thread::sleep(Duration::from_secs(2));
            std::process::exit(70);
        }
    });
}
