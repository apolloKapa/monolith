//! Program code that was read once and isn't needed again, let go of.
//!
//! Starting up, opening Settings, a look through the wallpaper picker: each runs code (the
//! shell's own and its libraries') that the system then keeps counted as the shell's memory for
//! as long as it runs, though it's only a copy of files on disk: over half of what a task manager
//! shows for the shell at rest. Here that count is dropped when the shell has gone quiet: the
//! parts of files that are mapped read-only and that nothing was written into. What's needed
//! again comes back by itself from the system's file cache (no disk, a few millionths of a second
//! a page), so nothing is lost and nothing looks or runs different.
//!
//! Never the parts something was written into (a library's fixed-up tables): those would come
//! back as the file has them. `Anonymous: 0` in /proc/self/smaps says a part has none.

/// (MONOLITH_CODE_REST=0: never)
const OFF: &str = "MONOLITH_CODE_REST";

/// The parts of the address space that are a file's, read-only (or code), with nothing of this
/// program's own written into them, and in memory now: (start, end) from /proc/self/smaps
fn parts(smaps: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut now: Option<(usize, usize)> = None;
    let (mut rss, mut clean) = (0u64, true);
    let mut done = |now: &mut Option<(usize, usize)>, rss: u64, clean: bool| {
        if let Some(p) = now.take() {
            if rss > 0 && clean {
                out.push(p);
            }
        }
    };
    for l in smaps.lines() {
        let first = l.as_bytes().first().copied().unwrap_or(b' ');
        if first.is_ascii_hexdigit() && !first.is_ascii_uppercase() && l.contains('-') && l.split_whitespace().count() >= 5 {
            done(&mut now, rss, clean);
            (rss, clean) = (0, true);
            let mut w = l.split_whitespace();
            let (Some(range), Some(perms)) = (w.next(), w.next()) else { continue };
            let path = w.nth(3).unwrap_or("");
            // (a file's, private, read-only or code; not a device's memory)
            if !(perms == "r-xp" || perms == "r--p") || !path.starts_with('/') || path.starts_with("/dev/") {
                continue;
            }
            let Some((a, b)) = range.split_once('-') else { continue };
            let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) else { continue };
            if b > a {
                now = Some((a, b));
            }
        } else if now.is_some() {
            let kb = || l.split_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok()).unwrap_or(1);
            if l.starts_with("Rss:") {
                rss = kb();
            } else if (l.starts_with("Anonymous:") || l.starts_with("Private_Dirty:") || l.starts_with("Shared_Dirty:") || l.starts_with("Locked:") || l.starts_with("Swap:")) && kb() != 0 {
                // (anything of its own in it, or held in memory by a lock: left alone)
                clean = false;
            }
        }
    }
    done(&mut now, rss, clean);
    out
}

/// where a stretch of a library (`a`..`b`) and those parts are the same memory
fn shared(a: usize, b: usize, parts: &[(usize, usize)]) -> impl Iterator<Item = (usize, usize)> + '_ {
    parts.iter().filter_map(move |&(pa, pb)| {
        let (x, y) = (a.max(pa), b.min(pb));
        (y > x).then_some((x, y))
    })
}

/// what the system counts as this program's from files, kB
pub fn file_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("RssFile:")?.split_whitespace().next()?.parse().ok())).unwrap_or(0)
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
struct Pass {
    parts: Vec<(usize, usize)>,
    page: usize,
}

/// One loaded program or library, handed over by the system's loader, which keeps every library
/// where it is for as long as this runs (it holds the lock that unloading a library needs): the
/// stretches the file says are never written, where smaps agrees nothing was, are let go of
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
unsafe extern "C" fn one(info: *mut libc::dl_phdr_info, _size: libc::size_t, data: *mut libc::c_void) -> libc::c_int {
    let (info, pass) = unsafe { (&*info, &*(data as *const Pass)) };
    if info.dlpi_phdr.is_null() || info.dlpi_phnum == 0 {
        return 0;
    }
    let heads = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum as usize) };
    let base = info.dlpi_addr as usize;
    // (a library that patches its own code as it loads: none of it)
    for h in heads.iter().filter(|h| h.p_type == libc::PT_DYNAMIC) {
        let mut d = base.wrapping_add(h.p_vaddr as usize) as *const [i64; 2];
        for _ in 0..(h.p_memsz as usize / 16) {
            let [tag, val] = unsafe { *d };
            match tag {
                0 => break,
                22 => return 0,
                30 if val & 4 != 0 => return 0,
                _ => {}
            }
            d = unsafe { d.add(1) };
        }
    }
    for h in heads.iter().filter(|h| h.p_type == libc::PT_LOAD && h.p_flags & libc::PF_W == 0) {
        let a = base.wrapping_add(h.p_vaddr as usize) & !(pass.page - 1);
        let b = (base.wrapping_add(h.p_vaddr as usize).wrapping_add(h.p_memsz as usize) + pass.page - 1) & !(pass.page - 1);
        for (x, y) in shared(a, b, &pass.parts) {
            // (the pages are the file's: this only ends the program's hold on them, and what's
            // needed again comes back from the system's copy of the file)
            unsafe { libc::madvise(x as *mut libc::c_void, y - x, libc::MADV_DONTNEED) };
        }
    }
    0
}

/// Let go now: how many kB the count went down by.
///
/// Only the program's and its libraries' own files, and only while the loader holds them in
/// place: a stretch found in smaps and let go of a moment later could, in between, have become
/// another thread's fresh memory (a library unloaded, something else put there), and letting go
/// of that would empty it. So nothing is let go of by its address alone
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub fn rest() -> u64 {
    if std::env::var_os(OFF).is_some_and(|v| v == "0") {
        return 0;
    }
    let before = file_kb();
    let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps") else { return 0 };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page <= 0 || (page as usize).count_ones() != 1 {
        return 0;
    }
    let pass = Pass { parts: parts(&smaps), page: page as usize };
    unsafe { libc::dl_iterate_phdr(Some(one), &pass as *const Pass as *mut libc::c_void) };
    before.saturating_sub(file_kb())
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
pub fn rest() -> u64 {
    0
}

thread_local! {
    /// (when it was last done, and what was counted once things had settled after it)
    static LAST: std::cell::Cell<(Option<std::time::Instant>, Option<u64>)> = const { std::cell::Cell::new((None, None)) };
    static BORN: std::time::Instant = std::time::Instant::now();
}
/// Asked once a second. `open`: a menu is open (never then); `closed`: every menu has been closed
/// for 75 seconds, when their glass goes too. Half a minute after the start (what starting up
/// needed), then after each look into a menu, else when the count has grown by 4 MB over what it
/// settled at, looked at every five minutes. On a thread of its own (a millisecond or two of
/// looking through the address space): nothing that's being drawn waits for it
pub fn tick(open: bool, closed: bool) {
    let rest = || { let _ = std::thread::Builder::new().name("code-rest".into()).spawn(|| { rest(); }); };
    if open { return; }
    let now = std::time::Instant::now();
    let (last, base) = LAST.with(|l| l.get());
    let Some(last) = last else {
        if BORN.with(|b| b.elapsed().as_secs()) < 30 { return; }
        rest();
        LAST.with(|l| l.set((Some(now), None)));
        return;
    };
    let since = now.saturating_duration_since(last).as_secs();
    if since < 20 { return; }
    // (what it comes back to by itself: the code the shell runs all the time)
    let Some(base) = base else { LAST.with(|l| l.set((Some(last), Some(file_kb())))); return; };
    if since < 30 || !(closed || since >= 300) { return; }
    if !closed && file_kb() < base + 4096 { LAST.with(|l| l.set((Some(now), Some(base)))); return; }
    rest();
    LAST.with(|l| l.set((Some(now), None)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_read_only_file_parts_with_nothing_written_are_let_go() {
        let smaps = "\
55d0a0000000-55d0a0100000 r--p 00000000 00:1f 1234 /usr/bin/thing\nRss: 800 kB\nAnonymous: 0 kB\nPrivate_Dirty: 0 kB\nVmFlags: rd mr mw me\n\
55d0a0100000-55d0a0900000 r-xp 00100000 00:1f 1234 /usr/bin/thing\nRss: 4000 kB\nAnonymous: 0 kB\nVmFlags: rd ex mr mw me\n\
55d0a0900000-55d0a0a00000 r--p 00900000 00:1f 1234 /usr/bin/thing\nRss: 400 kB\nAnonymous: 400 kB\nVmFlags: rd mr mw me\n\
55d0a0a00000-55d0a0a10000 rw-p 00a00000 00:1f 1234 /usr/bin/thing\nRss: 64 kB\nAnonymous: 0 kB\n\
7f0000000000-7f0000100000 r--s 00000000 00:01 99 /memfd:pool (deleted)\nRss: 100 kB\nAnonymous: 0 kB\n\
7f0000200000-7f0000300000 r-xp 00000000 00:1f 77 /usr/lib64/libnever.so\nRss: 0 kB\nAnonymous: 0 kB\n\
7f0000400000-7f0000500000 rw-s 00000000 00:05 3 /dev/dri/renderD128\nRss: 16 kB\nAnonymous: 0 kB\n\
7f0000600000-7f0000700000 r--p 00000000 00:05 3 /dev/shm/x\nRss: 16 kB\nAnonymous: 0 kB\n\
7f0000800000-7f0000900000 r-xp 00000000 00:1f 78 /usr/lib64/liblocked.so\nRss: 64 kB\nAnonymous: 0 kB\nLocked: 64 kB\n\
7f0000a00000-7f0000b00000 r--p 00000000 00:00 0 \nRss: 64 kB\nAnonymous: 0 kB\n\
7ffd00000000-7ffd00021000 rw-p 00000000 00:00 0 [stack]\nRss: 64 kB\nAnonymous: 64 kB\n\
7f0000c00000-7f0000d00000 r--p 00000000 00:1f 80 /usr/share/fonts/a.ttf\nRss: 300 kB\nAnonymous: 0 kB\nSwap: 0 kB\n";
        let p = parts(smaps);
        assert_eq!(p, [(0x55d0a0000000, 0x55d0a0100000), (0x55d0a0100000, 0x55d0a0900000), (0x7f0000c00000, 0x7f0000d00000)]);
        assert!(parts("").is_empty());
        // (a library's stretch: only where it and those parts are the same memory)
        assert_eq!(shared(0x55d0a0080000, 0x55d0a0200000, &p).collect::<Vec<_>>(), [(0x55d0a0080000, 0x55d0a0100000), (0x55d0a0100000, 0x55d0a0200000)]);
        assert_eq!(shared(0x55d0a0900000, 0x55d0a0a00000, &p).count(), 0);
        assert_eq!(shared(0x7f0000b00000, 0x7f0000c00000, &p).count(), 0);
    }
    // (a real one: this very test program lets its own code go and goes on running, text and all)
    #[test]
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    fn the_program_goes_on_after_a_rest() {
        let text = format!("{:?}", (0..2000).map(|i| i * 7).collect::<Vec<u32>>());
        // (other threads working through it, as the shell's do)
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let busy: Vec<_> = (0..3).map(|n| { let stop = stop.clone(); std::thread::spawn(move || { let mut sum = 0u64; while !stop.load(std::sync::atomic::Ordering::Relaxed) { sum = sum.wrapping_add(format!("{n}{:?}", vec![sum; 40]).len() as u64); } sum }) }).collect();
        let before = file_kb();
        let mut went = 0;
        for _ in 0..20 { went += rest(); }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for b in busy { assert!(b.join().unwrap() > 0); }
        assert!(went > 0, "nothing was let go of ({before} kB from files)");
        assert_eq!(text, format!("{:?}", (0..2000).map(|i| i * 7).collect::<Vec<u32>>()));
    }
}
