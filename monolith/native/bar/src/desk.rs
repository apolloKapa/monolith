//! Desktop mode, as Monolith draws it with your settings (measured off the Quickshell shell): the
//! taskbar along the bottom (the stats, game mode, your pinned and open apps, the tray, the
//! notifications, network, sound and power), and the mini bars at the top: the workspaces
//! ("lines": a stroke each, the active one tall) on the left, the weather and the clock (the hours,
//! minutes and seconds as round pills, the hours on the accent; the date stacked) on the right.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::{c, Painter};
use crate::glyphs::icon;

pub const H: u32 = 51;          // bar.height
pub const MARGIN: i32 = 11;     // the mini bars' distance from the screen's edges
pub const DOCK_MARGIN: i32 = 9; // the taskbar's from the bottom
const R: f32 = 16.0;            // their corners

/// the mini bars' distance from the top, and their clock's pills: Desktop mode's, or (Desktop mode
/// off) from your bar's height as the shell's BarClock makes them, round((height − 14) × 0.78)
static MINI_TOP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(MARGIN);
static MINI_PILL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(38);
pub fn mini_top() -> i32 { MINI_TOP.load(std::sync::atomic::Ordering::Relaxed) }
pub fn set_minis(island_h: Option<u32>) {
    use std::sync::atomic::Ordering::Relaxed;
    match island_h {
        Some(h) => { MINI_TOP.store(8, Relaxed); MINI_PILL.store((((h as f32) - 14.0) * 0.78).round().max(16.0) as u32, Relaxed); }
        None => { MINI_TOP.store(MARGIN, Relaxed); MINI_PILL.store(38, Relaxed); }
    }
}

/// a bar's pill: your surface at the panel opacity, a light edge (the shell's "solid" look)
pub fn pill(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    // (the surface at the panel opacity; the style's edge, the accent at half; one layer each)
    let (fill, edge) = (p.colors.frame(), with_alpha(p.colors.accent, 128));
    Painter::pill(pm, x, y, w, h, R * s, edge);
    crate::notify::clear_inside(pm, x + s, y + s, w - 2.0 * s, h - 2.0 * s, R * s - s);
    Painter::pill(pm, x + s, y + s, w - 2.0 * s, h - 2.0 * s, R * s - s, fill);
}

fn with_alpha(col: Color, a: u8) -> Color { let mut x = col; x.set_alpha(a as f32 / 255.0); x }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct App { pub id: String, pub icon: String, pub running: bool, pub focused: bool,
    /// a window of it opened without the keys and hasn't had them since (the compositor's
    /// "urgent": Bedrock's Desktop mode): the taskbar shows it asking for you
    pub asking: bool,
    /// the number on its icon in the dock (Dock → Notification badges; 0: none)
    pub badge: u32 }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Bottom { pub cpu: u32, pub mem: u32, pub gpu: u32,
    /// the stats shown (bar.stats): icon and text each
    pub stats: Vec<(&'static str, String)>, pub apps: Vec<App>, pub tray: usize, pub notes: usize, pub dnd: bool, pub net: String, pub volume: Option<(f32, bool)>,
    /// arranging (an app held half a second): the pinned ones' count, and the one dragged and how far (px)
    pub editing: bool, pub pinned_n: usize, pub drag: Option<(usize, f32)>,
    /// arranging, animated: how far each app is from its slot (px: the ones making room slide
    /// there, a dropped one settles), and how long it's been arranging (s: the icons wiggle)
    pub offs: Vec<f32>, pub wiggle: Option<f32>,
    /// each app's icon size now, of its own (1: as it is; it grows under the pointer and gives
    /// when pressed, gliding there)
    pub zoom: Vec<f32>,
    /// the start button a grid instead of your distribution's logo (desktop.startIcon "grid")
    pub start_grid: bool,
    /// Desktop mode → Apps on the taskbar: at the start (before the stats), else after them in the middle
    pub apps_first: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Media, Stats, Gaming, Start, App(usize), Tray(usize), Notes, Net, Bt, Sound, Power, Workspace(u64), Clock, Unpin(usize), Pin(usize), Add, Done, Night, Awake, Shuffle, Cat, Keyboard, Osk, Convert, Download, About, Title, ShowDesk, Updates, Mic,
    /// the dock's player's buttons (#62): 0 previous, 1 play/pause, 2 next
    Player(u8) }

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// an app's icon `px` wide about (cx, cy), made from its picture at `src` px (the dock's magnified
/// apps: a few pictures for every size on the way)
pub fn draw_app_icon_from(pm: &mut PixmapMut, a: &App, cx: f32, cy: f32, px: f32, src: u32) {
    use tiny_skia::{FilterQuality, PixmapPaint, Transform};
    let Some(ic) = icon_of(a, src.max(8)) else { return };
    let k = px / ic.width().max(1) as f32;
    let half = ic.width() as f32 * k / 2.0;
    pm.draw_pixmap(0, 0, ic.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k).post_translate(cx - half, cy - half), None);
}

/// an app's icon (the theme's, a path), kept for the bar
/// an app's icon, its middle at (cx, cy), `px` across times `zoom` (it grows under the pointer:
/// taken from a bigger picture then, so it stays sharp), turned `deg` degrees
pub fn draw_app_icon(pm: &mut PixmapMut, a: &App, cx: f32, cy: f32, px: f32, zoom: f32, deg: f32) {
    use tiny_skia::{BlendMode, FilterQuality, PixmapPaint, Transform};
    // (where it sits at rest: on whole pixels)
    let (rx, ry) = ((cx - px / 2.0).round(), (cy - px / 2.0).round());
    if (zoom - 1.0).abs() < 0.004 && deg == 0.0 {
        if let Some(ic) = icon_of(a, px.round() as u32) { crate::draw::blit_over(pm, &ic, rx as i32, ry as i32, None); }
        return;
    }
    if deg != 0.0 {
        let src = if zoom > 1.0 { (px * 1.3).ceil() } else { px.round() };
        let Some(ic) = icon_of(a, src as u32) else { return };
        let k = px * zoom / ic.width().max(1) as f32;
        let half = ic.width() as f32 * k / 2.0;
        let tr = Transform::from_scale(k, k).post_translate(cx - half, cy - half).post_rotate_at(deg, cx, cy);
        pm.draw_pixmap(0, 0, ic.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, tr, None);
        return;
    }
    // Growing under the pointer, giving when pressed. It grows and shrinks about the very middle
    // it rests on, and starts from the very picture it rests as. (It was drawn from a bigger
    // picture made smaller, about a middle that wasn't on whole pixels: the first frame of a
    // hover, and the last of its end, showed another drawing of the icon half a pixel aside. A
    // little jump each time the pointer came or went, if you looked closely.) On its way to its
    // full size it turns into the bigger picture, which is the sharp one there
    let (mx, my) = (rx + px.round() / 2.0, ry + px.round() / 2.0);
    let Some(rest) = icon_of(a, px.round() as u32) else { return };
    let lay = |pm: &mut PixmapMut, ic: &Pixmap, mx: f32, my: f32, opacity: f32, blend: BlendMode| {
        let k = px * zoom / ic.width().max(1) as f32;
        let half = ic.width() as f32 * k / 2.0;
        pm.draw_pixmap(0, 0, ic.as_ref(), &PixmapPaint { opacity, blend_mode: blend, quality: FilterQuality::Bilinear }, Transform::from_scale(k, k).post_translate(mx - half, my - half), None);
    };
    let f = ((zoom - 1.0) / 0.08).clamp(0.0, 1.0);
    if f <= 0.0 { lay(pm, &rest, mx, my, 1.0, BlendMode::SourceOver); return; }
    let Some(big) = icon_of(a, (px * 1.3).ceil() as u32) else { lay(pm, &rest, mx, my, 1.0, BlendMode::SourceOver); return; };
    if f >= 1.0 { lay(pm, &big, mx, my, 1.0, BlendMode::SourceOver); return; }
    // (part one, part the other: mixed aside, where adding them is exact, then laid on)
    let side = (px * zoom).ceil() as u32 + 2;
    let Some(mut tmp) = Pixmap::new(side, side) else { return };
    let (ox, oy) = ((mx - side as f32 / 2.0).floor(), (my - side as f32 / 2.0).floor());
    lay(&mut tmp.as_mut(), &rest, mx - ox, my - oy, 1.0 - f, BlendMode::Plus);
    lay(&mut tmp.as_mut(), &big, mx - ox, my - oy, f, BlendMode::Plus);
    crate::draw::blit_over(pm, &tmp, ox as i32, oy as i32, None);
}

pub fn icon_of(a: &App, px: u32) -> Option<Pixmap> {
    ICONS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() { *c = Some(crate::icons::Icons::new("#ffffff")); }
        let ic = c.as_mut()?;
        // (no icon by the name it came with (an open window's is its app id, which many apps'
        // icons aren't named after): the one its desktop file names. Only the app id was tried, so
        // such an app had the plain "program" icon in the dock, open or pinned from there)
        // (the one you gave it: appicons.rs)
        if let Some(pm) = crate::appicons::of_window(&a.id).and_then(|n| ic.get(&n, px).cloned()) { return Some(pm); }
        if let Some(pm) = ic.get(&a.icon, px) { return Some(pm.clone()); }
        if let Some(pm) = file_icon(&a.id).and_then(|n| ic.get(&n, px)) { return Some(pm.clone()); }
        ic.get(&a.id.to_lowercase(), px).cloned().or_else(|| ic.get("application-x-executable", px).cloned())
    })
}

/// the icon an app's desktop file names (launcher::desktop_icon), remembered: asked at every
/// drawing. One not found is looked for again after a while (the app may be installed since)
fn file_icon(id: &str) -> Option<String> {
    thread_local! { static SEEN: std::cell::RefCell<std::collections::HashMap<String, (Option<String>, std::time::Instant)>> = std::cell::RefCell::new(Default::default()); }
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if let Some((icon, at)) = s.get(id) { if icon.is_some() || at.elapsed() < std::time::Duration::from_secs(20) { return icon.clone(); } }
        let icon = crate::launcher::desktop_icon(id);
        s.insert(id.to_string(), (icon.clone(), std::time::Instant::now()));
        icon
    })
}

// ── the mini bars ──

/// the workspaces mini bar's width
pub fn ws_width(n: usize) -> u32 { (24.0 + n.max(1) as f32 * 4.0 + (n.max(1) - 1) as f32 * 9.0).max(40.0) as u32 }

/// a workspace's mark at rest: its height and how lit it is
pub fn ws_look(w: &crate::niri::Workspace) -> (f32, f32) {
    if w.active { (22.0, 1.0) } else if w.has_windows { (12.0, 0.5) } else { (8.0, 0.0) }
}

/// the workspaces' marks; `looks`: each one's height now and how lit it is (0 empty, 0.5 with
/// windows, 1 the one you're on), which glide to where they belong when you switch
pub fn paint_workspaces(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, ws: &[crate::niri::Workspace], looks: &[(f32, f32)]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mid = h as f32 / 2.0;
    let n = ws.len().max(1);
    let total = n as f32 * 4.0 * s + (n - 1) as f32 * 9.0 * s;
    let mut x = (w as f32 - total) / 2.0;
    let mut hits = Vec::new();
    let mix = |a: Color, b: Color, k: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(b);
    for (k, wsp) in ws.iter().enumerate() {
        let (lh, tone) = looks.get(k).copied().unwrap_or(ws_look(wsp));
        let col = if tone <= 0.5 { mix(p.colors.faint, p.colors.dim, (tone * 2.0).clamp(0.0, 1.0)) } else { mix(p.colors.dim, p.colors.text, ((tone - 0.5) * 2.0).clamp(0.0, 1.0)) };
        let lh = lh.max(3.0);
        Painter::pill(&mut pm, x, mid - lh * s / 2.0, 4.0 * s, lh * s, 2.0 * s, col);
        hits.push((x / s - 4.0, x / s + 8.0, Hit::Workspace(wsp.id)));
        x += 13.0 * s;
    }
    hits
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Weather { pub temp: f32, pub code: u32, pub day: bool, pub feels: f32, pub city: String,
    /// the next hours: ("15:00", temperature, code)
    pub hours: Vec<(String, f32, u32)>,
    /// each hour's chance of rain (%), and the next days: ("2026-11-28", high, low, code)
    pub rain: Vec<u32>,
    pub days: Vec<(String, f32, f32, u32)>,
    /// the air's humidity (%), the wind (km/h, or mph in °F), how strong the sun is
    pub humid: Option<u32>, pub wind: Option<f32>, pub uv: Option<f32> }

pub fn weather_icon(code: u32, day: bool) -> &'static str {
    match code {
        0 => if day { "clear_day" } else { "clear_night" },
        1 | 2 => if day { "partly_cloudy_day" } else { "partly_cloudy_night" },
        3 => "cloud",
        4..=48 => "foggy",
        49..=57 => "rainy_light",
        58..=67 => "rainy",
        68..=77 => "weather_snowy",
        78..=82 => "rainy_heavy",
        83..=86 => "snowing_heavy",
        _ => "thunderstorm",
    }
}
pub fn describe(code: u32) -> &'static str {
    match code { 0 => crate::i18n::clear_sky(), 1 | 2 => "Partly cloudy", 3 => "Cloudy", 4..=48 => "Fog", 49..=57 => "Drizzle", 58..=67 => "Rain", 68..=77 => "Snow", 78..=82 => "Showers", 83..=86 => "Snow showers", _ => "Thunderstorm" }
}

/// the clock mini bar: [weather] [hh][mm][ss] date; returns its width when `canvas` is None
pub fn clock_layout(p: &mut Painter, canvas: Option<(&mut [u8], u32, u32)>, s: f32, hms: (u32, u32, u32), date: (&str, &str), weather: Option<&Weather>) -> u32 {
    let mut pm = canvas.and_then(|(cv, w, h)| { cv.fill(0); PixmapMut::from_bytes(cv, w, h) });
    let h = H as f32 * s;
    let mid = h / 2.0;
    let (text, dim) = (p.colors.text, p.colors.dim);
    if let Some(pm) = pm.as_mut() { let w = pm.width() as f32; pill(p, pm, 0.0, 0.0, w, h, s); }
    // (Desktop mode off: the bar's smaller words, as the shell's clock module has them)
    let compact = MINI_PILL.load(std::sync::atomic::Ordering::Relaxed) < 38;
    let (wpx, dpx) = if compact { (11.5 * s, 10.5 * s) } else { (13.0 * s, 12.0 * s) };
    let mut x = 22.0 * s;
    if let Some(wt) = weather {
        if let Some(pm) = pm.as_mut() { p.text(pm, &icon(weather_icon(wt.code, wt.day)).to_string(), x, mid, 17.0 * s, dim, true); }
        x += 22.0 * s;
        let t = format!("{}{}", wt.temp.round(), unit());
        // (cold blue, warm amber: the shell's tint of the temperature)
        // (in °C, whatever it is shown in: 28 °F was a warm day)
        let deg = if unit() == "°F" { (wt.temp - 32.0) / 1.8 } else { wt.temp };
        let tint = if deg < 18.0 { c(176, 214, 245, 255) } else if deg > 26.0 { c(245, 210, 160, 255) } else { text };
        if let Some(pm) = pm.as_mut() { p.text(pm, &t, x, mid, wpx, tint, false); }
        x += p.width(&t, wpx) + 7.0 * s;
        let d = describe(wt.code);
        if let Some(pm) = pm.as_mut() { p.text(pm, d, x, mid, wpx, dim, false); }
        x += p.width(d, wpx) + 20.0 * s;
    }
    let pill_px = MINI_PILL.load(std::sync::atomic::Ordering::Relaxed) as f32;
    let d = pill_px * s;
    // (Desktop mode's pills are round; the bar's are a little wider than tall, BarClock's)
    let dw = if pill_px >= 38.0 { d } else { (d * 1.1).round() };
    let fpx = if pill_px >= 38.0 { 20.0 * s } else { (pill_px * 0.6).round() * s };
    for (i, v) in [hms.0, hms.1, hms.2].iter().enumerate() {
        let t = format!("{v:02}");
        if let Some(pm) = pm.as_mut() {
            Painter::pill(pm, x, mid - d / 2.0, dw, d, d / 2.0, if i == 0 { p.colors.accent } else { p.colors.softer });
            // (the bar's pills: BarClock's bold digits)
            let k = if pill_px >= 38.0 { 0 } else { 5 };
            let tw = p.width_k(&t, fpx, k);
            let ink = if i == 0 { p.colors.ink } else { text };
            crate::digitfade::text_k(p, pm, i as u32, &t, x + (dw - tw) / 2.0, mid, fpx, ink, k);
        }
        x += dw + 3.0 * s;
    }
    x += 9.0 * s;
    let dw = p.width(date.0, dpx).max(p.width(date.1, dpx));
    let off = if compact { 6.0 } else { 8.0 };
    if let Some(pm) = pm.as_mut() {
        p.text(pm, date.0, x, mid - off * s, dpx, dim, false);
        p.text(pm, date.1, x, mid + (off + 1.0) * s, dpx, dim, false);
    }
    x += dw + 22.0 * s;
    (x / s).ceil() as u32
}

/// the logos the start button can show (Settings → Desktop mode → Start button logo, or the start
/// button held): its key, its name, the Symbols Nerd Font glyph. Distributions, then the BSDs and
/// other systems, then desktops. (NetBSD, DragonFly and GhostBSD have no logo in the font;
/// Exherbo's and modOS's are the shell's own drawings, draw::own_logo.)
pub const LOGOS: &[(&str, &str, char)] = &[
    ("alpine", "Alpine", '\u{f300}'), ("almalinux", "AlmaLinux", '\u{f31d}'), ("aosc", "AOSC OS", '\u{f301}'), ("arch", "Arch Linux", '\u{f303}'),
    ("archcraft", "Archcraft", '\u{f345}'), ("archlabs", "ArchLabs", '\u{f31e}'), ("arcolinux", "ArcoLinux", '\u{f346}'), ("artix", "Artix", '\u{f31f}'),
    ("biglinux", "BigLinux", '\u{f347}'), ("cachyos", "CachyOS", '\u{f385}'), ("centos", "CentOS", '\u{f304}'), ("coreos", "CoreOS", '\u{f305}'),
    ("crystal", "Crystal Linux", '\u{f348}'), ("debian", "Debian", '\u{f306}'), ("deepin", "deepin", '\u{f321}'), ("devuan", "Devuan", '\u{f307}'),
    ("elementary", "elementary OS", '\u{f309}'), ("endeavouros", "EndeavourOS", '\u{f322}'), ("exherbo", "Exherbo", crate::draw::LOGO_EXHERBO), ("fedora", "Fedora", '\u{f30a}'), ("fedora-inverse", "Fedora (filled)", '\u{f30b}'),
    ("garuda", "Garuda", '\u{f337}'), ("gentoo", "Gentoo", '\u{f30d}'), ("guix", "Guix", '\u{f325}'), ("hyperbola", "Hyperbola", '\u{f33a}'),
    ("kali", "Kali", '\u{f327}'), ("neon", "KDE neon", '\u{f331}'), ("kubuntu", "Kubuntu", '\u{f333}'), ("linuxmint", "Linux Mint", '\u{f30e}'),
    ("linuxmint-inverse", "Linux Mint (filled)", '\u{f30f}'), ("locos", "LocOS", '\u{f349}'), ("lxle", "LXLE", '\u{f33e}'), ("mageia", "Mageia", '\u{f310}'),
    ("mandriva", "Mandriva", '\u{f311}'), ("manjaro", "Manjaro", '\u{f312}'), ("modos", "modOS", crate::draw::LOGO_MODOS), ("mx", "MX Linux", '\u{f33f}'), ("nixos", "NixOS", '\u{f313}'),
    ("nobara", "Nobara", '\u{f380}'), ("opensuse", "openSUSE", '\u{f314}'), ("opensuse-tumbleweed", "openSUSE Tumbleweed", '\u{f37d}'), ("opensuse-leap", "openSUSE Leap", '\u{f37e}'),
    ("openwrt", "OpenWrt", '\u{f382}'), ("parabola", "Parabola", '\u{f340}'), ("parrot", "Parrot", '\u{f329}'), ("pop", "Pop!_OS", '\u{f32a}'),
    ("postmarketos", "postmarketOS", '\u{f374}'), ("puppy", "Puppy", '\u{f341}'), ("qubes", "Qubes", '\u{f342}'), ("raspbian", "Raspberry Pi OS", '\u{f315}'),
    ("rhel", "Red Hat", '\u{f316}'), ("rocky", "Rocky Linux", '\u{f32b}'), ("sabayon", "Sabayon", '\u{f317}'), ("slackware", "Slackware", '\u{f318}'),
    ("slackware-inverse", "Slackware (filled)", '\u{f319}'), ("solus", "Solus", '\u{f32d}'), ("tails", "Tails", '\u{f343}'), ("trisquel", "Trisquel", '\u{f344}'),
    ("ubuntu", "Ubuntu", '\u{f31b}'), ("ubuntu-inverse", "Ubuntu (filled)", '\u{f31c}'), ("vanilla", "Vanilla OS", '\u{f366}'), ("void", "Void", '\u{f32e}'),
    ("xerolinux", "XeroLinux", '\u{f34a}'), ("zorin", "Zorin OS", '\u{f32f}'),
    // the BSDs and other systems
    ("freebsd", "FreeBSD", '\u{f30c}'), ("freebsd-daemon", "FreeBSD (daemon)", '\u{f28f}'), ("openbsd", "OpenBSD", '\u{f328}'), ("illumos", "illumos", '\u{f326}'),
    ("steamos", "SteamOS", '\u{f04d3}'), ("tux", "Tux", '\u{f31a}'),
    // desktops
    ("hyprland", "Hyprland", '\u{f359}'), ("sway", "Sway", '\u{f35d}'), ("river", "river", '\u{f381}'), ("i3", "i3", '\u{f35a}'), ("bspwm", "bspwm", '\u{f355}'),
    ("kde", "KDE", '\u{f373}'), ("gnome", "GNOME", '\u{f361}'), ("xfce", "Xfce", '\u{f368}'), ("cinnamon", "Cinnamon", '\u{f35f}'), ("mate", "MATE", '\u{f365}'),
    ("budgie", "Budgie", '\u{f320}'), ("lxqt", "LXQt", '\u{f364}'), ("wayland", "Wayland", '\u{f367}'),
];

/// the logo of the system this is (/etc/os-release: its ID, else what it's like), read once
pub fn distro_auto() -> char {
    static AUTO: std::sync::OnceLock<char> = std::sync::OnceLock::new();
    *AUTO.get_or_init(|| {
        // (os-release IDs that aren't the logo's own key)
        static ALSO: &[(&str, &str)] = &[("funtoo", "gentoo"), ("calculate", "gentoo"), ("archarm", "arch"), ("pop_os", "pop"), ("suse", "opensuse"), ("opensuse-slowroll", "opensuse-tumbleweed"),
            ("ghostbsd", "freebsd"), ("midnightbsd", "freebsd"), ("nomadbsd", "freebsd"), ("hellosystem", "freebsd"), ("openindiana", "illumos"), ("omnios", "illumos"), ("smartos", "illumos"),
            ("bazzite", "fedora"), ("ultramarine", "fedora"), ("aurora", "fedora"), ("bluefin", "fedora"), ("holo", "steamos"), ("rhel", "rhel"), ("ol", "rhel"), ("endless", "debian")];
        let os = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).or_else(|_| std::fs::read_to_string("/var/run/os-release")).unwrap_or_default();
        let field = |k: &str| os.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim_matches(|c| c == '"' || c == '\'').to_string()).unwrap_or_default();
        // (a BSD without os-release: its kernel's name)
        let id = { let i = field("ID"); if i.is_empty() { std::process::Command::new("uname").arg("-s").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default() } else { i } };
        let like = field("ID_LIKE");
        std::iter::once(id.as_str()).chain(like.split_whitespace())
            .find_map(|i| { let k = ALSO.iter().find(|a| a.0 == i).map_or(i, |a| a.1); LOGOS.iter().find(|l| l.0 == k).map(|l| l.2) })
            .unwrap_or('\u{f31a}')
    })
}

/// the start button's logo: the one picked (desktop.startLogo), else your distribution's
pub fn distro_logo() -> char {
    let v = crate::settings::current();
    match v["desktop"]["startLogo"].as_str() {
        Some(k) if k != "auto" => LOGOS.iter().find(|l| l.0 == k).map_or_else(distro_auto, |l| l.2),
        _ => distro_auto(),
    }
}

// ── the media mini bar (media + visualizer, while a player has something) ──

/// bars (CavaBars, mirrored about the middle): `count` of them in `w`, `minimum` long at rest
#[allow(clippy::too_many_arguments)]
pub fn bars(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32) {
    let n = vals.len().max(1);
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = (v * h * 0.96).clamp(minimum, h);
        let bx = x + i as f32 * (bw + spacing);
        Painter::pill(pm, bx * s, (mid - bh / 2.0) * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s, col);
    }
}

/// the same bars growing from where they're asked to: the bottom, the top, or the middle both ways
#[allow(clippy::too_many_arguments)]
pub fn bars_at(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32, anchor: &str) {
    let n = vals.len().max(1);
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = (v * h * 0.96).clamp(minimum.min(h), h);
        let bx = x + i as f32 * (bw + spacing);
        let by = match anchor { "top" => mid - h / 2.0, "middle" => mid - bh / 2.0, _ => mid + h / 2.0 - bh };
        Painter::pill(pm, bx * s, by * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s, col);
    }
}

/// how the bar's visualiser draws its bars (Bar → Visualiser)
pub struct BarsLook { pub round: f32, pub smooth: bool, pub fade_edges: bool, pub dim_quiet: bool, pub blend: Option<Color> }

/// the bars as the visualiser's settings say: their ends' roundness, one smooth filled shape
/// instead of separate bars, fainter towards the ends, quiet bars dimmer, a second colour blended
/// in across them
#[allow(clippy::too_many_arguments)]
pub fn bars_look(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32, anchor: &str, o: &BarsLook) {
    let n = vals.len().max(1);
    let mix = |a: Color, b: Color, k: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha()).unwrap_or(a);
    // each bar's colour: blended along, fainter at the ends, dimmer when quiet
    let tone = |i: usize, v: f32| {
        let f = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let mut c = match o.blend { Some(b) => mix(col, b, f), None => col };
        let mut a = c.alpha();
        if o.fade_edges { a *= 0.45 + 0.55 * (1.0 - (f - 0.5).abs() * 2.0).powf(0.6); }
        if o.dim_quiet { a *= 0.55 + 0.45 * v.clamp(0.0, 1.0).sqrt(); }
        c.set_alpha(a.clamp(0.0, 1.0));
        c
    };
    let hgt = |v: f32| (v * h * 0.96).clamp(minimum.min(h), h);
    if o.smooth {
        // one filled shape through the bars' tops, its colour from the first to the last
        let step = w / (n.max(2) - 1) as f32;
        let base = match anchor { "top" => mid - h / 2.0, "middle" => mid, _ => mid + h / 2.0 };
        let top = |i: usize| { let bh = hgt(vals[i]); match anchor { "top" => base + bh, "middle" => mid - bh / 2.0, _ => base - bh } };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(x * s, top(0) * s);
        for i in 1..n {
            let (x0, x1) = (x + (i - 1) as f32 * step, x + i as f32 * step);
            let (y0, y1) = (top(i - 1), top(i));
            let cx = (x0 + x1) / 2.0;
            pb.cubic_to(cx * s, y0 * s, cx * s, y1 * s, x1 * s, y1 * s);
        }
        if anchor == "middle" {
            for i in (0..n).rev() { let bh = hgt(vals[i]); let y = mid + bh / 2.0; let xx = x + i as f32 * step; pb.line_to(xx * s, y * s); }
        } else {
            pb.line_to((x + w) * s, base * s);
            pb.line_to(x * s, base * s);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.anti_alias = true;
            let avg = vals.iter().sum::<f32>() / n as f32;
            let (c0, c1) = (tone(0, avg), tone(n - 1, avg));
            let cm = tone(n / 2, avg);
            match tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(x * s, 0.0), tiny_skia::Point::from_xy((x + w) * s, 0.0),
                vec![tiny_skia::GradientStop::new(0.0, c0), tiny_skia::GradientStop::new(0.5, cm), tiny_skia::GradientStop::new(1.0, c1)], tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                Some(sh) => paint.shader = sh,
                None => paint.set_color(cm),
            }
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
        return;
    }
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = hgt(*v);
        let bx = x + i as f32 * (bw + spacing);
        let by = match anchor { "top" => mid - h / 2.0, "middle" => mid - bh / 2.0, _ => mid + h / 2.0 - bh };
        let r = (bw.min(bh) / 2.0) * o.round;
        Painter::pill_plain(pm, bx * s, by * s, bw * s, bh * s, r * s, tone(i, *v));
    }
}

/// an app's icon by its id alone (a window's app)
pub fn icon_by_id(id: &str, px: u32) -> Option<Pixmap> { icon_of(&App { id: id.to_string(), icon: id.to_lowercase(), running: false, focused: false, asking: false, badge: 0 }, px) }

/// the media mini bar: the cover (turning while it plays), the title, the bars; returns its width
/// when `canvas` is None
#[allow(clippy::too_many_arguments)]
pub fn media_layout(p: &mut Painter, canvas: Option<(&mut [u8], u32, u32)>, s: f32, title: &str, art: Option<&Pixmap>, turn: f32, levels: &[f32]) -> u32 {
    let mut pm = canvas.and_then(|(cv, w, h)| { cv.fill(0); PixmapMut::from_bytes(cv, w, h) });
    let mid = H as f32 / 2.0;
    let mut t = title.to_string();
    while p.width(&t, 11.0 * s) / s > 360.0 && t.chars().count() > 1 { t.pop(); }
    if t != title { t.push('…'); }
    let tw = p.width(&t, 11.0 * s) / s;
    let w = 20.0 + 22.0 + 6.0 + tw + 20.0 + 46.0 + 21.0;
    if let Some(pm) = pm.as_mut() {
        let pw = pm.width() as f32;
        pill(p, pm, 0.0, 0.0, pw, H as f32 * s, s);
        let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        Painter::pill(pm, 20.0 * s, (mid - 11.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, control);
        if let Some(a) = art {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, tiny_skia::PathBuilder::from_circle(31.0 * s, mid * s, 11.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity()); }
            let k = 22.0 * s / a.width().min(a.height()) as f32;
            let tr = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, 20.0 * s, (mid - 11.0) * s).post_rotate_at(turn, 31.0 * s, mid * s);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, mask.as_ref());
        }
        p.text(pm, &t, 48.0 * s, mid * s, 11.0 * s, p.colors.text, false);
        let vals = crate::cava::resample(levels, 9);
        let quiet = vals.iter().all(|v| *v < 0.01);
        let col = with_alpha(p.colors.accent, if quiet { 110 } else { 255 });
        bars(pm, 48.0 + tw + 20.0, mid, 46.0, 16.0, &vals, 2.0, 2.0, col, s);
    }
    w.ceil() as u32
}

/// the weather's unit as shown: °C, or °F (General → Temperature units). The weather is asked for in it
pub fn unit() -> &'static str { if crate::settings::get("weather.unit").as_str() == Some("imperial") { "°F" } else { "°C" } }

#[cfg(test)]
mod icon_tests {
    use super::*;

    /// the most two drawings of an icon differ in any one colour of any one pixel
    fn apart(a: &Pixmap, b: &Pixmap) -> u8 { a.data().iter().zip(b.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0) }

    #[test]
    fn an_icon_grows_from_how_it_rests() {
        let a = App { id: "x".into(), icon: "application-x-executable".into(), ..Default::default() };
        // (no icon theme on this machine: nothing to draw)
        if icon_of(&a, 31).is_none() { return; }
        let draw = |zoom: f32| { let mut pm = Pixmap::new(64, 64).unwrap(); draw_app_icon(&mut pm.as_mut(), &a, 32.3, 31.6, 31.0, zoom, 0.0); pm };
        let rest = draw(1.0);
        assert!(rest.data().iter().any(|v| *v != 0), "nothing drawn");
        // the first frame of a hover, and of a press, is all but the icon at rest
        assert!(apart(&rest, &draw(1.005)) <= 24, "a jump as it starts to grow: {}", apart(&rest, &draw(1.005)));
        assert!(apart(&rest, &draw(0.995)) <= 24, "a jump as it starts to give: {}", apart(&rest, &draw(0.995)));
        // and no frame of the way up is far from the one before
        let mut last = rest;
        for k in 1..=40 { let now = draw(1.0 + 0.08 * k as f32 / 40.0); assert!(apart(&last, &now) <= 40, "a jump at step {k}: {}", apart(&last, &now)); last = now; }
    }
}
