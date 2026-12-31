//! What plays a clip in the Clips window: a program of its own (`monolith-bar clipplay <file>
//! <bytes>`), so the shell never loads libmpv and nothing stays in memory once the window is shut.
//! libmpv draws each picture into a file in memory they share (three places in it, by turns) and
//! says which one is new; its sound it plays itself. The shell's half is `Player`.

#![allow(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use crate::livegpu::{Mpv, MpvParam};

pub const PLACES: usize = 3;
/// the biggest picture there's room for
pub const MOST: (usize, usize) = (2560, 1440);
fn room() -> usize { MOST.0 * MOST.1 * 4 }

static WAKE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
unsafe extern "C" fn wake(_: *mut c_void) { let b = 1u8; let _ = libc::write(WAKE.load(std::sync::atomic::Ordering::Relaxed), &b as *const u8 as *const c_void, 1); }

/// the file in memory, seen by both
struct Shared { at: *mut u8, len: usize }
unsafe impl Send for Shared {}
impl Shared {
    fn open(f: &Path, make: bool) -> Option<Shared> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let len = room() * PLACES;
        let h = std::fs::OpenOptions::new().read(true).write(true).create_new(make).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(f).ok()?;
        if make { h.set_len(len as u64).ok()?; } else if h.metadata().ok()?.len() < len as u64 { return None; }
        let p = unsafe { libc::mmap(null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, h.as_raw_fd(), 0) };
        (p != libc::MAP_FAILED).then_some(Shared { at: p as *mut u8, len })
    }
}
impl Drop for Shared { fn drop(&mut self) { unsafe { libc::munmap(self.at as *mut c_void, self.len); } } }

/// the graphics card without a window: it decodes and scales, and only the small picture comes back.
/// (A 1440p video at 60 a second took 70 % of a processor core without it.) Where it can't be had,
/// libmpv does it all on the processor
struct Card { gl: CardGl, tex: u32, fbo: u32, size: (usize, usize), bgra: bool, lookup: unsafe extern "C" fn(*const c_char) -> *mut c_void, render_fd: c_int }
struct CardGl {
    _lib: crate::livegpu::Lib,
    gen_textures: unsafe extern "C" fn(c_int, *mut u32), delete_textures: unsafe extern "C" fn(c_int, *const u32), bind_texture: unsafe extern "C" fn(u32, u32),
    tex_image_2d: unsafe extern "C" fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void), tex_parameteri: unsafe extern "C" fn(u32, u32, c_int),
    gen_framebuffers: unsafe extern "C" fn(c_int, *mut u32), bind_framebuffer: unsafe extern "C" fn(u32, u32), framebuffer_texture_2d: unsafe extern "C" fn(u32, u32, u32, u32, c_int),
    check: unsafe extern "C" fn(u32) -> u32, read_pixels: unsafe extern "C" fn(c_int, c_int, c_int, c_int, u32, u32, *mut c_void), get_error: unsafe extern "C" fn() -> u32, pixel_storei: unsafe extern "C" fn(u32, c_int),
}
#[repr(C)]
struct DrmParams { fd: c_int, crtc_id: c_int, connector_id: c_int, atomic: *mut *mut c_void, render_fd: c_int }
unsafe extern "C" fn card_lookup(ctx: *mut c_void, name: *const c_char) -> *mut c_void { let f: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(ctx); f(name) }

impl Card {
    unsafe fn open() -> Option<Card> {
        use crate::livegpu::{sym, Lib};
        if std::env::var_os("MONOLITH_CLIPPLAY_CPU").is_some() { return None; }
        let lib = Lib::open(&["libEGL.so.1", "libEGL.so"]).ok()?;
        let lookup: unsafe extern "C" fn(*const c_char) -> *mut c_void = sym(&lib, b"eglGetProcAddress\0").ok()?;
        let platform = lookup(c"eglGetPlatformDisplayEXT".as_ptr());
        if platform.is_null() { return None; }
        let platform: unsafe extern "C" fn(u32, *mut c_void, *const i32) -> *mut c_void = std::mem::transmute(platform);
        let initialize: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> u32 = sym(&lib, b"eglInitialize\0").ok()?;
        let bind_api: unsafe extern "C" fn(u32) -> u32 = sym(&lib, b"eglBindAPI\0").ok()?;
        let choose: unsafe extern "C" fn(*mut c_void, *const i32, *mut *mut c_void, i32, *mut i32) -> u32 = sym(&lib, b"eglChooseConfig\0").ok()?;
        let context: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void = sym(&lib, b"eglCreateContext\0").ok()?;
        let current: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> u32 = sym(&lib, b"eglMakeCurrent\0").ok()?;
        // (Mesa's way of drawing with no window at all; NVIDIA's own: by its device)
        let mut d = platform(0x31DD, null_mut(), std::ptr::null());
        if d.is_null() || initialize(d, null_mut(), null_mut()) == 0 {
            let q = lookup(c"eglQueryDevicesEXT".as_ptr());
            if q.is_null() { return None; }
            let q: unsafe extern "C" fn(i32, *mut *mut c_void, *mut i32) -> u32 = std::mem::transmute(q);
            let (mut dev, mut n) = (null_mut(), 0);
            if q(1, &mut dev, &mut n) == 0 || n < 1 { return None; }
            d = platform(0x313F, dev, std::ptr::null());
            if d.is_null() || initialize(d, null_mut(), null_mut()) == 0 { return None; }
        }
        if bind_api(0x30A0) == 0 { return None; }
        let (mut config, mut n) = (null_mut(), 0);
        if choose(d, [0x3033, 1, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3040, 0x4, 0x3038].as_ptr(), &mut config, 1, &mut n) == 0 || n < 1 { return None; }
        let c = [3, 2].iter().map(|v| context(d, config, null_mut(), [0x3098, *v, 0x3038].as_ptr())).find(|c| !c.is_null())?;
        if current(d, null_mut(), null_mut(), c) == 0 { return None; }
        std::mem::forget(lib);
        let lib = Lib::open(&["libGLESv2.so.2", "libGLESv2.so"]).ok()?;
        let gl = CardGl {
            gen_textures: sym(&lib, b"glGenTextures\0").ok()?, delete_textures: sym(&lib, b"glDeleteTextures\0").ok()?, bind_texture: sym(&lib, b"glBindTexture\0").ok()?, tex_image_2d: sym(&lib, b"glTexImage2D\0").ok()?, tex_parameteri: sym(&lib, b"glTexParameteri\0").ok()?,
            gen_framebuffers: sym(&lib, b"glGenFramebuffers\0").ok()?, bind_framebuffer: sym(&lib, b"glBindFramebuffer\0").ok()?, framebuffer_texture_2d: sym(&lib, b"glFramebufferTexture2D\0").ok()?,
            check: sym(&lib, b"glCheckFramebufferStatus\0").ok()?, read_pixels: sym(&lib, b"glReadPixels\0").ok()?, get_error: sym(&lib, b"glGetError\0").ok()?, pixel_storei: sym(&lib, b"glPixelStorei\0").ok()?, _lib: lib,
        };
        let mut fbo = 0;
        (gl.gen_framebuffers)(1, &mut fbo);
        let node = std::fs::read_dir("/dev/dri").ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).min();
        let render_fd = node.and_then(|n| CString::new(n.to_string_lossy().into_owned()).ok()).map_or(-1, |n| libc::open(n.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC));
        Some(Card { gl, tex: 0, fbo, size: (0, 0), bgra: true, lookup, render_fd })
    }
    /// where it draws, `w`×`h`
    unsafe fn sized(&mut self, w: usize, h: usize) -> bool {
        if self.size == (w, h) { return true; }
        let g = &self.gl;
        if self.tex != 0 { (g.delete_textures)(1, &self.tex); }
        (g.gen_textures)(1, &mut self.tex);
        (g.bind_texture)(0x0DE1, self.tex);
        (g.tex_image_2d)(0x0DE1, 0, 0x1908, w as c_int, h as c_int, 0, 0x1908, 0x1401, std::ptr::null());
        (g.tex_parameteri)(0x0DE1, 0x2801, 0x2601);
        (g.bind_framebuffer)(0x8D40, self.fbo);
        (g.framebuffer_texture_2d)(0x8D40, 0x8CE0, 0x0DE1, self.tex, 0);
        self.size = (w, h);
        (g.check)(0x8D40) == 0x8CD5
    }
    unsafe fn read(&mut self, to: *mut u8) -> bool {
        let (g, (w, h)) = (&self.gl, self.size);
        (g.bind_framebuffer)(0x8D40, self.fbo);
        (g.pixel_storei)(0x0D05, 4);
        while (g.get_error)() != 0 {}
        if self.bgra { (g.read_pixels)(0, 0, w as c_int, h as c_int, 0x80E1, 0x1401, to as *mut c_void); if (g.get_error)() == 0 { return true; } self.bgra = false; }
        (g.read_pixels)(0, 0, w as c_int, h as c_int, 0x1908, 0x1401, to as *mut c_void);
        std::slice::from_raw_parts_mut(to, w * h * 4).chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        (g.get_error)() == 0
    }
}

pub fn main(args: &[String]) -> i32 {
    let Some(f) = args.first() else { return 2 };
    match unsafe { play(Path::new(f)) } { Ok(()) => 0, Err(e) => { println!("err {}", e.replace('\n', " ")); 1 } }
}

unsafe fn play(file: &Path) -> Result<(), String> {
    let mem = Shared::open(file, false).ok_or("no memory to draw in")?;
    // (both have it now: its name goes, so nothing is left behind however the shell ends)
    let _ = std::fs::remove_file(file);
    let mpv = Mpv::load()?;
    let h = (mpv.create)();
    if h.is_null() { return Err("mpv didn't start".into()); }
    let cs = |t: &str| CString::new(t).unwrap_or_default();
    for (k, v) in [("config", "no"), ("terminal", "no"), ("msg-level", "all=no"), ("vo", "libmpv"), ("input-default-bindings", "no"), ("input-vo-keyboard", "no"), ("osc", "no"), ("ytdl", "no"),
        ("idle", "yes"), ("keep-open", "yes"), ("keep-open-pause", "no"), ("pause", "yes"), ("hr-seek", "yes"), ("profile", "fast"), ("audio-client-name", "Monolith"), ("sub", "no"), ("access-references", "no"), ("load-unsafe-playlists", "no"), ("demuxer-max-bytes", "64MiB"), ("demuxer-max-back-bytes", "64MiB"),
        ("load-stats-overlay", "no"), ("load-console", "no"), ("load-osd-console", "no"), ("load-auto-profiles", "no"), ("load-select", "no"), ("load-positioning", "no"), ("load-commands", "no"), ("load-context-menu", "no"), ("load-scripts", "no")] {
        let (k, v) = (cs(k), cs(v));
        (mpv.set_option_string)(h, k.as_ptr(), v.as_ptr());
    }
    let mut card = Card::open();
    { let (k, v) = (cs("hwdec"), cs(if card.is_some() { "auto-safe" } else { "auto-copy-safe" })); (mpv.set_option_string)(h, k.as_ptr(), v.as_ptr()); }
    if (mpv.initialize)(h) < 0 { return Err("mpv didn't initialize".into()); }
    let mut r: *mut c_void = null_mut();
    if let Some(c) = &card {
        let (api, mut init) = (cs("opengl"), crate::livegpu::MpvGlInit { get_proc_address: card_lookup, ctx: c.lookup as *mut c_void });
        let mut none: *mut c_void = null_mut();
        let mut drm = DrmParams { fd: -1, crtc_id: -1, connector_id: -1, atomic: &mut none, render_fd: c.render_fd };
        let mut params = [MpvParam { kind: 1, data: api.as_ptr() as *mut c_void }, MpvParam { kind: 2, data: &mut init as *mut _ as *mut c_void }, MpvParam { kind: 16, data: &mut drm as *mut _ as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
        if (mpv.render_create)(&mut r, h, params.as_mut_ptr()) < 0 { r = null_mut(); card = None; let (k, v) = (cs("hwdec"), cs("auto-copy-safe")); (mpv.set_property_string)(h, k.as_ptr(), v.as_ptr()); }
    }
    if card.is_none() {
        let api = cs("sw");
        let mut params = [MpvParam { kind: 1, data: api.as_ptr() as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
        if (mpv.render_create)(&mut r, h, params.as_mut_ptr()) < 0 { (mpv.terminate_destroy)(h); return Err("this mpv can't draw into memory".into()); }
    }
    let mut fds = [0 as c_int; 2];
    if libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 { return Err("pipe".into()); }
    WAKE.store(fds[1], std::sync::atomic::Ordering::Relaxed);
    (mpv.set_wakeup_callback)(h, Some(wake), null_mut());
    (mpv.render_set_update_callback)(r, Some(wake), null_mut());
    let set = |k: &str, v: &str| { let (k, v) = (cs(k), cs(v)); (mpv.set_property_string)(h, k.as_ptr(), v.as_ptr()); };
    let get = |k: &str| -> Option<String> { let k = cs(k); let v = (mpv.get_property_string)(h, k.as_ptr()); if v.is_null() { return None; } let t = CStr::from_ptr(v).to_string_lossy().into_owned(); (mpv.free)(v as *mut c_void); Some(t) };
    let cmd = |l: &[&str]| { let l: Vec<CString> = l.iter().map(|x| cs(x)).collect(); let mut a: Vec<*const c_char> = l.iter().map(|x| x.as_ptr()).collect(); a.push(std::ptr::null()); (mpv.command)(h, a.as_ptr()); };
    // (its lines on a thread: the pipe wakes the loop for them as well)
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) { if tx.send(Some(l)).is_err() { return; } wake(null_mut()); }
        let _ = tx.send(None);
        wake(null_mut());
    });
    let mut out = std::io::stdout();
    let (mut size, mut place, mut again) = ((0usize, 0usize), 0usize, false);
    let (mut said, mut ready) = (String::new(), false);
    let (mut jump, mut landing): (u64, Option<(f64, std::time::Instant)>) = (0, None);
    'run: loop {
        let mut p = libc::pollfd { fd: fds[0], events: libc::POLLIN, revents: 0 };
        libc::poll(&mut p, 1, 100);
        let mut junk = [0u8; 64];
        while libc::read(fds[0], junk.as_mut_ptr() as *mut c_void, junk.len()) > 0 {}
        let mut seek: Option<String> = None;
        while let Ok(l) = rx.try_recv() {
            let Some(l) = l else { break 'run };
            let (what, rest) = l.split_once(' ').unwrap_or((&l, ""));
            match what {
                "load" => { ready = false; cmd(&["loadfile", rest]); }
                "size" => if let Some((w, hh)) = rest.split_once(' ').and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))) { size = (w.min(MOST.0), hh.min(MOST.1)); again = true; },
                "pause" => set("pause", if rest == "1" { "yes" } else { "no" }),
                "volume" => set("volume", rest),
                // (a handle dragged asks a hundred times a second: only the last is gone to)
                "seek" => seek = Some(rest.to_string()),
                "speed" => set("speed", rest),
                "step" => cmd(&[if rest == "back" { "frame-back-step" } else { "frame-step" }]),
                "stop" => { ready = false; cmd(&["stop"]); }
                _ => {}
            }
        }
        // ("seek 12.5 7": the seventh jump asked for. Where it is isn't said again until it has got
        // there: until then mpv still gives the old place, and the shell's next wheel notch went on
        // from that (#128). Every "at" carries the number of the last jump taken up)
        if let Some(t) = seek {
            let (to, n) = t.split_once(' ').unwrap_or((&t, ""));
            cmd(&["seek", to, "absolute+exact"]);
            if let Ok(n) = n.parse::<u64>() { jump = n; }
            landing = to.parse::<f64>().ok().map(|to| (to, std::time::Instant::now()));
        }
        loop {
            let e = (mpv.wait_event)(h, 0.0);
            match (*e).event_id { 0 => break, 1 => break 'run, 8 => ready = true, 7 if !(*e).data.is_null() => { let why = *((*e).data as *const c_int); if why == 4 { println!("err it can't be played"); } } _ => {} }
        }
        let new = (mpv.render_update)(r) & 1 != 0;
        if (new || again) && size.0 > 0 && size.1 > 0 {
            again = false;
            place = (place + 1) % PLACES;
            let to = mem.at.add(place * room());
            let ok = if let Some(c) = &mut card {
                let mut fbo = crate::livegpu::MpvFbo { fbo: c.fbo as c_int, w: size.0 as c_int, h: size.1 as c_int, internal_format: 0 };
                let mut rp = [MpvParam { kind: 3, data: &mut fbo as *mut _ as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
                c.sized(size.0, size.1) && (mpv.render_render)(r, rp.as_mut_ptr()) >= 0 && c.read(to)
            } else {
                let (mut wh, fmt, mut stride) = ([size.0 as c_int, size.1 as c_int], cs("bgr0"), size.0 * 4);
                let mut rp = [MpvParam { kind: 17, data: wh.as_mut_ptr() as *mut c_void }, MpvParam { kind: 18, data: fmt.as_ptr() as *mut c_void }, MpvParam { kind: 19, data: &mut stride as *mut usize as *mut c_void },
                    MpvParam { kind: 20, data: to as *mut c_void }, MpvParam { kind: 0, data: null_mut() }];
                (mpv.render_render)(r, rp.as_mut_ptr()) >= 0
            };
            if ok && ready && writeln!(out, "pic {place} {} {}", size.0, size.1).is_err() { break; }
            if std::env::var_os("MONOLITH_CLIPPLAY_SAY").is_some() { let _ = writeln!(out, "by {} {}", if card.is_some() { "card" } else { "cpu" }, get("hwdec-current").unwrap_or_default()); }
        }
        if ready {
            let pos = get("time-pos").unwrap_or_else(|| "0".into());
            if let Some((to, since)) = landing {
                if landed(to, pos.parse().unwrap_or(f64::NAN), get("seeking").as_deref() == Some("yes"), since.elapsed().as_secs_f64()) { landing = None; }
            }
            if landing.is_none() {
                let t = format!("at {pos} {} {} {} {jump}", get("duration").unwrap_or_else(|| "0".into()), get("pause").as_deref().unwrap_or("yes"), get("eof-reached").as_deref().unwrap_or("no"));
                if t != said { if writeln!(out, "{t}").is_err() { break; } said = t; }
            }
        }
        let _ = out.flush();
    }
    (mpv.render_free)(r);
    (mpv.terminate_destroy)(h);
    Ok(())
}

// ── the shell's half ──

#[derive(Clone, PartialEq, Debug)]
pub enum Said { Pic(usize, usize, usize), At { t: f64, long: f64, paused: bool, ended: bool, /** the last jump it has taken up ("seek T N") */ n: u64 }, Err(String), Gone }
/// has a jump got to where it was sent? Not while mpv says it's still looking; then when the place
/// is the jump's end or what has played since; and in any case after two seconds
pub fn landed(to: f64, pos: f64, seeking: bool, waited: f64) -> bool { waited > 2.0 || (!seeking && pos - to >= -0.1 && pos - to <= waited + 0.5) }
pub fn read(l: &str) -> Option<Said> {
    let w: Vec<&str> = l.split(' ').collect();
    match w[0] {
        "pic" => { let n = |i: usize| w.get(i).and_then(|t| t.parse::<usize>().ok()); let (p, a, b) = (n(1)?, n(2)?, n(3)?); (p < PLACES && a <= MOST.0 && b <= MOST.1).then_some(Said::Pic(p, a, b)) }
        "at" => { let n = |i: usize| w.get(i).and_then(|t| t.parse::<f64>().ok()).filter(|x| x.is_finite()); Some(Said::At { t: n(1)?, long: n(2)?, paused: w.get(3) == Some(&"yes"), ended: w.get(4) == Some(&"yes"), n: w.get(5).and_then(|n| n.parse().ok()).unwrap_or(0) }) }
        "err" => Some(Said::Err(l[4.min(l.len())..].to_string())),
        _ => None,
    }
}

pub struct Player { child: std::process::Child, to: std::process::ChildStdin, mem: Shared, file: PathBuf, pub pic: Option<(usize, usize, usize)> }
impl Player {
    /// started on the shell's own thread: it ends with the shell
    pub fn start(tell: impl Fn(Said) + Send + 'static) -> Option<Player> {
        use std::os::unix::process::CommandExt;
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let file = crate::secure::runtime_dir().join(format!("monolith-clipplay-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::remove_file(&file);
        let mem = Shared::open(&file, true)?;
        let mut c = std::process::Command::new(std::env::current_exe().ok()?);
        c.arg("clipplay").arg(&file).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        unsafe { c.pre_exec(|| { #[cfg(target_os = "linux")] libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL); Ok(()) }); }
        let Ok(mut child) = c.spawn() else { let _ = std::fs::remove_file(&file); return None };
        let (to, from) = (child.stdin.take()?, child.stdout.take()?);
        std::thread::spawn(move || { for l in std::io::BufReader::new(from).lines().map_while(Result::ok) { if let Some(s) = read(&l) { tell(s); } } tell(Said::Gone); });
        Some(Player { child, to, mem, file, pic: None })
    }
    pub fn say(&mut self, l: &str) { if !l.contains('\n') { let _ = self.to.write_all(format!("{l}\n").as_bytes()); } }
    /// the picture there is now: its pixels (blue, green, red, nothing), how wide and how tall
    pub fn picture(&self) -> Option<(&[u8], usize, usize)> {
        let (p, w, h) = self.pic?;
        Some((unsafe { std::slice::from_raw_parts(self.mem.at.add(p * room()), w * h * 4) }, w, h))
    }
}
impl Drop for Player {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_file(&self.file); }
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn its_lines_are_read() {
        assert_eq!(read("pic 2 960 540"), Some(Said::Pic(2, 960, 540)));
        assert_eq!(read("at 1.5 30.0 no no"), Some(Said::At { t: 1.5, long: 30.0, paused: false, ended: false, n: 0 }));
        assert_eq!(read("at 1.5 30.0 yes no 7"), Some(Said::At { t: 1.5, long: 30.0, paused: true, ended: false, n: 7 }));
        // (a jump a second back from 20: the old place is not "there", the new one is; mpv still
        // looking never is; a player that never says so is believed after two seconds)
        assert!(!landed(19.0, 20.02, false, 0.01));
        assert!(!landed(21.0, 20.02, false, 0.01));
        assert!(landed(19.0, 19.0, false, 0.2) && landed(19.0, 19.4, false, 0.3));
        assert!(!landed(19.0, 19.0, true, 0.2));
        assert!(landed(19.0, 3.0, true, 2.1));
        // (nothing outside the memory there is)
        for bad in ["pic 3 10 10", "pic 0 99999 10", "pic", "at x 1", "at NaN 1 no no", "", "hello"] { assert_eq!(read(bad), None, "{bad}"); }
        assert_eq!(read("err it can't"), Some(Said::Err("it can't".into())));
    }
}
