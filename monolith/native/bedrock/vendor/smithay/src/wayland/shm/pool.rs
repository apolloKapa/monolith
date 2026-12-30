#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    cell::Cell,
    mem,
    num::NonZeroUsize,
    os::unix::io::{AsFd, BorrowedFd, OwnedFd},
    ptr,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{channel, Sender},
        Arc, LazyLock, Mutex, OnceLock, RwLock,
    },
    thread,
};

use rustix::mm;
use tracing::{debug, instrument, trace};

// Dropping Pool is actually pretty slow. Unmapping the memory can take 1-2 ms, but the real
// offender is closing the file descriptor, which I've seen take up to 6 ms. It's waiting on some
// spinlock in the kernel.
//
// Blocking the main thread for 6 ms is quite bad. In fact, 6 ms is almost the entire time budget
// for a 165 Hz frame. To make matters worse, some clients will cause repeated creation and
// dropping of shm pools, like Firefox during a focus-out animation. This results in dropped
// frames.
//
// To work around this problem, we spawn a separate thread whose sole purpose is dropping stuff we
// send it through a channel. Conveniently, Pool is already Send, so there's no problem doing this.
static DROP_THIS: LazyLock<Sender<InnerPool>> = LazyLock::new(|| {
    let (tx, rx) = channel();
    thread::Builder::new()
        .name("Shm dropping thread".to_owned())
        .spawn(move || {
            while let Ok(x) = rx.recv() {
                profiling::scope!("dropping Pool");
                drop(x);
            }
        })
        .unwrap();
    tx
});

thread_local!(static SIGBUS_GUARD: Cell<(*const MemMap, bool)> = const { Cell::new((ptr::null_mut(), false)) });

static OLD_SIGBUS_HANDLER: OnceLock<libc::sigaction> = OnceLock::new();

// Bedrock: every pool's mapping, to let go of the ones not read for a while (rest_unread).
// What a pool's memory holds stays with the app that made it; only this program's hold on the
// pages it once read goes, and comes back by itself at the next read.
struct Known {
    ptr: usize,
    size: usize,
    state: Arc<AtomicU8>,
}
static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());
/// a pool's mapping: read since the last look; not read since; let go
const READ: u8 = 1;
const UNREAD: u8 = 0;
const LET_GO: u8 = 2;

/// Bedrock: the pools not read since the last call let go of (how many, and their bytes): a
/// wallpaper's or a panel's picture is read once, when it's shown, and its pages stayed counted as
/// this program's for as long as the app kept the buffer. Called every so often; a pool read in
/// between is kept
pub fn rest_unread() -> (usize, usize) {
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut pools, mut bytes) = (0, 0);
    for k in known.iter() {
        if k.state.compare_exchange(READ, UNREAD, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            continue;
        }
        if k.state.compare_exchange(UNREAD, LET_GO, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            // (a shared mapping: nothing of what it holds is lost, the pages are the app's)
            #[cfg(any(target_os = "linux", target_os = "android"))]
            unsafe {
                libc::madvise(k.ptr as *mut libc::c_void, k.size, libc::MADV_DONTNEED);
            }
            pools += 1;
            bytes += k.size;
        }
    }
    (pools, bytes)
}

#[derive(Debug)]
pub struct Pool {
    inner: Option<InnerPool>,
}

#[derive(Debug)]
struct InnerPool {
    map: RwLock<MemMap>,
    fd: OwnedFd,
}

// SAFETY: The memmap is owned by the pool and content is only accessible via a reference.
unsafe impl Send for InnerPool {}
// SAFETY: The memmap is guarded by a RwLock, meaning no writers may mutate the memmap when it is being read.
unsafe impl Sync for InnerPool {}

pub enum ResizeError {
    InvalidSize,
    MremapFailed,
}

/// Bedrock: a panic in what reads a pool (it's caught further up, and the session goes on) left
/// the guard set: from then on every app's every picture was "a recursive access", a panic each,
/// and the session ended after all. Let go here when the reading panics
struct Unset;
impl Drop for Unset {
    fn drop(&mut self) {
        if std::thread::panicking() {
            SIGBUS_GUARD.with(|guard| guard.set((ptr::null_mut(), false)));
        }
    }
}

impl InnerPool {
    #[instrument(level = "trace", skip_all, name = "wayland_shm")]
    pub fn new(fd: OwnedFd, size: NonZeroUsize) -> Result<InnerPool, OwnedFd> {
        let memmap = match MemMap::new(fd.as_fd(), size) {
            Ok(memmap) => memmap,
            Err(_) => {
                return Err(fd);
            }
        };
        trace!(fd = ?fd, size = ?size, "Creating new shm pool");
        Ok(InnerPool {
            map: RwLock::new(memmap),
            fd,
        })
    }

    pub fn resize(&self, newsize: NonZeroUsize) -> Result<(), ResizeError> {
        // (Bedrock: a lock left poisoned by a panic that was caught is still good to use)
        let mut guard = self.map.write().unwrap_or_else(|e| e.into_inner());
        let oldsize = guard.size();

        if oldsize > usize::from(newsize) {
            return Err(ResizeError::InvalidSize);
        }

        trace!(fd = ?self.fd, oldsize = oldsize, newsize = ?newsize, "Resizing shm pool");
        guard.remap(self.fd.as_fd(), newsize).map_err(|()| {
            debug!(fd = ?self.fd, oldsize = oldsize, newsize = ?newsize, "SHM pool resize failed");
            ResizeError::MremapFailed
        })
    }

    pub fn size(&self) -> usize {
        self.map.read().unwrap_or_else(|e| e.into_inner()).size
    }

    #[instrument(level = "trace", skip_all, name = "wayland_shm")]
    pub fn with_data<T, F: FnOnce(*const u8, usize) -> T>(&self, f: F) -> Result<T, ()> {
        // Place the sigbus handler
        unsafe { place_sigbus_handler() };

        let pool_guard = self.map.read().unwrap_or_else(|e| e.into_inner());

        trace!(fd = ?self.fd, "Buffer access on shm pool");

        // Prepare the access
        SIGBUS_GUARD.with(|guard| {
            let (p, _) = guard.get();
            if !p.is_null() {
                // Recursive call of this method is not supported
                panic!("Recursive access to a SHM pool content is not supported.");
            }
            guard.set((&*pool_guard as *const MemMap, false))
        });

        pool_guard.state.store(READ, Ordering::Relaxed);
        let _unset = Unset;
        let t = f(pool_guard.ptr as *const _, pool_guard.size);

        // Cleanup Post-access
        SIGBUS_GUARD.with(|guard| {
            let (_, triggered) = guard.get();
            guard.set((ptr::null_mut(), false));
            if triggered {
                debug!(fd = ?self.fd, "SIGBUS caught on access on shm pool");
                Err(())
            } else {
                Ok(t)
            }
        })
    }

    #[instrument(level = "trace", skip_all, name = "wayland_shm")]
    pub fn with_data_mut<T, F: FnOnce(*mut u8, usize) -> T>(&self, f: F) -> Result<T, ()> {
        // Place the sigbus handler
        unsafe { place_sigbus_handler() };

        // This is actually a write access.
        #[allow(clippy::readonly_write_lock)]
        let pool_guard = self.map.write().unwrap_or_else(|e| e.into_inner());

        trace!(fd = ?self.fd, "Mutable buffer access on shm pool");

        // Prepare the access
        SIGBUS_GUARD.with(|guard| {
            let (p, _) = guard.get();
            if !p.is_null() {
                // Recursive call of this method is not supported
                panic!("Recursive access to a SHM pool content is not supported.");
            }
            guard.set((&*pool_guard as *const MemMap, false))
        });

        pool_guard.state.store(READ, Ordering::Relaxed);
        let _unset = Unset;
        let t = f(pool_guard.ptr, pool_guard.size);

        // Cleanup Post-access
        SIGBUS_GUARD.with(|guard| {
            let (_, triggered) = guard.get();
            guard.set((ptr::null_mut(), false));
            if triggered {
                debug!(fd = ?self.fd, "SIGBUS caught on access on shm pool");
                Err(())
            } else {
                Ok(t)
            }
        })
    }
}

impl Pool {
    pub fn new(fd: OwnedFd, size: NonZeroUsize) -> Result<Self, OwnedFd> {
        InnerPool::new(fd, size).map(|p| Self { inner: Some(p) })
    }

    pub fn resize(&self, newsize: NonZeroUsize) -> Result<(), ResizeError> {
        self.inner.as_ref().unwrap().resize(newsize)
    }

    pub fn size(&self) -> usize {
        self.inner.as_ref().unwrap().size()
    }

    pub fn with_data<T, F: FnOnce(*const u8, usize) -> T>(&self, f: F) -> Result<T, ()> {
        self.inner.as_ref().unwrap().with_data(f)
    }

    pub fn with_data_mut<T, F: FnOnce(*mut u8, usize) -> T>(&self, f: F) -> Result<T, ()> {
        self.inner.as_ref().unwrap().with_data_mut(f)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let _ = DROP_THIS.send(self.inner.take().unwrap());
    }
}

#[derive(Debug)]
struct MemMap {
    ptr: *mut u8,
    size: usize,
    /// Bedrock: read lately or not (rest_unread), shared with its entry in KNOWN
    state: Arc<AtomicU8>,
}

impl MemMap {
    fn new(fd: BorrowedFd<'_>, size: NonZeroUsize) -> Result<MemMap, ()> {
        let ptr = unsafe { map(fd, size) }?;
        let state = Arc::new(AtomicU8::new(READ));
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).push(Known {
            ptr: ptr as usize,
            size: size.into(),
            state: state.clone(),
        });
        Ok(MemMap {
            ptr,
            size: size.into(),
            state,
        })
    }

    fn remap(&mut self, fd: BorrowedFd<'_>, newsize: NonZeroUsize) -> Result<(), ()> {
        if self.ptr.is_null() {
            return Err(());
        }
        // (Bedrock: the list held while the mapping changes, so nothing is let go of at an
        // address that's no longer this pool's)
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let at = known.iter().position(|k| Arc::ptr_eq(&k.state, &self.state));
        // memunmap cannot fail, as we are unmapping a pre-existing map
        let _ = unsafe { unmap(self.ptr, self.size) };
        // remap the fd with the new size
        match unsafe { map(fd, newsize) } {
            Ok(ptr) => {
                // update the parameters
                self.ptr = ptr;
                self.size = usize::from(newsize);
                self.state.store(READ, Ordering::Relaxed);
                if let Some(i) = at {
                    known[i].ptr = ptr as usize;
                    known[i].size = usize::from(newsize);
                }
                Ok(())
            }
            Err(()) => {
                // set ourselves in an empty state
                self.ptr = ptr::null_mut();
                self.size = 0;
                if let Some(i) = at {
                    known.swap_remove(i);
                }
                Err(())
            }
        }
    }

    fn size(&self) -> usize {
        self.size
    }

    fn contains(&self, ptr: *mut u8) -> bool {
        ptr >= self.ptr && ptr < unsafe { self.ptr.add(self.size) }
    }

    fn nullify(&self) -> Result<(), ()> {
        unsafe { nullify_map(self.ptr, self.size) }
    }
}

impl Drop for MemMap {
    fn drop(&mut self) {
        // (Bedrock: off the list before its memory goes, the list held meanwhile)
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = known.iter().position(|k| Arc::ptr_eq(&k.state, &self.state)) {
            known.swap_remove(i);
        }
        if !self.ptr.is_null() {
            let _ = unsafe { unmap(self.ptr, self.size) };
        }
    }
}

/// A simple wrapper with some default arguments for `nix::mman::mmap`.
unsafe fn map(fd: BorrowedFd<'_>, size: NonZeroUsize) -> Result<*mut u8, ()> {
    let ret = unsafe {
        mm::mmap(
            ptr::null_mut(),
            size.into(),
            mm::ProtFlags::READ | mm::ProtFlags::WRITE,
            mm::MapFlags::SHARED,
            fd,
            0,
        )
    };
    ret.map(|p| p as *mut u8).map_err(|_| ())
}

/// A simple wrapper for `nix::mman::munmap`.
#[profiling::function]
unsafe fn unmap(ptr: *mut u8, size: usize) -> Result<(), ()> {
    let ret = unsafe { mm::munmap(ptr as *mut _, size) };
    ret.map_err(|_| ())
}

unsafe fn nullify_map(ptr: *mut u8, size: usize) -> Result<(), ()> {
    let ret = unsafe {
        mm::mmap_anonymous(
            ptr as *mut std::ffi::c_void,
            size,
            mm::ProtFlags::READ | mm::ProtFlags::WRITE,
            mm::MapFlags::PRIVATE | mm::MapFlags::FIXED,
        )
    };
    ret.map(|_| ()).map_err(|_| ())
}

/// The sigbus handler will be placed only once
unsafe fn place_sigbus_handler() {
    let _ = OLD_SIGBUS_HANDLER.get_or_init(|| {
        // create our sigbus handler
        unsafe {
            // We use `mem::zeroed()` because regular struct init as well as struct update syntax require all fields to be public
            // and libc does not guarantee that for all targets
            let mut action: libc::sigaction = mem::zeroed();
            action.sa_sigaction = sigbus_handler as _;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;

            let mut old_action = mem::zeroed();
            if libc::sigaction(libc::SIGBUS, &action, &mut old_action) == -1 {
                let e = rustix::io::Errno::from_raw_os_error(errno::errno().0);
                panic!("sigaction failed for SIGBUS handler: {:?}", e);
            }

            old_action
        }
    });
}

unsafe fn reraise_sigbus() {
    // reset the old sigaction
    unsafe {
        libc::sigaction(libc::SIGBUS, OLD_SIGBUS_HANDLER.get().unwrap(), ptr::null_mut());
        libc::raise(libc::SIGBUS);
    }
}

extern "C" fn sigbus_handler(_signum: libc::c_int, info: *mut libc::siginfo_t, _context: *mut libc::c_void) {
    let faulty_ptr = unsafe { siginfo_si_addr(info) } as *mut u8;
    SIGBUS_GUARD.with(|guard| {
        let (memmap, _) = guard.get();
        match unsafe { memmap.as_ref() }.map(|m| (m, m.contains(faulty_ptr))) {
            Some((m, true)) => {
                // we are in a faulty memory pool !
                // remember that it was faulty
                guard.set((memmap, true));
                // nullify the pool
                if m.nullify().is_err() {
                    // something terrible occurred !
                    unsafe { reraise_sigbus() }
                }
            }
            _ => {
                // something else occurred, let's die honorably
                unsafe { reraise_sigbus() }
            }
        }
    });
}

/// This was shamelessly stolen from rustc's source
/// so I expect it to work whenever rust works
/// I guess it's good enough?
///
/// SAFETY:
/// The returned pointer points to a struct. Make sure that you use it
/// appropriately.
#[cfg(any(target_os = "linux", target_os = "android"))]
unsafe fn siginfo_si_addr(info: *mut libc::siginfo_t) -> *mut libc::c_void {
    #[repr(C)]
    #[allow(non_camel_case_types)]
    struct siginfo_t {
        a: [libc::c_int; 3], // si_signo, si_errno, si_code
        si_addr: *mut libc::c_void,
    }

    unsafe { (*(info as *const siginfo_t)).si_addr }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
unsafe fn siginfo_si_addr(info: *mut libc::siginfo_t) -> *mut libc::c_void {
    unsafe { (*info).si_addr as _ }
}

/// Bedrock: rest_unread checked on a pool of its own (Bedrock's tests call it; this crate's own
/// can't be built without the network): a pool not read between two looks is let go of and what
/// it holds is still there at the next read; one read in between is kept; grown, it's still
/// known; dropped, it's off the list
#[doc(hidden)]
#[cfg(target_os = "linux")]
pub fn rest_unread_selftest() -> Result<(), String> {
    use std::os::fd::FromRawFd;
    let size = 64 * 4096usize;
    let fd = unsafe {
        let raw = libc::memfd_create(c"bedrock-pool-test".as_ptr(), libc::MFD_CLOEXEC);
        if raw < 0 || libc::ftruncate(raw, size as libc::off_t) != 0 {
            return Err("no memfd".into());
        }
        OwnedFd::from_raw_fd(raw)
    };
    let pool = Pool::new(fd, NonZeroUsize::new(size).unwrap()).map_err(|_| "no pool")?;
    pool.with_data_mut(|p, len| {
        for i in 0..len {
            unsafe { *p.add(i) = (i % 251) as u8 };
        }
    })
    .map_err(|_| "write")?;
    let mine = |pool: &Pool| pool.inner.as_ref().unwrap().map.read().unwrap_or_else(|e| e.into_inner()).state.load(Ordering::Relaxed);
    let want = |pool: &Pool, s: u8, what: &str| if mine(pool) == s { Ok(()) } else { Err(format!("{what}: state {}", mine(pool))) };
    // (other pools may be on the list too: only this one's state is looked at)
    rest_unread();
    want(&pool, UNREAD, "read before the first look: kept")?;
    pool.with_data(|_, _| ()).map_err(|_| "read")?;
    rest_unread();
    want(&pool, UNREAD, "read in between: kept")?;
    let (pools, bytes) = rest_unread();
    want(&pool, LET_GO, "not read between two looks")?;
    if pools < 1 || bytes < size {
        return Err(format!("let go of {pools} pools, {bytes} bytes"));
    }
    let same = |p: *const u8, n: usize| (0..n).all(|i| unsafe { *p.add(i) } == (i % 251) as u8);
    if !pool.with_data(|p, len| same(p, len)).map_err(|_| "read")? {
        return Err("what the pool held is gone".into());
    }
    want(&pool, READ, "read again")?;
    pool.resize(NonZeroUsize::new(size * 2).unwrap()).map_err(|_| "resize")?;
    rest_unread();
    rest_unread();
    want(&pool, LET_GO, "grown, then not read")?;
    if !pool.with_data(|p, len| len == size * 2 && same(p, size)).map_err(|_| "read")? {
        return Err("what the grown pool held is gone".into());
    }
    let state = pool.inner.as_ref().unwrap().map.read().unwrap_or_else(|e| e.into_inner()).state.clone();
    drop(pool);
    // (dropped on its own thread: off the list soon after)
    for _ in 0..400 {
        if !KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|k| Arc::ptr_eq(&k.state, &state)) {
            return Ok(());
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
    Err("a dropped pool stayed on the list".into())
}
