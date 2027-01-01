//! A test build's CPU sampler (`--features cpuprof`, with `BEDROCK_CPUPROF=FILE`): every half
//! millisecond of processor time the program spends, where it is (its call stack) is kept, and
//! every ten seconds all of them are written to FILE, with the program's map so they can be named
//! (`h-harness/cpu/names.py`). Never in a build that's installed: a signal handler that walks the
//! stack is only safe enough for measuring

use std::sync::atomic::{AtomicUsize, Ordering};

const DEPTH: usize = 48;
const MOST: usize = 60_000;

static mut STACKS: [[usize; DEPTH]; MOST] = [[0; DEPTH]; MOST];
static N: AtomicUsize = AtomicUsize::new(0);
static mut FILE: Option<String> = None;

extern "C" fn tick(_: libc::c_int) {
    let i = N.fetch_add(1, Ordering::Relaxed);
    if i >= MOST {
        return;
    }
    unsafe {
        let row = &raw mut STACKS[i];
        let n = libc::backtrace((*row).as_mut_ptr() as *mut *mut libc::c_void, DEPTH as i32) as usize;
        if n < DEPTH {
            (*row)[n] = 0;
        }
    }
}

pub fn start() {
    let Some(file) = std::env::var("BEDROCK_CPUPROF").ok().filter(|f| !f.is_empty()) else { return };
    unsafe {
        // (the unwinder loaded now, not inside the handler)
        let mut warm = [std::ptr::null_mut::<libc::c_void>(); 4];
        libc::backtrace(warm.as_mut_ptr(), 4);
        FILE = Some(file);
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = tick as usize;
        sa.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGPROF, &sa, std::ptr::null_mut());
        let every = libc::timeval { tv_sec: 0, tv_usec: 500 };
        let t = libc::itimerval { it_interval: every, it_value: every };
        libc::setitimer(libc::ITIMER_PROF, &t, std::ptr::null_mut());
    }
    std::thread::Builder::new()
        .name("cpuprof".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(10));
            write();
        })
        .ok();
}

fn write() {
    use std::io::Write;
    let Some(file) = (unsafe { (*&raw const FILE).clone() }) else { return };
    let n = N.load(Ordering::Relaxed).min(MOST);
    let mut out = Vec::with_capacity(n * 200);
    let _ = writeln!(out, "SAMPLES {n} every 500 us");
    if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
        for l in maps.lines().filter(|l| l.contains(" r-xp ") || l.contains(" r--p 00000000 ")) {
            let _ = writeln!(out, "MAP {l}");
        }
    }
    for i in 0..n {
        let row = unsafe { &(*&raw const STACKS)[i] };
        let _ = write!(out, "S");
        for ip in row.iter().take_while(|ip| **ip != 0) {
            let _ = write!(out, " {ip:x}");
        }
        let _ = writeln!(out);
    }
    let _ = std::fs::write(format!("{file}.part"), out).and_then(|_| std::fs::rename(format!("{file}.part"), &file));
}
