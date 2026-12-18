//! A test build's allocation tracker (feature `memprof`, never in the real build): which code holds
//! memory. Every allocation Rust code makes is counted; those of 256 bytes and more are kept with
//! the call stack that made them. The dump writes the biggest holders to
//! $XDG_RUNTIME_DIR/<name>-memprof.txt as addresses in the program (addr2line names them).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub struct Tracker;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static LOST: AtomicUsize = AtomicUsize::new(0);

const MIN: usize = 256;
const DEPTH: usize = 24;
const PTRS: usize = 1 << 20;
const STACKS: usize = 1 << 14;
const PROBE: usize = 512;

#[derive(Clone, Copy)]
struct Ptr { at: usize, size: usize, stack: u32 }
#[derive(Clone, Copy)]
struct Stack { hash: u64, live: usize, n: usize, ips: [usize; DEPTH] }

struct Tables { ptrs: Vec<Ptr>, stacks: Vec<Stack> }
static T: Mutex<Option<Tables>> = Mutex::new(None);

thread_local! { static INSIDE: Cell<bool> = const { Cell::new(false) }; }

fn tables(t: &mut Option<Tables>) -> &mut Tables {
    t.get_or_insert_with(|| Tables { ptrs: vec![Ptr { at: 0, size: 0, stack: 0 }; PTRS], stacks: vec![Stack { hash: 0, live: 0, n: 0, ips: [0; DEPTH] }; STACKS] })
}

fn note(p: *mut u8, size: usize) {
    if p.is_null() { return; }
    LIVE.fetch_add(size, Ordering::Relaxed);
    COUNT.fetch_add(1, Ordering::Relaxed);
    if size < MIN { return; }
    let Ok(was) = INSIDE.try_with(|i| i.replace(true)) else { return };
    if was { return; }
    let mut ips = [std::ptr::null_mut::<libc::c_void>(); DEPTH + 3];
    let n = unsafe { libc::backtrace(ips.as_mut_ptr(), (DEPTH + 3) as i32) } as usize;
    let mut st = [0usize; DEPTH];
    let mut hash = 0xcbf29ce484222325u64;
    for (i, ip) in ips[3.min(n)..n].iter().enumerate() { st[i] = *ip as usize; hash = (hash ^ *ip as u64).wrapping_mul(0x100000001b3); }
    if hash == 0 { hash = 1; }
    if let Ok(mut g) = T.lock() {
        let t = tables(&mut g);
        let mut s = (hash as usize) % STACKS;
        for _ in 0..STACKS {
            if t.stacks[s].hash == hash || t.stacks[s].hash == 0 { break; }
            s = (s + 1) % STACKS;
        }
        if t.stacks[s].hash == 0 { t.stacks[s] = Stack { hash, live: 0, n: 0, ips: st }; }
        if t.stacks[s].hash == hash {
            // (a free place: an empty one, or the first one given up before it)
            let mut k = (p as usize >> 4) % PTRS;
            let mut place = None;
            for _ in 0..PROBE {
                if t.ptrs[k].at == 0 { place = place.or(Some(k)); break; }
                if t.ptrs[k].at == 1 && place.is_none() { place = Some(k); }
                k = (k + 1) % PTRS;
            }
            match place {
                Some(k) => { t.ptrs[k] = Ptr { at: p as usize, size, stack: s as u32 }; t.stacks[s].live += size; t.stacks[s].n += 1; }
                None => { LOST.fetch_add(1, Ordering::Relaxed); }
            }
        }
    }
    let _ = INSIDE.try_with(|i| i.set(false));
}

fn gone(p: *mut u8, size: usize) {
    LIVE.fetch_sub(size, Ordering::Relaxed);
    if size < MIN { return; }
    let Ok(was) = INSIDE.try_with(|i| i.replace(true)) else { return };
    if was { return; }
    if let Ok(mut g) = T.lock() {
        let t = tables(&mut g);
        let mut k = (p as usize >> 4) % PTRS;
        for _ in 0..PROBE {
            if t.ptrs[k].at == p as usize {
                let (s, sz) = (t.ptrs[k].stack as usize, t.ptrs[k].size);
                t.stacks[s].live = t.stacks[s].live.saturating_sub(sz);
                t.stacks[s].n = t.stacks[s].n.saturating_sub(1);
                // (given up, not emptied: the places past it stay reachable)
                t.ptrs[k] = Ptr { at: 1, size: 0, stack: 0 };
                break;
            }
            if t.ptrs[k].at == 0 { break; }
            k = (k + 1) % PTRS;
        }
    }
    let _ = INSIDE.try_with(|i| i.set(false));
}

unsafe impl GlobalAlloc for Tracker {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { let p = System.alloc(l); note(p, l.size()); p }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { let p = System.alloc_zeroed(l); note(p, l.size()); p }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { gone(p, l.size()); System.dealloc(p, l) }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        gone(p, l.size());
        let q = System.realloc(p, l, new);
        if q.is_null() { note(p, l.size()); } else { note(q, new); }
        q
    }
}

/// what Rust code holds now, and the biggest holders written to a file (its path answered)
pub fn dump(name: &str) -> String {
    let _ = INSIDE.try_with(|i| i.set(true));
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let exe = std::fs::read_link("/proc/self/exe").map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    // (the program's own mappings: an address in them from where the program was put)
    let segs: Vec<(usize, usize)> = maps.lines().filter_map(|l| {
        let mut it = l.split_whitespace();
        let (range, path) = (it.next()?, it.nth(4).unwrap_or(""));
        let (a, b) = range.split_once('-')?;
        (path == exe || format!("{path} (deleted)") == exe || path.starts_with(exe.trim_end_matches(" (deleted)"))).then_some((usize::from_str_radix(a, 16).ok()?, usize::from_str_radix(b, 16).ok()?))
    }).collect();
    let base = segs.iter().map(|s| s.0).min().unwrap_or(0);
    let mut rows: Vec<Stack> = T.lock().ok().and_then(|g| g.as_ref().map(|t| t.stacks.iter().filter(|s| s.hash != 0 && s.live > 0).copied().collect())).unwrap_or_default();
    rows.sort_by_key(|s| std::cmp::Reverse(s.live));
    let tracked: usize = rows.iter().map(|s| s.live).sum();
    let mut out = format!("exe {exe}\nlive {} allocations {} lost {}\ntracked {tracked} in {} stacks\n", LIVE.load(Ordering::Relaxed), COUNT.load(Ordering::Relaxed), LOST.load(Ordering::Relaxed), rows.len());
    for s in rows.iter().take(120) {
        out += &format!("STACK {} bytes {} allocations\n", s.live, s.n);
        for ip in s.ips.iter().filter(|ip| **ip != 0) {
            if segs.iter().any(|g| *ip >= g.0 && *ip < g.1) { out += &format!("  E {:x}\n", ip - base); } else { out += "  L\n"; }
        }
    }
    let path = format!("{}/{name}-memprof.txt", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()));
    let ok = std::fs::write(&path, out).is_ok();
    let line = format!("memprof: rust live {} kB, tracked {} kB, file {}", LIVE.load(Ordering::Relaxed) / 1024, tracked / 1024, if ok { path.as_str() } else { "-" });
    let _ = INSIDE.try_with(|i| i.set(false));
    line
}
