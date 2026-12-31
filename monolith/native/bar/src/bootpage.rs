//! Settings → Lock & login → Boot animation: the designs of bootart.rs to look at and pick from, a
//! logo for them, and what's in place on this computer. The stage plays the very script Plymouth
//! runs. Putting one in place takes root, so a terminal does it (`monolith boot-animation`).

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapMut};

use crate::bootart::{design, logo_of, Design, Logo, Show, DESIGNS, LOGOS};
use crate::draw::Painter;
use crate::plyscript::V;
use crate::prefs::{Hit, Prefs};

fn dir() -> std::path::PathBuf { std::env::var_os("MONOLITH_BOOT_DIR").map(Into::into).unwrap_or_else(|| "/usr/share/plymouth/themes/monolith".into()) }
fn faint(mut c: tiny_skia::Color) -> tiny_skia::Color { c.set_alpha(c.alpha() * 0.12); c }
fn guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// the design and the logo picked
pub fn picked(v: &serde_json::Value) -> (&'static Design, &'static Logo) {
    let d = design(v["boot"]["design"].as_str().unwrap_or("rise"));
    (d, logo_of(v["boot"]["logo"].as_str().unwrap_or("auto")))
}

/// the biggest screen and the smallest, as Plymouth counts their pixels: from what the kernel knows
/// of each one
fn screens_in(drm: &std::path::Path) -> [(u32, u32); 2] {
    let (mut w, mut h, mut sw, mut sh) = (0, 0, u32::MAX, u32::MAX);
    for e in std::fs::read_dir(drm).into_iter().flatten().flatten() {
        let p = e.path();
        if std::fs::read_to_string(p.join("status")).is_ok_and(|s| s.trim() != "connected") { continue; }
        // (the first mode is the one the screen likes best)
        let Some((a, b)) = std::fs::read_to_string(p.join("modes")).ok().and_then(|m| { let (a, b) = m.lines().next()?.split_once('x')?; Some((a.parse::<u32>().ok()?, b.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok()?)) }) else { continue };
        let mm = std::fs::read(p.join("edid")).ok().filter(|e| e.len() > 22).map_or((0, 0), |e| (e[21] as u32 * 10, e[22] as u32 * 10));
        let k = crate::bootart::plymouth_scale(a, b, mm);
        w = w.max(a / k);
        h = h.max(b / k);
        sw = sw.min(a / k);
        sh = sh.min(b / k);
    }
    if w < 640 || h < 400 { return [(1920, 1080); 2]; }
    let big = (w.min(7680), h.min(4320));
    [big, if sw < 640 || sh < 400 { big } else { (sw.min(big.0), sh.min(big.1)) }]
}
fn screens() -> [(u32, u32); 2] { screens_in(std::path::Path::new("/sys/class/drm")) }
/// the size a design's pictures are made for: the biggest screen, each smaller one shows the middle
/// of it. One that has to be whole everywhere is made for the smallest
fn made_for(d: &Design, both: [(u32, u32); 2]) -> (u32, u32) { both[d.fits() as usize] }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Never, Nix, Image, Out, Other, There }
/// `stamp`: the first line of the script that's in place
fn state_of(stamp: Option<&str>, want: &str) -> State {
    match stamp.and_then(|s| s.strip_prefix("# monolith-boot ")) { None => State::Out, Some(s) if s.trim() == want => State::There, Some(_) => State::Other }
}
fn stamp_of(d: &Design, l: &Logo, (w, h): (u32, u32)) -> String { format!("{} {} {w}x{h} {}", d.id, l.id, crate::bootart::VERSION) }
/// (looked at again every few seconds, and at once after the terminal closes)
type Seen = Option<(Instant, Option<String>, [(u32, u32); 2])>;
static SEEN: Mutex<Seen> = Mutex::new(None);
pub fn recheck() { *guard(&SEEN) = None; *guard(&PLY) = None; }

/// Plymouth itself on this computer (install/modules/boot.sh looks the same way): `None` not
/// installed; else whether it shows when the computer starts. The boot menu's settings say so
/// first, then what the switch's terminal wrote down, then how the computer was started
fn plymouth_in(root: &std::path::Path) -> Option<bool> {
    if !["usr/sbin/plymouthd", "usr/bin/plymouthd", "sbin/plymouthd"].iter().any(|p| root.join(p).exists()) { return None; }
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_default();
    let has = |line: &str, word: &str| line.split(|c: char| c.is_whitespace() || c == '"' || c == '\'').any(|w| w == word || w.strip_prefix("GRUB_CMDLINE_LINUX=").or_else(|| w.strip_prefix("GRUB_CMDLINE_LINUX_DEFAULT=")) == Some(word));
    const NO: &str = "plymouth.enable=0";
    let grub = read("etc/default/grub");
    // (Limine with limine-entry-tool: its settings; the fallback entries keep their own options)
    let limine = read("etc/default/limine");
    let limine_off = limine.lines().any(|l| { let l = l.trim_start(); l.starts_with("KERNEL_CMDLINE[") && !l.contains("fallback") && has(l, NO) });
    if grub.lines().any(|l| l.trim_start().starts_with("GRUB_CMDLINE_LINUX") && has(l, NO)) || has(&read("etc/kernel/cmdline"), NO) || limine_off { return Some(false); }
    match read("var/lib/monolith/plymouth").trim() { "on" => return Some(true), "off" => return Some(false), _ => {} }
    let now = read("proc/cmdline");
    Some(!has(&now, NO) && ["splash", "rhgb", "splash=silent"].iter().any(|w| has(&now, w)))
}
static PLY: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);
pub fn plymouth() -> Option<bool> {
    let mut g = guard(&PLY);
    if let Some((t, on)) = g.as_ref() { if t.elapsed() < Duration::from_secs(4) { return *on; } }
    let on = plymouth_in(&std::env::var_os("MONOLITH_BOOT_ROOT").map_or_else(|| "/".into(), std::path::PathBuf::from));
    *g = Some((Instant::now(), on));
    on
}
/// can it be switched here? (the page says why not)
pub fn can_switch(v: &serde_json::Value) -> bool { !matches!(state(v), State::Never | State::Nix | State::Image) }
pub fn state(v: &serde_json::Value) -> State {
    if !cfg!(target_os = "linux") { return State::Never; }
    if std::path::Path::new("/etc/NIXOS").exists() { return State::Nix; }
    if std::path::Path::new("/run/ostree-booted").exists() { return State::Image; }
    let mut g = guard(&SEEN);
    if g.as_ref().is_none_or(|s| s.0.elapsed() > Duration::from_secs(4)) {
        use std::io::BufRead;
        let line = std::fs::File::open(dir().join("monolith.script")).ok().and_then(|f| std::io::BufReader::new(f).lines().next()?.ok());
        *g = Some((Instant::now(), line, screens()));
    }
    let (_, line, size) = g.as_ref().unwrap();
    let (d, l) = picked(v);
    state_of(line.as_deref(), &stamp_of(d, l, made_for(d, *size)))
}

/// `monolith-bar boot-art settled DIR`: the one picked, made for this computer. Says what it is for
/// the terminal: "Prism with the Gentoo logo|2560x1440"
pub fn settled(to: Option<&String>) -> i32 {
    let Some(to) = to else { eprintln!("boot-art settled DIR"); return 2 };
    let v = crate::settings::current();
    let (d, l) = picked(&v);
    let (w, h) = made_for(d, screens());
    match crate::bootart::write(std::path::Path::new(to), d, l, w, h, &mut Painter::new()) {
        Ok(_) => { println!("{}|{w}x{h}", if d.id == "own" { format!("{}'s own animation", l.name) } else { format!("{} with the {} logo", d.name, l.name) }); 0 }
        Err(e) => { eprintln!("{e}"); 1 }
    }
}

// ── the stage ──

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Play { Start, Password, Off }
static PLAY: Mutex<Play> = Mutex::new(Play::Start);
/// counted up for every time it's played: an older one stops
static TURN: AtomicU64 = AtomicU64::new(0);
struct Reel { key: String, turn: u64, pic: Option<Arc<Pixmap>> }
static REEL: Mutex<Option<Reel>> = Mutex::new(None);

/// a picture is there: the window is told (true: the last one)
pub static FRAME: std::sync::OnceLock<calloop::channel::Sender<bool>> = std::sync::OnceLock::new();
/// where it was drawn last, in the window's own pixels, and how round
static AT: Mutex<Option<(i32, i32, f32)>> = Mutex::new(None);
/// a drawing of the page begins: the stage says where it is if it's in view
pub fn begin() { *guard(&AT) = None; }
/// it's on the screen, some of it at least
pub fn in_view() -> bool { guard(&AT).is_some() }
fn shown() -> Option<(Arc<Pixmap>, i32, i32, f32)> { let at = (*guard(&AT))?; Some((guard(&REEL).as_ref()?.pic.clone()?, at.0, at.1, at.2)) }
/// the window just drawn has it whole and plain, nothing over it: only then can the next picture
/// go over it alone (looked at in a grid of points; scrolled half away, or under a style's own
/// lines, they differ)
pub fn settle(canvas: &[u8], w: usize) -> bool {
    let Some((pic, x, y, r)) = shown() else { return false };
    let (pw, ph, h) = (pic.width() as i32, pic.height() as i32, (canvas.len() / 4 / w.max(1)) as i32);
    if x < 0 || y < 0 || x + pw > w as i32 || y + ph > h { return false; }
    let r = r.ceil() as i32 + 2;
    let same = |px: i32, py: i32| { let (a, b) = (((y + py) as usize * w + (x + px) as usize) * 4, (py * pw + px) as usize * 4); canvas[a..a + 4] == pic.data()[b..b + 4] };
    (0..=24).all(|i| { let (a, b) = (r + (pw - 2 * r - 1) * i / 24, r + (ph - 2 * r - 1) * i / 24); same(a, 1) && same(a, ph - 2) && same(1, b) && same(pw - 2, b) && (1..8).all(|k| same(a, ph * k / 8)) })
}
/// the picture there is now, over the window as it was; what changed
pub fn over(canvas: &mut [u8], w: u32, h: u32) -> Option<[i32; 4]> {
    let (pic, x, y, r) = shown()?;
    let mut pm = PixmapMut::from_bytes(canvas, w, h)?;
    crate::pages::blit_round(&mut pm, &pic, x as f32, y as f32, r);
    Some([x, y, pic.width() as i32, pic.height() as i32])
}

/// one of the stage's buttons
pub fn play(what: &str) {
    *guard(&PLAY) = match what { "password" => Play::Password, "off" => Play::Off, _ => Play::Start };
    TURN.fetch_add(1, Ordering::Relaxed);
    if let Some(r) = guard(&REEL).as_mut() { r.key.clear(); }
}
fn swapped(p: &Pixmap) -> Pixmap { let mut p = p.clone(); for q in p.data_mut().chunks_exact_mut(4) { q.swap(0, 2); } p }

/// plays it on a thread of its own, a picture at a time, while someone looks
fn roll(key: String, turn: u64, d: &'static Design, l: &'static Logo, w: u32, h: u32, what: Play, still: bool) {
    std::thread::spawn(move || {
        let show = Show::new(d, l, w, h, if what == Play::Off { "shutdown" } else { "boot" }, &mut Painter::new());
        let Ok(mut show) = show else { return };
        let put = |p: Pixmap, last: bool| -> bool {
            let mut g = guard(&REEL);
            let Some(r) = g.as_mut().filter(|r| r.key == key && r.turn == turn) else { return false };
            r.pic = Some(Arc::new(p));
            drop(g);
            if let Some(tx) = FRAME.get() { let _ = tx.send(last); }
            true
        };
        let (took, end) = (3.4, match what { Play::Start => 6.2, Play::Password => 7.5, Play::Off => 2.2 });
        let t0 = Instant::now();
        let mut n = 0u32;
        while (n as f64) * 0.02 < end {
            // (two steps a picture: 25 a second is plenty at this size)
            for _ in 0..2 {
                n += 1;
                let t = n as f64 * 0.02;
                if what == Play::Password {
                    if n >= 60 && n < 200 && n % 14 == 4 { let _ = show.play.tell("SetDisplayPasswordFunction", &[V::Str("".into()), V::Num(((n - 60) / 14) as f64)]); }
                    if n == 210 { let _ = show.play.tell("SetDisplayNormalFunction", &[]); }
                }
                if n % 11 == 5 { let _ = show.play.tell("SetUpdateStatusFunction", &[V::Str(["systemd-journald.service", "systemd-udevd.service", "boot.mount", "home.mount", "dbus.service", "NetworkManager.service", "bluetooth.service", "sddm.service"][(n / 11 % 8) as usize].into())]); }
                let went = if what == Play::Password { if n < 60 { t } else { (t - 3.0).max(1.2) } } else { t };
                if show.step((went / took).min(1.0)).is_err() { return; }
            }
            if still { continue; }
            if !put(swapped(show.picture()), n as f64 * 0.02 >= end) { return; }
            let ahead = Duration::from_millis(n as u64 * 20).saturating_sub(t0.elapsed());
            std::thread::sleep(ahead);
        }
        if still { put(swapped(show.picture()), true); }
        // (shut down, it's black: after a moment it starts up again)
        if what == Play::Off && !still {
            std::thread::sleep(Duration::from_millis(700));
            if guard(&REEL).as_ref().is_some_and(|r| r.key == key && r.turn == turn) { play("start"); if let Some(tx) = FRAME.get() { let _ = tx.send(true); } }
        }
    });
}

/// the preview, playing: as wide as the page to 640, and its buttons under it
#[allow(clippy::too_many_arguments)]
pub fn stage(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    // (beside it, room for what it is and its buttons; in a narrow window they're under it)
    let beside = w >= 760.0;
    let gap = 24.0;
    let wide = if beside { (w - gap - 250.0).min(720.0) } else { w.min(640.0) }.floor();
    let tall = (wide * 9.0 / 16.0).round();
    let (x0, x) = (x, if beside { x } else { x + ((w - wide) / 2.0).floor() });
    let mut what = *guard(&PLAY);
    if let Some(pm) = pm.as_deref_mut() {
        fn rest() { *guard(&REEL) = None; *guard(&AT) = None; *guard(&PLAY) = Play::Start; TURN.fetch_add(1, Ordering::Relaxed); }
        crate::pages::rests(rest);
        let (d, l) = picked(&st.v);
        let (pw, ph) = ((wide * s).round() as u32, (tall * s).round() as u32);
        let mut g = guard(&REEL);
        // (another one picked: it starts up, whatever the last one was doing)
        let pick = format!("{} {} ", d.id, l.id);
        if what != Play::Start && g.as_ref().is_some_and(|r| !r.key.is_empty() && !r.key.starts_with(&pick)) { what = Play::Start; *guard(&PLAY) = what; }
        let key = format!("{pick}{pw}x{ph} {}", what as u8);
        if g.as_ref().is_none_or(|r| r.key != key) {
            // (another one: the last picture stays till the new one has its first)
            let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
            let pic = g.take().and_then(|r| r.pic).filter(|p| p.width() == pw && p.height() == ph);
            *g = Some(Reel { key: key.clone(), turn, pic });
            roll(key, turn, d, l, pw, ph, what, crate::settings::is_still(&st.v));
        }
        let pic = g.as_ref().and_then(|r| r.pic.clone());
        drop(g);
        Painter::pill(pm, x * s, (y + 4.0) * s, wide * s, tall * s, 14.0 * s, tiny_skia::Color::from_rgba8(10, 10, 11, 255));
        if let Some(pic) = pic { crate::pages::blit_round(pm, &pic, (x * s).round(), ((y + 4.0) * s).round(), 14.0 * s); }
        *guard(&AT) = Some(((x * s).round() as i32, ((y + 4.0) * s).round() as i32, 14.0 * s));
    }
    let d = picked(&st.v).0;
    let words = [("Starting up", "play_arrow", "start", Play::Start), ("With a disk password", "password", "password", Play::Password), ("Shutting down", "power_settings_new", "off", Play::Off)];
    if beside {
        let (cx, room) = (x + wide + gap, w - wide - gap);
        let lines = crate::pages::wrap(p, d.desc, 13.0 * s, room * s);
        // (in the middle of the picture's height: its name, what happens, the buttons under each other)
        let high = 30.0 + lines.len() as f32 * 18.0 + 22.0 + 3.0 * 44.0 - 6.0;
        let mut cy = y + 4.0 + ((tall - high) / 2.0).max(0.0);
        if let Some(pm) = pm.as_deref_mut() {
            let (_, _, _, text, sub, _) = crate::pages::tones(p);
            p.text_k(pm, d.name, cx * s, (cy + 11.0) * s, 20.0 * s, text, 5);
            for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, cx * s, (cy + 39.0 + i as f32 * 18.0) * s, 13.0 * s, sub, 0); }
        }
        cy += 30.0 + lines.len() as f32 * 18.0 + 22.0;
        for (label, icon, k, me) in words {
            crate::pages::press(p, pm.as_deref_mut(), cx, cy + 19.0, label, icon, what == me, Hit::Set("boot:play", k), st, hits, s);
            cy += 44.0;
        }
        return tall + 12.0;
    }
    // (as many in a row as fit, in the middle)
    let mut rows: Vec<(f32, Vec<usize>)> = Vec::new();
    for (i, b) in words.iter().enumerate() {
        let bw = crate::prefs::button_w(p, b.0, b.1, s) + 8.0;
        match rows.last_mut() { Some(r) if r.0 + bw - 8.0 <= w => { r.0 += bw; r.1.push(i); } _ => rows.push((bw, vec![i])) }
    }
    for (n, (long, row)) in rows.iter().enumerate() {
        let mut bx = x0 + ((w - long + 8.0) / 2.0).max(0.0);
        for i in row {
            let (label, icon, k, me) = words[*i];
            bx += crate::pages::press(p, pm.as_deref_mut(), bx, y + 4.0 + tall + 30.0 + n as f32 * 44.0, label, icon, what == me, Hit::Set("boot:play", k), st, hits, s) + 8.0;
        }
    }
    tall + 16.0 + rows.len() as f32 * 44.0
}

/// what it is, what's in place, and the buttons that change it
#[allow(clippy::too_many_arguments)]
pub fn intro(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let now = state(&st.v);
    let t = match now {
        State::Never => "Boot animations are shown by Plymouth, which is for Linux. You can still watch them here.",
        State::Nix => "On NixOS the boot animation is set in your system's configuration: boot.plymouth. You can still watch them here.",
        State::Image => "This system is updated as a whole image, so its boot animation can't be changed. You can still watch them here.",
        State::Out => "What this computer shows while it starts and shuts down, and when it asks for your disk's password. Putting one in place opens a terminal that says what it will do and asks first.",
        State::Other => "You picked another one than the one in place. It shows once you put it in place.",
        State::There if plymouth() != Some(true) => "This one is in place, but Plymouth is off, so nothing shows when this computer starts.",
        State::There => "This one is in place. It shows when this computer starts and shuts down.",
    };
    let th = crate::pages::part(p, pm.as_deref_mut(), &format!("text:{}", crate::i18n::tr(t)), x, y, w, s, st, hits).unwrap_or(0.0);
    if matches!(now, State::Never | State::Nix | State::Image) { return th; }
    let mid = y + th + 30.0;
    let mut bx = x;
    if now != State::There { bx += crate::pages::press(p, pm.as_deref_mut(), bx, mid, "Put it in place", "check", true, Hit::Set("boot:do", "place"), st, hits, s) + 8.0; }
    if now != State::Out { crate::pages::press(p, pm.as_deref_mut(), bx, mid, "Take it out", "undo", false, Hit::Set("boot:do", "off"), st, hits, s); }
    th + 56.0
}

/// little pictures made on a thread, by name
type Kept = Vec<(String, Option<Arc<Pixmap>>)>;
static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
fn kept(key: String, most: usize, make: impl FnOnce() -> Option<Pixmap> + Send + 'static) -> Option<Arc<Pixmap>> {
    // (one after another: eight at once would hold the page up while it opens)
    static QUEUE: Mutex<()> = Mutex::new(());
    fn rest() { guard(&KEPT).clear(); }
    crate::pages::rests(rest);
    let mut g = guard(&KEPT);
    if let Some(k) = g.iter().find(|k| k.0 == key) { return k.1.clone(); }
    if g.len() >= most { g.remove(0); }
    g.push((key.clone(), None));
    drop(g);
    std::thread::spawn(move || {
        let _turn = guard(&QUEUE);
        // (gone meanwhile: the page closed, or another logo)
        if !guard(&KEPT).iter().any(|k| k.0 == key) { return; }
        let pic = make().map(Arc::new);
        if let Some(k) = guard(&KEPT).iter_mut().find(|k| k.0 == key) { k.1 = pic; }
        crate::pages::redraw();
    });
    None
}
fn half(p: &Pixmap) -> Option<Pixmap> {
    let mut o = Pixmap::new(p.width() / 2, p.height() / 2)?;
    o.draw_pixmap(0, 0, p.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(0.5, 0.5), None);
    Some(o)
}

/// the eight, each at a good moment, with the logo picked
#[allow(clippy::too_many_arguments)]
pub fn designs(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let cols = if w < 420.0 { 2 } else if w < 760.0 { 3 } else { 4 };
    let gap = 10.0;
    let tw = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
    let ph = (tw * 9.0 / 16.0).floor();
    let th = ph + 30.0;
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let now = picked(&st.v).0.id;
    let logo = logo_of(st.v["boot"]["logo"].as_str().unwrap_or("auto"));
    let mut ring = None;
    for (i, d) in DESIGNS.iter().enumerate() {
        let (cx, cy) = (x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (th + gap));
        let hit = Hit::Set("boot.design", d.id);
        if now == d.id { ring = Some((cx, cy, tw, ph)); }
        if let Some(pm) = pm.as_deref_mut() {
            let inset = 3.0;
            let (iw, ih) = (((tw - inset * 2.0) * s).round() as u32, ((ph - inset * 2.0) * s).round() as u32);
            // (another logo: the one before stays till this one is made)
            let old = guard(&KEPT).iter().rev().find(|k| k.1.as_ref().is_some_and(|p| p.width() == iw && p.height() == ih) && k.0.starts_with(&format!("design {} ", d.id))).and_then(|k| k.1.clone());
            let pic = kept(format!("design {} {} {iw}x{ih}", d.id, logo.id), 64, move || {
                let mut show = Show::new(d, logo, iw * 2, ih * 2, "boot", &mut Painter::new()).ok()?;
                for (n, u) in ["systemd-journald", "systemd-udevd", "boot", "home", "dbus", "NetworkManager"].iter().enumerate() { let _ = show.play.tell("SetUpdateStatusFunction", &[V::Str((*u).into())]); for _ in 0..(16 + n) { show.step(0.5).ok()?; } }
                half(&swapped(show.picture()))
            }).or(old);
            let t = crate::pick::tile("boot design", i, now == d.id, st.hover.as_ref() == Some(&hit));
            t.draw(pm, (cx, cy, tw, th), s, |pm| {
                crate::prefs::boxed(pm, cx, cy, tw, ph, 12.0, t.fill(high, highest, high), 1.0, crate::draw::rim(faint(text), high), s);
                let (px, py) = (((cx + inset) * s).round(), ((cy + inset) * s).round());
                Painter::pill(pm, px, py, iw as f32, ih as f32, 9.0 * s, tiny_skia::Color::from_rgba8(10, 10, 11, 255));
                if let Some(pic) = &pic { crate::pages::blit_round(pm, pic, px, py, 9.0 * s); }
                let size = 12.5 * s;
                let lw = p.width_k(d.name, size, 5);
                p.text_k(pm, d.name, cx * s + (tw * s - lw) / 2.0, (cy + ph + 14.0) * s, size, crate::draw::lerp(sub, text, t.k), 5);
            });
        }
        hits.push((cx, cy, tw, th, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "boot design", ring, (x, y), 12.0, 2.5, accent, s); }
    // (the one picked, in a line of its own)
    let rows = DESIGNS.len().div_ceil(cols) as f32;
    rows * (th + gap)
}

/// the logos: your system's own first
#[allow(clippy::too_many_arguments)]
pub fn logos(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let gap = 8.0;
    let cols = (((w + gap) / (88.0 + gap)) as usize).max(3);
    let tw = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
    let th = 76.0;
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let now = st.v["boot"]["logo"].as_str().unwrap_or("auto").to_string();
    let now = if LOGOS.iter().any(|l| l.id == now) { now } else { "auto".into() };
    let mut ring = None;
    for i in 0..=LOGOS.len() {
        let (id, l, name) = if i == 0 { ("auto", logo_of("auto"), "This system's") } else { let l = &LOGOS[i - 1]; (l.id, l, l.name) };
        let (cx, cy) = (x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (th + gap));
        let hit = Hit::Set("boot.logo", id);
        if now == id { ring = Some((cx, cy, tw, th)); }
        if let Some(pm) = pm.as_deref_mut() {
            let size = (36.0 * s).round() as u32;
            let pic = kept(format!("logo {} {size}", l.id), 64, move || crate::bootart::small(l, size).map(|p| swapped(&p)));
            let t = crate::pick::tile("boot logo", i, now == id, st.hover.as_ref() == Some(&hit));
            t.draw(pm, (cx, cy, tw, th), s, |pm: &mut PixmapMut| {
                crate::prefs::boxed(pm, cx, cy, tw, th, 12.0, t.fill(high, highest, highest), 1.0, crate::draw::rim(faint(text), high), s);
                if let Some(pic) = &pic { crate::draw::blit_over(pm, pic, ((cx + (tw - 36.0) / 2.0) * s).round() as i32, ((cy + 11.0) * s).round() as i32, None); }
                let px = 11.0 * s;
                let shown = p.fit(&crate::i18n::tr(name), px, 0, (tw - 10.0) * s);
                let lw = p.width_k(&shown, px, 0);
                p.text_k(pm, &shown, cx * s + (tw * s - lw) / 2.0, (cy + 60.0) * s, px, crate::draw::lerp(sub, text, t.k), 0);
            });
        }
        hits.push((cx, cy, tw, th, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "boot logo", ring, (x, y), 12.0, 2.5, accent, s); }
    (LOGOS.len() + 1).div_ceil(cols) as f32 * (th + gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_in_place_is_told_from_what_is_picked() {
        let want = stamp_of(design("prism"), logo_of("gentoo"), (2560, 1440));
        assert_eq!(state_of(None, &want), State::Out);
        assert_eq!(state_of(Some("# something else"), &want), State::Out);
        assert_eq!(state_of(Some(&format!("# monolith-boot {want}")), &want), State::There);
        for other in [stamp_of(design("rise"), logo_of("gentoo"), (2560, 1440)), stamp_of(design("prism"), logo_of("niri"), (2560, 1440)), stamp_of(design("prism"), logo_of("gentoo"), (1920, 1080))] {
            assert_eq!(state_of(Some(&format!("# monolith-boot {other}")), &want), State::Other);
        }
        // the script that's written says so itself
        assert!(crate::bootart::first_line(design("prism"), logo_of("gentoo"), 2560, 1440) == format!("# monolith-boot {want}"));
    }
    #[test]
    fn plymouth_is_told_on_or_off_from_the_boot_menu() {
        let d = std::env::temp_dir().join(format!("monolith-ply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |p: &str, t: &str| { let f = d.join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap(); };
        put("proc/cmdline", "root=/dev/sda2 rw quiet splash\n");
        assert_eq!(plymouth_in(&d), None);
        put("usr/sbin/plymouthd", "");
        assert_eq!(plymouth_in(&d), Some(true));
        // (switched off, not started again yet)
        put("etc/default/grub", "# plymouth.enable=0\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n");
        assert_eq!(plymouth_in(&d), Some(true));
        put("etc/default/grub", "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet plymouth.enable=0\"\n");
        assert_eq!(plymouth_in(&d), Some(false));
        put("etc/default/grub", "GRUB_CMDLINE_LINUX_DEFAULT=\"plymouth.enable=0\"\n");
        assert_eq!(plymouth_in(&d), Some(false));
        // (and on again, while the computer still runs from the start without it)
        put("etc/default/grub", "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n");
        put("proc/cmdline", "root=/dev/sda2 rw quiet plymouth.enable=0\n");
        assert_eq!(plymouth_in(&d), Some(false));
        put("var/lib/monolith/plymouth", "on\n");
        assert_eq!(plymouth_in(&d), Some(true));
        put("var/lib/monolith/plymouth", "off\n");
        assert_eq!(plymouth_in(&d), Some(false));
        std::fs::remove_file(d.join("var/lib/monolith/plymouth")).unwrap();
        put("proc/cmdline", "root=/dev/sda2 rw quiet\n");
        assert_eq!(plymouth_in(&d), Some(false));
        // (Limine's settings, switched off there and not started again yet)
        put("proc/cmdline", "root=/dev/sda2 rw quiet splash\n");
        put("etc/default/limine", "#KERNEL_CMDLINE[default]+=\"plymouth.enable=0\"\nKERNEL_CMDLINE[default]+=\"root=/dev/sda2 rw quiet splash\"\nKERNEL_CMDLINE[fallback]=\"rw plymouth.enable=0\"\n");
        assert_eq!(plymouth_in(&d), Some(true));
        put("etc/default/limine", "KERNEL_CMDLINE[default]+=\"root=/dev/sda2 rw quiet plymouth.enable=0\"\n");
        assert_eq!(plymouth_in(&d), Some(false));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_design_and_the_logo_are_picked_apart() {
        let (d, l) = picked(&serde_json::json!({ "boot": { "design": "own", "logo": "gentoo" } }));
        assert_eq!((d.id, l.id), ("own", "gentoo"));
        let (d, l) = picked(&serde_json::json!({ "boot": { "logo": "niri" } }));
        assert_eq!((d.id, l.id), ("rise", "niri"));
    }
    #[test]
    fn the_biggest_screen_as_plymouth_counts_it() {
        let d = std::env::temp_dir().join(format!("monolith-drm-{}", std::process::id()));
        assert_eq!(screens_in(&d), [(1920, 1080); 2]);
        let put = |n: &str, status: &str, modes: &str, cm: (u8, u8)| { let p = d.join(n); std::fs::create_dir_all(&p).unwrap(); std::fs::write(p.join("status"), status).unwrap(); std::fs::write(p.join("modes"), modes).unwrap(); let mut e = vec![0u8; 128]; (e[21], e[22]) = cm; std::fs::write(p.join("edid"), e).unwrap(); };
        put("card0-DP-1", "connected\n", "2560x1440\n1920x1080\n", (60, 34));
        put("card0-HDMI-A-1", "connected\n", "1920x1080i\n", (53, 30));
        put("card0-DP-3", "disconnected\n", "5120x2880\n", (60, 34));
        assert_eq!(screens_in(&d), [(2560, 1440), (1920, 1080)]);
        // (a laptop's fine pixels: Plymouth draws everything twice as big)
        put("card1-eDP-1", "connected\n", "3840x2400\n", (34, 21));
        assert_eq!(screens_in(&d), [(2560, 1440), (1920, 1080)]);
        // Console is made for the smallest (whole on every screen), the others for the biggest
        assert_eq!(made_for(design("console"), screens_in(&d)), (1920, 1080));
        assert_eq!(made_for(design("prism"), screens_in(&d)), (2560, 1440));
        assert_eq!(made_for(design("own"), screens_in(&d)), (2560, 1440));
        let _ = std::fs::remove_dir_all(&d);
    }
}
