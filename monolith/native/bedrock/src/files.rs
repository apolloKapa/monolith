//! How many files Bedrock may have open at once. Each app's connection, each of its pictures and
//! each clipboard hand-over is one, and a session starts with 1024 allowed: out of them, the next
//! app to connect ended the session. The programs started from here get back what was allowed
//! before (old ones count on it)

use std::sync::OnceLock;

static BEFORE: OnceLock<libc::rlimit> = OnceLock::new();

/// (the most that's ever of use here)
const ENOUGH: libc::rlim_t = 65536;

/// as many as it may, called once at the start
pub fn more() {
    unsafe {
        let mut l: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) != 0 {
            return;
        }
        let most = l.rlim_max.min(ENOUGH);
        if l.rlim_cur >= most {
            return;
        }
        let new = libc::rlimit { rlim_cur: most, rlim_max: l.rlim_max };
        if libc::setrlimit(libc::RLIMIT_NOFILE, &new) == 0 {
            let _ = BEFORE.set(l);
        }
    }
}

/// what was allowed before, for a program about to start (between fork and exec: nothing here
/// allocates or waits)
pub fn as_before() {
    if let Some(l) = BEFORE.get() {
        unsafe {
            libc::setrlimit(libc::RLIMIT_NOFILE, l);
        }
    }
}
