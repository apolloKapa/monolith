//! The boot animations (Plymouth): seven designs that take any of the logos here, and for each logo
//! one that's made for it alone (bootown.rs).
//! Monolith makes the pictures (this file) at the screen's own size, and a small script moves them
//! (boot/*.script, Plymouth's script language). What's made is a folder Plymouth can use as it is:
//! `monolith boot-theme` puts it in place, which takes root. Settings runs the same script for its
//! preview (plyscript.rs), so what's seen there is what starts the computer.

use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{Color, Pixmap, PixmapMut, PremultipliedColorU8, Transform};

use crate::plyscript::{Play, V};

pub struct Logo { pub id: &'static str, pub name: &'static str, pub color: u32, pub group: u8, svg: &'static [u8] }
/// (group: 0 Monolith's own, 1 window managers, 2 systems)
pub const LOGOS: &[Logo] = &[
    Logo { id: "monolith", name: "Monolith", color: 0xe8672f, group: 0, svg: include_bytes!("../logos/os/monolith-bare.svg") },
    Logo { id: "bedrock", name: "Bedrock", color: 0xc9c9c9, group: 0, svg: include_bytes!("../logos/bedrock.svg") },
    Logo { id: "modos", name: "modOS", color: 0xe8edf4, group: 0, svg: include_bytes!("../logos/os/modos.svg") },
    Logo { id: "niri", name: "niri", color: 0xe0705a, group: 1, svg: include_bytes!("../logos/niri.svg") },
    Logo { id: "hyprland", name: "Hyprland", color: 0x58e1ff, group: 1, svg: include_bytes!("../logos/hyprland.svg") },
    Logo { id: "sway", name: "sway", color: 0xa9ba4a, group: 1, svg: include_bytes!("../logos/sway.svg") },
    Logo { id: "mango", name: "mango", color: 0xffba1d, group: 1, svg: include_bytes!("../logos/mango.svg") },
    Logo { id: "driftwm", name: "DriftWM", color: 0x8fb3e8, group: 1, svg: include_bytes!("../logos/driftwm.svg") },
    Logo { id: "umbriel", name: "Umbriel", color: 0xb9a6e8, group: 1, svg: include_bytes!("../logos/umbriel.svg") },
    Logo { id: "archlinux", name: "Arch", color: 0x1f9ce6, group: 2, svg: include_bytes!("../logos/os/archlinux.svg") },
    Logo { id: "cachyos", name: "CachyOS", color: 0x1fd6a4, group: 2, svg: include_bytes!("../logos/os/cachyos.svg") },
    Logo { id: "gentoo", name: "Gentoo", color: 0xa79bdc, group: 2, svg: include_bytes!("../logos/os/gentoo.svg") },
    Logo { id: "debian", name: "Debian", color: 0xe0305a, group: 2, svg: include_bytes!("../logos/os/debian.svg") },
    Logo { id: "ubuntu", name: "Ubuntu", color: 0xe95420, group: 2, svg: include_bytes!("../logos/os/ubuntu.svg") },
    Logo { id: "fedora", name: "Fedora", color: 0x51a2da, group: 2, svg: include_bytes!("../logos/os/fedora.svg") },
    Logo { id: "opensuse", name: "openSUSE", color: 0x73ba25, group: 2, svg: include_bytes!("../logos/os/opensuse.svg") },
    Logo { id: "nixos", name: "NixOS", color: 0x6f97e8, group: 2, svg: include_bytes!("../logos/os/nixos.svg") },
    Logo { id: "alpinelinux", name: "Alpine", color: 0x2f9ccc, group: 2, svg: include_bytes!("../logos/os/alpinelinux.svg") },
    Logo { id: "voidlinux", name: "Void", color: 0x62a884, group: 2, svg: include_bytes!("../logos/os/voidlinux.svg") },
    Logo { id: "artixlinux", name: "Artix", color: 0x10a0cc, group: 2, svg: include_bytes!("../logos/os/artixlinux.svg") },
    Logo { id: "endeavouros", name: "EndeavourOS", color: 0x8f8fff, group: 2, svg: include_bytes!("../logos/os/endeavouros.svg") },
    Logo { id: "manjaro", name: "Manjaro", color: 0x35bfa4, group: 2, svg: include_bytes!("../logos/os/manjaro.svg") },
    Logo { id: "linuxmint", name: "Linux Mint", color: 0x86be43, group: 2, svg: include_bytes!("../logos/os/linuxmint.svg") },
    Logo { id: "popos", name: "Pop!_OS", color: 0x48b9c7, group: 2, svg: include_bytes!("../logos/os/popos.svg") },
    Logo { id: "nobaralinux", name: "Nobara", color: 0xf0f0f0, group: 2, svg: include_bytes!("../logos/os/nobaralinux.svg") },
    Logo { id: "garudalinux", name: "Garuda", color: 0xa468f5, group: 2, svg: include_bytes!("../logos/os/garudalinux.svg") },
    Logo { id: "zorin", name: "Zorin OS", color: 0x15a6f0, group: 2, svg: include_bytes!("../logos/os/zorin.svg") },
    Logo { id: "chimera", name: "Chimera", color: 0xe0607e, group: 2, svg: include_bytes!("../logos/os/chimera.svg") },
    Logo { id: "linux", name: "Linux", color: 0xfcc624, group: 2, svg: include_bytes!("../logos/os/linux.svg") },
    Logo { id: "freebsd", name: "FreeBSD", color: 0xe2443f, group: 2, svg: include_bytes!("../logos/os/freebsd.svg") },
    Logo { id: "openbsd", name: "OpenBSD", color: 0xf2ca30, group: 2, svg: include_bytes!("../logos/os/openbsd.svg") },];
/// modOS with few lines: for blocks, and small sizes
pub const MODOS_SMALL: &[u8] = include_bytes!("../logos/os/modos-small.svg");

pub struct Design { pub id: &'static str, pub name: &'static str, pub desc: &'static str, script: &'static str, run: f64 }
impl Design {
    /// reads from side to side: made for the smallest screen, so that it's whole on every one
    /// (Plymouth shows one picture on all screens, each its middle)
    pub fn fits(&self) -> bool { self.id == "console" }
}
pub const DESIGNS: &[Design] = &[
    Design { id: "rise", name: "Rise", desc: "The logo shoots up out of a dark floor and fills with light", script: include_str!("boot/rise.script"), run: 1.7 },
    Design { id: "stack", name: "Stack", desc: "Blocks rain down and build the logo from the bottom up", script: include_str!("boot/stack.script"), run: 2.5 },
    Design { id: "water", name: "Still water", desc: "The logo stands in a calm lake, with slow rings around it", script: include_str!("boot/water.script"), run: 2.5 },
    Design { id: "gates", name: "Gates", desc: "A flight through an endless row of doorways to the logo", script: include_str!("boot/gates.script"), run: 2.5 },
    Design { id: "prism", name: "Prism", desc: "A beam goes through the logo, made of glass, and comes out in every colour", script: include_str!("boot/prism.script"), run: 2.7 },
    Design { id: "comets", name: "Comets", desc: "Comets cross a night sky that warms towards morning", script: include_str!("boot/comets.script"), run: 2.7 },
    Design { id: "console", name: "Console", desc: "The start-up steps go by while the logo fills up block by block", script: include_str!("boot/console.script"), run: 2.5 },
    Design { id: "own", name: "The logo's own", desc: "Made just for this logo. Every logo has its own", script: "", run: own::RUN },
];
/// each logo's own
#[path = "bootown.rs"]
mod own;
const COMMON: &str = include_str!("boot/common.script");

/// (modOS's blocks were a design of their own for a day: they're its logo's own now)
pub fn design(id: &str) -> &'static Design { let id = if id == "modos" { "own" } else { id }; DESIGNS.iter().find(|d| d.id == id).unwrap_or(&DESIGNS[0]) }
pub fn logo(id: &str) -> &'static Logo { LOGOS.iter().find(|l| l.id == id).unwrap_or(&LOGOS[0]) }

/// "auto": the logo of the system this is, else Monolith's
pub fn logo_of(id: &str) -> &'static Logo {
    if id != "auto" && !id.is_empty() { return logo(id); }
    static OWN: std::sync::OnceLock<&'static Logo> = std::sync::OnceLock::new();
    OWN.get_or_init(|| {
        let os = ["/etc/os-release", "/usr/lib/os-release", "/var/run/os-release"].iter().find_map(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        logo_for(&os)
    })
}
fn logo_for(os: &str) -> &'static Logo {
    // (os-release's own words for the systems whose logo is called something else here)
    const ALSO: &[(&str, &str)] = &[("arch", "archlinux"), ("archarm", "archlinux"), ("alpine", "alpinelinux"), ("void", "voidlinux"), ("artix", "artixlinux"), ("garuda", "garudalinux"), ("pop", "popos"), ("nobara", "nobaralinux"), ("funtoo", "gentoo"), ("ghostbsd", "freebsd"), ("suse", "opensuse")];
    let field = |k: &str| os.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim_matches(['"', '\'']).to_lowercase()).unwrap_or_default();
    let (id, like) = (field("ID="), field("ID_LIKE="));
    std::iter::once(id.as_str()).chain(like.split_whitespace()).find_map(|i| {
        let i = if i.starts_with("opensuse") { "opensuse" } else { i };
        let k = ALSO.iter().find(|a| a.0 == i).map_or(i, |a| a.1);
        LOGOS.iter().find(|l| l.id == k && l.group != 1)
    }).unwrap_or(&LOGOS[0])
}

/// how the words get into the pictures: the shell's own letters (mono: the console's)
pub trait Ink { fn width(&mut self, s: &str, px: f32, mono: bool) -> f32; fn text(&mut self, pm: &mut PixmapMut, s: &str, x: f32, mid: f32, px: f32, col: Color, mono: bool); }

// ── pictures ──

type C3 = [f32; 3];
fn rgb(h: u32) -> C3 { [(h >> 16 & 255) as f32 / 255.0, (h >> 8 & 255) as f32 / 255.0, (h & 255) as f32 / 255.0] }
const BONE: C3 = [0.925, 0.906, 0.863];
const NIGHT: C3 = [0.043, 0.043, 0.047];
fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }
fn mix3(a: C3, b: C3, k: f32) -> C3 { [mix(a[0], b[0], k), mix(a[1], b[1], k), mix(a[2], b[2], k)] }
fn cl(x: f32) -> f32 { x.clamp(0.0, 1.0) }
fn io(x: f32) -> f32 { let x = cl(x); x * x * (3.0 - 2.0 * x) }
fn px(c: C3, a: f32) -> PremultipliedColorU8 {
    let a = cl(a);
    let f = |v: f32| ((cl(v) * a * 255.0 + 0.5) as u8).min((a * 255.0 + 0.5) as u8);
    PremultipliedColorU8::from_rgba(f(c[0]), f(c[1]), f(c[2]), (a * 255.0 + 0.5) as u8).unwrap_or(PremultipliedColorU8::TRANSPARENT)
}
/// a picture of so many pixels, each worked out by itself
fn paint(w: f32, h: f32, mut f: impl FnMut(f32, f32) -> (C3, f32)) -> Pixmap {
    let mut p = Pixmap::new((w.round() as u32).max(1), (h.round() as u32).max(1)).unwrap();
    let pw = p.width() as usize;
    for (i, d) in p.pixels_mut().iter_mut().enumerate() { let (c, a) = f((i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5); *d = px(c, a); }
    p
}
/// light: as much of it as it's bright, so what's behind shows through where it's faint. A grain
/// finer than a step of colour hides the steps in the dark
fn lit(c: C3, x: f32, y: f32) -> (C3, f32) {
    let m = c[0].max(c[1]).max(c[2]);
    if m <= 0.0015 { return ([0.0; 3], 0.0); }
    let a = cl(m + (grain(x, y) - 0.5) / 255.0);
    ([c[0] / m, c[1] / m, c[2] / m], a)
}
fn grain(x: f32, y: f32) -> f32 { let v = (x * 12.9898 + y * 78.233).sin() * 43758.547; v - v.floor() }
fn dither(c: C3, x: f32, y: f32) -> C3 { let d = (grain(x, y) - 0.5) / 255.0; [c[0] + d, c[1] + d, c[2] + d] }
fn rnd(n: f32) -> f32 { let v = (n * 127.1 + 11.7).sin() * 43758.547; v - v.floor() }
/// every pixel changed: (colour as it is without its see-through part, how solid)
fn each(p: &Pixmap, mut f: impl FnMut(f32, f32, C3, f32) -> (C3, f32)) -> Pixmap {
    let mut o = p.clone();
    let w = o.width() as usize;
    for (i, d) in o.pixels_mut().iter_mut().enumerate() {
        let a = d.alpha() as f32 / 255.0;
        let c = if a > 0.0 { [d.red() as f32 / 255.0 / a, d.green() as f32 / 255.0 / a, d.blue() as f32 / 255.0 / a] } else { [0.0; 3] };
        let (c, a) = f((i % w) as f32, (i / w) as f32, c, a);
        *d = px(c, a);
    }
    o
}
fn alpha(p: &Pixmap, x: i32, y: i32) -> f32 { if x < 0 || y < 0 || x >= p.width() as i32 || y >= p.height() as i32 { 0.0 } else { p.pixels()[(y * p.width() as i32 + x) as usize].alpha() as f32 / 255.0 } }
fn lay(p: &mut Pixmap, q: &Pixmap, x: i32, y: i32, op: f32) { p.draw_pixmap(x, y, q.as_ref(), &tiny_skia::PixmapPaint { opacity: op, ..Default::default() }, Transform::identity(), None); }
/// three passes of a plain average: as good as a soft lens
pub fn blur(v: &mut Vec<f32>, w: usize, h: usize, r: usize) {
    if r == 0 { return; }
    let k = 1.0 / (2 * r + 1) as f32;
    let mut o = vec![0.0; v.len()];
    for _ in 0..3 {
        for y in 0..h { let row = y * w; let mut s: f32 = (0..r).map(|x| if x < w { v[row + x] } else { 0.0 }).sum(); for x in 0..w { if x + r < w { s += v[row + x + r]; } if x > r { s -= v[row + x - r - 1]; } o[row + x] = s * k; } }
        for x in 0..w { let mut s: f32 = (0..r).map(|y| if y < h { o[y * w + x] } else { 0.0 }).sum(); for y in 0..h { if y + r < h { s += o[(y + r) * w + x]; } if y > r { s -= o[(y - r - 1) * w + x]; } v[y * w + x] = s * k; } }
    }
}

fn svg(data: &[u8], w: u32, h: u32, t: Transform) -> Option<Pixmap> {
    let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default()).ok()?;
    let mut p = Pixmap::new(w, h)?;
    let s = tree.size();
    let k = 768.0 / s.width().max(s.height());
    resvg::render(&tree, t.pre_scale(k, k), &mut p.as_mut());
    Some(p)
}
/// a logo alone, in a square of `px`
pub fn small(l: &Logo, px: u32) -> Option<Pixmap> {
    let data = if l.id == "modos" { MODOS_SMALL } else { l.svg };
    let b = trim(data)?;
    let k = px as f32 / (b[2] - b[0]).max(b[3] - b[1]);
    let (dx, dy) = ((px as f32 - (b[2] - b[0]) * k) / 2.0, (px as f32 - (b[3] - b[1]) * k) / 2.0);
    svg(data, px, px, Transform::from_translate(-b[0], -b[1]).post_scale(k, k).post_translate(dx, dy))
}
/// a logo as large as fits in `high` by `wide`, with no room round it
pub fn trimmed(l: &Logo, high: f32, wide: f32) -> Option<Pixmap> {
    let b = trim(l.svg)?;
    let k = (high / (b[3] - b[1])).min(wide / (b[2] - b[0]));
    let (w, h) = (((b[2] - b[0]) * k).ceil().max(1.0), ((b[3] - b[1]) * k).ceil().max(1.0));
    svg(l.svg, w as u32, h as u32, Transform::from_translate(-b[0], -b[1]).post_scale(k, k))
}
/// a logo without the room round it: where it is in a square of 768
fn trim(data: &[u8]) -> Option<[f32; 4]> {
    let p = svg(data, 768, 768, Transform::identity())?;
    let (mut a, mut b, mut c, mut d) = (768, 768, 0, 0);
    for (i, q) in p.pixels().iter().enumerate() { if q.alpha() > 24 { let (x, y) = (i % 768, i / 768); a = a.min(x); b = b.min(y); c = c.max(x + 1); d = d.max(y + 1); } }
    (c > a && d > b).then_some([a as f32, b as f32, c as f32, d as f32])
}

/// a logo at the size it's shown, and what's made of it
struct Mark { w: f32, h: f32, col: Pixmap, white: Pixmap, color: C3 }
impl Mark {
    fn new(l: &Logo, u: f32, k: f32) -> Option<Mark> {
        let b = trim(l.svg)?;
        let r = (b[2] - b[0]) / (b[3] - b[1]);
        let mut h = match l.id { "modos" => 410.0, "monolith" => 374.0, _ => 350.0 } * k;
        let mut w = h * r;
        if w > 400.0 * k { w = 400.0 * k; h = w / r; }
        let (pw, ph) = ((w * u).round().max(4.0), (h * u).round().max(4.0));
        let col = svg(l.svg, pw as u32, ph as u32, Transform::from_translate(-b[0], -b[1]).post_scale(pw / (b[2] - b[0]), ph / (b[3] - b[1])))?;
        // (as a shape: half see-through parts count for more)
        let white = each(&col, |_, _, _, a| ([1.0; 3], 1.0 - (1.0 - a) * (1.0 - a)));
        Some(Mark { w: pw, h: ph, col, white, color: rgb(l.color) })
    }
    fn mask(&self, c: C3) -> Pixmap { each(&self.white, |_, _, _, a| (c, a)) }
    /// the edges that face one way
    fn edge(&self, dx: f32, dy: f32) -> Pixmap { let w = &self.white; each(w, |x, y, _, a| ([1.0; 3], a * (1.0 - alpha(w, (x - dx).round() as i32, (y - dy).round() as i32)))) }
    /// the light round it, `pad` pixels wide
    fn halo(&self, pad: usize) -> Pixmap {
        // (worked out at a third of the size: it's soft)
        let (w, h) = (self.w as usize / 3 + pad * 2 / 3 + 2, self.h as usize / 3 + pad * 2 / 3 + 2);
        let off = (pad / 3) as i32;
        let mut v = vec![0.0; w * h];
        for y in 0..h { for x in 0..w { v[y * w + x] = alpha(&self.white, (x as i32 - off) * 3 + 1, (y as i32 - off) * 3 + 1); } }
        blur(&mut v, w, h, (pad / 14).max(1));
        let at = |x: f32, y: f32| { let (x0, y0) = ((x as usize).min(w - 2), (y as usize).min(h - 2)); let (a, b) = (cl(x - x0 as f32), cl(y - y0 as f32)); mix(mix(v[y0 * w + x0], v[y0 * w + x0 + 1], a), mix(v[(y0 + 1) * w + x0], v[(y0 + 1) * w + x0 + 1], a), b) };
        paint(self.w + pad as f32 * 2.0, self.h + pad as f32 * 2.0, |x, y| {
            let edge = (x.min(y).min(self.w + pad as f32 * 2.0 - x).min(self.h + pad as f32 * 2.0 - y) / (pad as f32 * 0.5)).min(1.0);
            let a = cl(at(x / 3.0, y / 3.0) * 1.7) * io(edge) * (1.0 - alpha(&self.white, x as i32 - pad as i32, y as i32 - pad as i32));
            (self.color, cl(a + (grain(x, y) - 0.5) / 255.0 * (a > 0.004) as u8 as f32))
        })
    }
    /// upside down, thinner towards the bottom
    fn mirror(p: &Pixmap, k: f32, reach: f32) -> Pixmap {
        let (w, h) = (p.width() as usize, p.height() as usize);
        let mut o = Pixmap::new(w as u32, h as u32).unwrap();
        for y in 0..h { let f = k * cl(1.0 - y as f32 / reach); for x in 0..w { let s = p.pixels()[(h - 1 - y) * w + x]; let m = |v: u8| (v as f32 * f) as u8; o.pixels_mut()[y * w + x] = PremultipliedColorU8::from_rgba(m(s.red()), m(s.green()), m(s.blue()), m(s.alpha())).unwrap_or(PremultipliedColorU8::TRANSPARENT); } }
        o
    }
}

/// a logo in blocks: rows of colours (none: a hole)
fn blocks(l: &Logo, n: usize) -> Vec<Vec<Option<C3>>> {
    let data = if l.id == "modos" { MODOS_SMALL } else { l.svg };
    let (Some(b), Some(p)) = (trim(l.svg), svg(data, 768, 768, Transform::identity())) else { return Vec::new() };
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (cols, rows) = if l.id == "monolith" { if n < 20 { (5, 11) } else { (10, 22) } } else if w >= h { (n, ((n as f32 * h / w).round() as usize).max(3)) } else { (((n as f32 * w / h).round() as usize).max(3), n) };
    let cells: Vec<([f32; 3], f32)> = (0..rows * cols).map(|n| { let (r, c) = (n / cols, n % cols);
        let (x0, y0, x1, y1) = (b[0] + c as f32 * w / cols as f32, b[1] + r as f32 * h / rows as f32, b[0] + (c + 1) as f32 * w / cols as f32, b[1] + (r + 1) as f32 * h / rows as f32);
        let (mut s, mut a, mut k) = ([0.0; 3], 0.0, 0.0);
        for y in y0 as usize..(y1 as usize).min(768) { for x in x0 as usize..(x1 as usize).min(768) {
            let q = p.pixels()[y * 768 + x];
            k += 1.0;
            if l.id == "modos" && q.red() < 128 { continue; }
            s[0] += q.red() as f32; s[1] += q.green() as f32; s[2] += q.blue() as f32; a += q.alpha() as f32;
        } }
        // (few colours: each is a picture of its own)
        (s.map(|v: f32| ((v / a.max(1.0)) * 14.0).round() / 14.0), a / f32::max(k, 1.0))
    }).collect();
    // (one drawn in thin lines fills few squares by half: those it goes through count then)
    let on = |least: f32| cells.iter().filter(|c| c.1 >= least).count();
    let least = [100.0, 72.0, 50.0, 34.0].into_iter().find(|t| on(*t) * 5 >= cells.len()).unwrap_or(34.0);
    cells.chunks(cols).map(|r| r.iter().map(|c| (c.1 >= least).then_some(c.0)).collect()).collect()
}

/// the colours of the light, red to violet
fn spectrum(u: f32) -> C3 {
    const S: [u32; 8] = [0xff263a, 0xff6028, 0xffb234, 0xd6ec54, 0x4ee08c, 0x38baff, 0x5668ff, 0xb04eff];
    let v = cl(u) * 7.0;
    let i = (v as usize).min(6);
    mix3(rgb(S[i]), rgb(S[i + 1]), io(v - i as f32))
}

/// a whole theme: its pictures and what the script has to know
pub struct Kit { pics: Vec<(String, Pixmap)>, know: String, w: u32, h: u32 }
impl Kit {
    fn pic(&mut self, n: &str, p: Pixmap) { self.pics.push((n.into(), p)); }
    fn say(&mut self, n: &str, v: f32) { self.know.push_str(&format!("{n} = {};\n", num(v))); }
}
/// (Plymouth reads no 1e-5, and a minus is a sum there)
fn num(v: f32) -> String { let s = format!("{v:.3}"); s.trim_end_matches('0').trim_end_matches('.').to_string() }

/// the pictures of one design for a screen of `w` x `h`
pub fn make(design: &Design, l: &Logo, w: u32, h: u32, ink: &mut dyn Ink) -> Option<Kit> {
    let (fw, fh) = (w as f32, h as f32);
    let single = design.id == "own" && l.id != "modos";
    // (the console is wide: on a narrow screen everything in it is smaller)
    let u = if design.id == "console" { (fh / 900.0).min(fw / 1380.0) } else { fh / 900.0 };
    let cx = fw / 2.0;
    let mut k = Kit { pics: Vec::new(), know: String::new(), w, h };
    let m = Mark::new(l, u, if design.id == "comets" { 0.74 } else { 1.0 })?;
    let pad = (90.0 * u) as usize;
    k.say("ART_H", fh); k.say("U", u); k.say("ART_W", fw); k.say("LW", m.w); k.say("LH", m.h); k.say("PAD", pad as f32); k.say("RUN", design.run as f32);
    let dot = |c: C3| paint(4.0, 4.0, move |_, _| (c, 1.0));
    k.pic("black", dot([0.0; 3])); k.pic("bone", dot(BONE)); k.pic("tone", dot(m.color));
    if design.id != "console" && !single { k.pic("logo", m.col.clone()); k.pic("halo", m.halo(pad)); }
    // light, thrown on the ground or round a middle: `r` wide
    let pool = |r: f32, squash: f32, c: C3, a: f32| paint(r * 2.0, r * 2.0 * squash, move |x, y| { let d = ((x - r) / r).hypot((y - r * squash) / (r * squash)); let v = a * (1.0 - cl(d)).powf(1.7); lit(c.map(|q| q * v), x, y) });
    match design.id {
        _ if single => own::make(&mut k, l, u, ink)?,
        "rise" => {
            // (not lit yet: a dark glass of it)
            k.pic("dim", each(&m.col, |_, _, c, a| (mix3(c, [0.08, 0.075, 0.08], 0.80), a)));
            k.pic("white", m.white.clone());
            let sh = (m.h / 56.0).ceil();
            k.say("SH", sh); k.say("SN", (m.h / sh).ceil());
            strips(&mut k, "l", &m.col, sh as u32, u32::MAX); strips(&mut k, "w", &m.white, sh as u32, u32::MAX);
            let reach = 185.0 * u;
            k.pic("mdim", Mark::mirror(&each(&m.col, |_, _, c, a| (mix3(c, [0.08, 0.075, 0.08], 0.80), a)), 0.30, reach));
            k.pic("mlogo", Mark::mirror(&m.col, 0.30, reach));
            k.pic("pool", pool(660.0 * u, 0.16, m.color, 0.40));
            k.pic("line", paint(1000.0 * u, (2.0 * u).max(1.0), |x, _| (BONE, 0.35 * (1.0 - (x / (500.0 * u) - 1.0).abs()))));
        }
        "stack" => {
            let g = blocks(l, 15);
            let (rows, cols) = (g.len(), g[0].len());
            let (sx, sy) = (m.w / cols as f32, m.h / rows as f32);
            let mut kinds: Vec<(C3, u8)> = Vec::new();
            let mut n = 0;
            for r in (0..rows).rev() {
                let mut row: Vec<(usize, C3)> = g[r].iter().enumerate().filter_map(|(c, v)| v.map(|v| (c, v))).collect();
                row.sort_by(|a, b| rnd((a.0 + r * 31) as f32).total_cmp(&rnd((b.0 + r * 31) as f32)));
                for (c, v) in row {
                    // (three shades of each colour: a wall, not a flat picture)
                    let key = (v, (rnd(n as f32) * 3.0) as u8);
                    let i = kinds.iter().position(|q| *q == key).unwrap_or_else(|| { kinds.push(key); kinds.len() - 1 });
                    k.know.push_str(&format!("BX[{n}] = {}; BY[{n}] = {}; BK[{n}] = {i};\n", num(c as f32 * sx), num(r as f32 * sy)));
                    n += 1;
                }
            }
            k.say("BN", n as f32); k.say("KN", kinds.len() as f32);
            let gap = (0.8 * u).max(0.5);
            for (i, (c, s)) in kinds.iter().enumerate() {
                let (w, h) = (sx.ceil(), sy.ceil());
                k.pic(&format!("b{i}"), paint(w, h, |x, y| { let e = |v: f32, l: f32| cl(v - gap + 0.5) * cl(l - gap - v + 0.5); (c.map(|q| q * (1.0 - 0.07 * *s as f32)), e(x, sx) * e(y, sy)) }));
            }
            k.pic("ground", paint(m.w + 80.0 * u, (2.0 * u).max(1.0), |_, _| ([0.114, 0.11, 0.106], 1.0)));
        }
        "water" => {
            let hy = 520.0 * u;
            for (n, p) in [("night", 0.0), ("lit", 1.0)] {
                k.pic(n, paint(fw, fh, |x, y| {
                    let c = if y < hy { mix3([0.016, 0.063, 0.059], [mix(10.0, 30.0, p) / 255.0, mix(34.0, 72.0, p) / 255.0, mix(36.0, 72.0, p) / 255.0], y / hy) } else { mix3([mix(8.0, 22.0, p) / 255.0, mix(28.0, 54.0, p) / 255.0, mix(30.0, 56.0, p) / 255.0], [0.012, 0.047, 0.047], (y - hy) / (fh - hy)) };
                    let g = (0.13 + 0.19 * p) * (1.0 - cl((x - cx).hypot(y - hy) / (540.0 * u))).powf(1.5);
                    (dither(mix3(c, m.color, g), x, y), 1.0)
                }));
            }
            bands(&mut k, "lit");
            k.pic("line", paint(fw, (3.0 * u).max(1.0), |x, _| ([1.0, 0.86, 0.76], (1.0 - (x / cx - 1.0).abs()).powf(0.8))));
            let shade = each(&m.col, |x, _, c, a| { let v = x / m.w; (if v < 0.2 { mix3(c, [1.0; 3], 0.06 * (1.0 - v * 5.0)) } else { mix3(c, [0.0; 3], 0.26 * (v - 0.2)) }, a) });
            let sh = (4.0 * u).round().max(2.0);
            k.say("SH", sh); k.say("SN", (m.h * 0.72 / sh).floor());
            strips(&mut k, "m", &Mark::mirror(&shade, 0.46, m.h * 0.72), sh as u32, (m.h * 0.72 / sh).floor() as u32 * sh as u32);
            k.pic("shade", shade);
            // the rings: a round of pictures, one after another without end
            let (rw, rh, n) = (1040.0 * u, 180.0 * u, 18);
            for i in 0..n {
                let f0 = i as f32 / n as f32;
                k.pic(&format!("r{i}"), paint(rw, rh, |x, y| {
                    let d = ((x - rw / 2.0) / u).hypot((y - rh / 2.0) / u / 0.17);
                    let mut a = 0.0f32;
                    for j in 0..6 { let f = (j as f32 + f0) / 6.0; let r = 70.0 + f * 440.0; let w = 2.2 + 5.0 * ((y - rh / 2.0) / u / 15.0).abs().min(1.0); a = a.max(0.42 * (1.0 - f) * cl(f * 6.0) * cl(1.0 - (d - r).abs() / w)); }
                    ([0.80, 0.89, 0.87], a)
                }));
            }
            k.say("RN", n as f32); k.say("RW", rw); k.say("RH", rh);
            // (no taller than its light is)
            let (ft, fb) = ((hy - 400.0 * u).max(0.0).floor(), (hy + 400.0 * u).min(fh));
            k.say("FLY", ft);
            k.pic("flood", paint(64.0, fb - ft, |x, y| { let d = (y + ft - hy).abs() / u; let a = 0.62 * (-(d / 46.0).powi(2)).exp() + 0.42 * (-(d / 190.0).powi(2)).exp() * io((400.0 - d) / 160.0); (mix3([1.0, 0.80, 0.62], [1.0, 0.96, 0.90], cl(1.0 - d / 90.0)), a + (grain(x, y) - 0.5) / 255.0) }));
        }
        "gates" => {
            k.pic("pool", on_ground(&pool(600.0 * u, 1.0, m.color, 0.46), [10, 9, 8]));
        }
        "prism" => {
            let cy = 425.0 * u;
            let (lx, ly) = ((cx - m.w / 2.0).round(), (cy - m.h / 2.0).round());
            // where a beam at half height goes in, and comes out
            let mid = (m.h / 2.0) as i32;
            let row: Vec<i32> = (0..m.w as i32).filter(|x| (-(8.0 * u) as i32..=(8.0 * u) as i32).any(|y| alpha(&m.white, *x, mid + y) > 0.5)).collect();
            let (x0, x1) = (lx + *row.first()? as f32 + 2.0 * u, lx + *row.last()? as f32 - 1.0 * u);
            let (ey, oy) = (cy - 14.0 * u, cy + 2.0 * u);
            let slope = 190.0 / 800.0;
            k.pic("ground", paint(fw, fh, |x, y| { let c = [0.024, 0.024, 0.031]; let g = |gx: f32, gy: f32, r: f32| (1.0 - cl((x - gx).hypot(y - gy) / (r * u))).powi(2); let (a, b) = (g(cx + 450.0 * u, cy + 60.0 * u, 900.0), g(cx - 500.0 * u, cy - 90.0 * u, 700.0)); (dither([c[0] + 0.030 * a + 0.062 * b, c[1] + 0.036 * a + 0.056 * b, c[2] + 0.095 * a + 0.047 * b], x, y), 1.0) }));
            // the beam: a hot core, and air that glows round it
            let (bw, bt) = (x0 + 1.0, ey - slope * x0 - 70.0 * u);
            let bh = (ey + 70.0 * u - bt).min(fh);
            let top = bt.max(ey + 70.0 * u - bh);
            let cosb = 1.0 / (1.0f32 + slope * slope).sqrt();
            k.pic("beam", paint(bw, bh, |x, y| {
                let d = ((y + top) - (ey - slope * (x0 - x))).abs() * cosb / u;
                let v = cl(2.4 - d) + 0.30 * (-(d / 5.0).powi(2)).exp() + 0.13 * (-(d / 14.0).powi(2)).exp() + 0.045 * (-(d / 32.0).powi(2)).exp();
                lit([v, v * 0.965, v * 0.90], x, y)
            }));
            k.say("BEY", top);
            // a swell that runs along it
            k.pic("swell", paint(180.0 * u, 60.0 * u, |x, y| { let (dx, dy) = ((x / u - 90.0) / 80.0, y / u - 30.0 - (x / u - 90.0) * slope); let v = 0.34 * (1.0 - dx * dx).max(0.0).powi(2) * (-(dy / 6.5).powi(2)).exp(); lit([v, v * 0.96, v * 0.9], x, y) }));
            let flare = |r: f32, c: C3, a: f32| paint(r * 2.0, r * 2.0, move |x, y| { let d = (x - r).hypot(y - r) / r; let v = a * ((-(d * 5.5).powi(2)).exp() + 0.42 * (-(d * 2.4).powi(2)).exp()) * io((1.0 - d) * 2.5); lit(c.map(|q| q * v), x, y) });
            k.pic("in", flare(130.0 * u, [1.0, 0.97, 0.92], 0.95)); k.pic("out", flare(150.0 * u, [1.0, 0.94, 0.97], 0.72));
            k.say("FI", 130.0 * u); k.say("FO", 150.0 * u); k.say("IX", x0); k.say("IY", ey); k.say("OUX", x1); k.say("OUY", oy);
            // the glass: asleep, and with light in it
            let (tl, br, soft) = (m.edge(2.6 * u, 2.6 * u), m.edge(-2.6 * u, -2.6 * u), m.edge(12.0 * u, 9.0 * u));
            let glass = |gl: f32| each(&m.white, |x, y, _, a| {
                let (i, j) = (x as i32, y as i32);
                let own = m.col.pixels()[(j * m.w as i32 + i) as usize];
                let (oa, oc) = (own.alpha() as f32 / 255.0, [own.red() as f32 / 255.0, own.green() as f32 / 255.0, own.blue() as f32 / 255.0]);
                let v = (x / m.w * m.w + y / m.h * m.h) / (m.w + m.h);
                let sheen = if v < 0.35 { mix(0.20, 0.05, v / 0.35) } else if v < 0.62 { mix(0.05, 0.03, (v - 0.35) / 0.27) } else { mix(0.03, 0.15, (v - 0.62) / 0.38) };
                let near = |fx: f32, fy: f32, r: f32| (1.0 - cl((x + lx - fx).hypot(y + ly - fy) / r)).powi(2);
                let wake = cl((gl - 0.35) / 0.65);
                let (ni, no) = (0.26 * wake * near(x0, ey, m.h * 0.7), 0.20 * wake * near(x1, oy, m.h * 0.6));
                let mut c = [0.062, 0.060, 0.066];
                for q in 0..3 {
                    c[q] = mix(c[q], oc[q] / oa.max(0.01), 0.30 * gl * oa);
                    c[q] = mix(c[q], 1.0, sheen * gl) + 0.16 * gl * alpha(&soft, i, j) + 0.85 * gl * alpha(&tl, i, j) + 0.42 * gl * alpha(&br, i, j) + ni * [1.0, 0.94, 0.86][q] + no * [0.6, 0.68, 1.0][q];
                }
                (c, a)
            });
            let (dull, bright) = (glass(0.35), glass(1.0));
            k.pic("mdull", Mark::mirror(&dull, 0.22, 150.0 * u)); k.pic("mglass", Mark::mirror(&bright, 0.22, 150.0 * u));
            k.pic("dull", dull); k.pic("glass", bright);
            // inside it the light has begun to split
            let wide = x1 - x0;
            let si = (0.095f32).min((8.0 * u / wide).atan()).tan();
            let tilt = (oy - ey) / wide;
            k.pic("split", each(&m.white, |x, y, _, a| {
                let dx = x + lx - x0;
                if dx < 0.0 || dx > wide { return ([0.0; 3], 0.0); }
                let half = (dx * si).max(1.3 * u);
                let v = (y + ly - ey - dx * tilt) / half;
                if v.abs() > 1.25 { return ([0.0; 3], 0.0); }
                let c = mix3([1.0, 0.97, 0.92], spectrum((v + 1.0) / 2.0), 0.55 * io(dx / wide * 1.3));
                (mix3(c, [1.0; 3], 0.35), a * 0.92 * io((1.25 - v.abs()) * 3.0))
            }));
            // every colour at once, as wide as it ever opens: pressed flatter, it's a fan half shut.
            // Two of them, with the light in other places: one fades over the other and it flows
            let reach = fw - x1;
            let half = 0.345f32;
            let back = (wide * si / half.tan()).max(3.0 * u);
            let up = ((reach + back) * (half * 1.10).tan()).ceil();
            for (n, s) in [("fan1", 0.0f32), ("fan2", 2.6)] {
                k.pic(n, paint(reach, up * 2.0, |x, y| {
                    let (dx, dy) = (x + back, y - up);
                    let v = dy.atan2(dx) / half;
                    let r = dx.hypot(dy) / u;
                    let e = io((1.10 - v.abs()) * 5.0);
                    if e <= 0.0 { return ([0.0; 3], 0.0); }
                    let q = (v + 1.0) / 2.0;
                    let streak = 0.94 + 0.12 * (q * 21.0 + s).sin() + 0.08 * (q * 47.0 - s * 1.7).sin();
                    let far = (0.90 + 0.10 * (r * 0.011 - s * 1.2).sin()) / (1.0 + (r / 780.0).powf(1.5));
                    let hot = (-(r / 60.0)).exp() * 0.8;
                    let mut c = spectrum(q).map(|c| c * e * streak * far);
                    for z in &mut c { *z += hot * e; }
                    lit(c, x, y)
                }));
            }
            k.say("FH", up);
            // the floor has it too
            let fy = ly + m.h + 10.0 * u;
            k.say("GX", lx); k.say("GY", ly); k.say("FLOOR", fy);
            k.pic("mfan", paint(reach, 170.0 * u, |x, y| { let (dx, dy) = (x + back, (fy - y) - oy); let v = dy.atan2(dx) / half; let e = io((1.10 - v.abs()) * 5.0) * (1.0 - y / (170.0 * u)).powi(2) * 0.24 * io(y / (16.0 * u)); let far = 1.0 / (1.0 + (dx / u / 780.0).powf(1.5)); lit(spectrum((v + 1.0) / 2.0).map(|c| c * e * far), x, y) }));
            for (i, s) in [0.12f32, 0.3, 0.45, 0.6, 0.72, 0.88].iter().enumerate() { let c = mix3(spectrum(*s), [1.0; 3], 0.45); k.pic(&format!("d{i}"), paint(7.0 * u, 7.0 * u, |x, y| { let d = (x / u - 3.5).hypot(y / u - 3.5) / 3.5; (c, (1.0 - d).max(0.0).powf(0.8)) })); }
            k.pic("dw", paint(6.0 * u, 6.0 * u, |x, y| { let d = (x / u - 3.0).hypot(y / u - 3.0) / 3.0; ([1.0, 0.96, 0.9], (1.0 - d).max(0.0)) }));
            k.pic("white", m.white.clone());
        }
        "comets" => {
            let far = |x: f32| { let v = (x - cx) / u + 800.0; 668.0 - 34.0 * ((v - 330.0) / 190.0).sin() * 0.9 - 16.0 * (v / 97.0 + 1.0).sin() - v * 0.018 };
            for (n, q) in [("night", 0.0f32), ("dawn", 1.0)] {
                k.pic(n, paint(fw, fh, |x, y| {
                    let v = y / u / 760.0;
                    let a = [7.0 / 255.0, 10.0 / 255.0, 28.0 / 255.0];
                    let b = [mix(20.0, 58.0, q) / 255.0, mix(22.0, 44.0, q) / 255.0, mix(52.0, 92.0, q) / 255.0];
                    let c = [mix(34.0, 236.0, q) / 255.0, mix(32.0, 128.0, q) / 255.0, mix(70.0, 86.0, q) / 255.0];
                    let sky = if v < 0.6 { mix3(a, b, v / 0.6) } else { mix3(b, c, cl((v - 0.6) / 0.4)) };
                    let hill = [mix(16.0, 48.0, q) / 255.0, mix(15.0, 28.0, q) / 255.0, mix(38.0, 58.0, q) / 255.0];
                    (dither(mix3(sky, hill, cl(y - far(x) * u + 0.5)), x, y), 1.0)
                }));
                let p = &mut k.pics.last_mut().unwrap().1;
                let wide = fw / u;
                for s in 0..190 {
                    let s = s as f32;
                    let (sx, sy, r) = (rnd(s) * wide, rnd(s + 300.0) * 600.0, 0.7 + 1.9 * rnd(s + 600.0).powi(3));
                    let a = (0.35 + 0.55 * rnd(s + 9.0)) * (1.0 - 0.6 * q * sy / 620.0);
                    let d = paint((r * 2.0 + 2.0) * u, (r * 2.0 + 2.0) * u, |x, y| ([1.0, 0.98, 0.94], a * cl((r + 0.5) - (x / u - r - 1.0).hypot(y / u - r - 1.0))));
                    lay(p, &d, (sx * u) as i32, (sy * u) as i32, 1.0);
                }
            }
            bands(&mut k, "dawn");
            let near = |x: f32| { let v = (x - cx) / u; 654.0 + 162.0 * io((v.abs() - 40.0) / 700.0) };
            k.pic("hill", paint(fw, fh - 640.0 * u, |x, y| ([0.027, 0.027, 0.059], cl(y + 640.0 * u - near(x) * u + 0.5))));
            let side = m.edge(if l.id == "monolith" { m.w * 0.14 } else { 5.0 * u }, 0.0);
            let shape = |c: f32, s: f32| each(&m.white, |x, y, _, a| { let (i, j) = (x as i32, y as i32); let o = m.col.pixels()[(j * m.w as i32 + i) as usize]; let own = [o.red() as f32 / 255.0, o.green() as f32 / 255.0, o.blue() as f32 / 255.0]; (mix3(mix3([0.027, 0.027, 0.059], own, c), m.color, s * alpha(&side, i, j)), a) });
            k.pic("dark", shape(0.10, 0.45)); k.pic("warm", shape(0.34, 1.0));
            let (cw, ch) = (430.0 * u, 200.0 * u);
            k.pic("comet", paint(cw, ch, |x, y| {
                let (x, y) = (x / u - 6.0, y / u - 194.0);
                let (al, ac) = (x * 0.9126 - y * 0.4088, (x * 0.4088 + y * 0.9126).abs());
                let t = al / 430.0;
                let tail = if t > 0.0 { io((1.0 - t) * 1.1) * (1.0 - t).powi(2) * cl(1.0 - ac / mix(2.6, 0.9, t)) } else { 0.0 };
                let head = (-(x.hypot(y) / 5.0).powi(2)).exp() + 0.25 * (-(x.hypot(y) / 14.0).powi(2)).exp();
                let c = mix3([1.0, 0.96, 0.89], m_warm(), cl(t * 2.4));
                (c, cl(tail + head))
            }));
            k.pic("star", paint(14.0 * u, 14.0 * u, |x, y| { let (x, y) = ((x / u - 7.0).abs(), (y / u - 7.0).abs()); let d = x.hypot(y); ([1.0, 0.98, 0.94], cl(cl(1.6 - d) + 0.5 * cl(1.0 - x * 1.6) * cl(1.0 - y / 7.0) + 0.5 * cl(1.0 - y * 1.6) * cl(1.0 - x / 7.0))) }));
        }
        "console" => {
            let g = blocks(l, 22);
            let (rows, cols) = (g.len(), g[0].len());
            let c = ((250.0 / cols as f32).min(330.0 / rows as f32) * u).max(1.0);
            let mut kinds: Vec<C3> = Vec::new();
            let mut n = 0;
            for (r, row) in g.iter().enumerate() { for (x, v) in row.iter().enumerate() { if let Some(v) = v {
                let i = kinds.iter().position(|q| q == v).unwrap_or_else(|| { kinds.push(*v); kinds.len() - 1 });
                k.know.push_str(&format!("BX[{n}] = {}; BY[{n}] = {}; BK[{n}] = {i};\n", num(x as f32 * c), num(r as f32 * c)));
                n += 1;
            } } }
            k.say("BN", n as f32); k.say("KN", kinds.len() as f32); k.say("GW", cols as f32 * c); k.say("GH", rows as f32 * c);
            let cell = |col: C3| { let g = (1.6 * u).max(0.6); paint(c.ceil(), c.ceil(), move |x, y| (col, cl(c - g - x + 0.5) * cl(c - g - y + 0.5))) };
            k.pic("cover", dot([0.039, 0.039, 0.039]));
            k.pic("off", cell([0.142, 0.138, 0.133]));
            for (i, q) in kinds.iter().enumerate() { let p = cell(*q); k.pic(&format!("b{i}"), p); }
            k.pic("logo", m.col.clone());
            let nm = if l.id == "modos" { l.name.to_string() } else { l.name.to_lowercase() };
            word(&mut k, ink, "name", &nm, 26.0 * u, rgb(0x6b665e), true);
            letters(&mut k, ink, "cm", 25.0 * u, true);
        }
        _ => {
            let ice = rgb(0xa9d4ff);
            k.pic("pool", on_ground(&pool(640.0 * u, 1.0, ice, 0.168), [8, 9, 11]));
            let s = 64.0 * u;
            k.say("HS", s);
            // (a corner of a cube, seen from above: three lines from one point)
            let (tw, th) = (s * 1.7321 + 4.0 * u, s * 1.5 + 4.0 * u);
            k.say("TW", tw.round()); k.say("TH", th.round());
            k.pic("tri", paint(tw, th, |x, y| {
                let (x, y) = (x - tw / 2.0, y - s - 2.0 * u);
                let near = [(0.0f32, -1.0f32), (0.866, 0.5), (-0.866, 0.5)].iter().map(|(a, b)| { let t = (x * a + y * b).clamp(0.0, s); (x - a * t).hypot(y - b * t) }).fold(f32::MAX, f32::min);
                (ice, cl(1.1 - near / u.max(0.5)))
            }));
            // where the cube comes apart (its picture's own measure: 1226 across, from 155, 154)
            let b = trim(l.svg)?;
            let q = m.w / (1226.0 * (b[2] - b[0]) / 768.0);
            let (ox, oy) = (155.0 + b[0] / 768.0 * 1226.0, 154.0 + b[1] / 768.0 * 1226.0);
            let core = [(462.0, 588.0), (640.0, 480.0), (768.0, 402.0), (896.0, 480.0), (1074.0, 588.0), (1074.0, 946.0), (896.0, 1048.0), (768.0, 1124.0), (640.0, 1048.0), (462.0, 946.0)].to_vec();
            let c1 = vec![(505.0, 276.0), (394.0, 342.0), (394.0, 372.0), (414.0, 378.0), (528.0, 440.0), (526.0, 552.0), (545.0, 552.0), (640.0, 496.0), (640.0, 362.0)];
            let c2 = vec![(229.0, 600.0), (252.0, 600.0), (376.0, 684.0), (452.0, 644.0), (466.0, 652.0), (466.0, 758.0), (376.0, 804.0), (222.0, 728.0)];
            let c3 = vec![(620.0, 1028.0), (722.0, 1086.0), (720.0, 1106.0), (626.0, 1152.0), (624.0, 1296.0), (604.0, 1312.0), (498.0, 1252.0), (498.0, 1112.0), (522.0, 1080.0)];
            type Poly = Vec<(f32, f32)>;
            let flip = |p: &Poly| -> Poly { p.iter().map(|(a, b)| (1536.0 - a, *b)).collect() };
            let clamps: [Poly; 6] = [c1.clone(), flip(&c1), flip(&c2), flip(&c3), c3, c2];
            let inside = |p: &Poly, x: f32, y: f32| { let mut y1 = false; let mut j = p.len() - 1; for i in 0..p.len() { if (p[i].1 > y) != (p[j].1 > y) && x < (p[j].0 - p[i].0) * (y - p[i].1) / (p[j].1 - p[i].1) + p[i].0 { y1 = !y1; } j = i; } y1 };
            // (each piece cut to what's in it: 13 pictures the size of the whole cube would be read at every start)
            let cut = |k: &mut Kit, n: &str, f: &dyn Fn(f32, f32) -> bool| {
                let p = each(&m.col, |x, y, c, a| (c, if f((x + 0.5) / q + ox, (y + 0.5) / q + oy) { a } else { 0.0 }));
                let (mut a, mut b, mut c, mut d) = (p.width(), p.height(), 0, 0);
                for (i, v) in p.pixels().iter().enumerate() { if v.alpha() > 0 { let (x, y) = (i as u32 % p.width(), i as u32 / p.width()); a = a.min(x); b = b.min(y); c = c.max(x + 1); d = d.max(y + 1); } }
                if c <= a || d <= b { return; }
                let at = |ax: &str| match n.as_bytes().last() { Some(d) if d.is_ascii_digit() => format!("{}{ax}[{}]", n[..3].to_uppercase(), *d as char), _ => format!("{ax}{n}") };
                k.say(&at("X"), a as f32); k.say(&at("Y"), b as f32);
                let mut o = Pixmap::new(c - a, d - b).unwrap();
                lay(&mut o, &p, -(a as i32), -(b as i32), 1.0);
                k.pic(n, o);
            };
            cut(&mut k, "core", &|x, y| inside(&core, x, y));
            for i in 0..6 {
                cut(&mut k, &format!("clamp{i}"), &|x, y| inside(&clamps[i], x, y) && !inside(&core, x, y));
                cut(&mut k, &format!("corner{i}"), &|x, y| { let a = (767.0 - y).atan2(x - 768.0).to_degrees(); let w = [90.0, 30.0, -30.0, -90.0, -150.0, 150.0][i]; let d = ((a - w + 540.0).rem_euclid(360.0) - 180.0).abs(); d <= 30.0 && !inside(&core, x, y) && !clamps.iter().any(|c| inside(c, x, y)) });
                let (sx, sy) = clamps[i].iter().fold(((f32::MAX, f32::MIN), (f32::MAX, f32::MIN)), |(a, b), p| ((a.0.min(p.0), a.1.max(p.0)), (b.0.min(p.1), b.1.max(p.1))));
                k.know.push_str(&format!("CX2[{i}] = {}; CY2[{i}] = {};\n", num(((sx.0 + sx.1) / 2.0 - ox) * q), num(((sy.0 + sy.1) / 2.0 - oy) * q)));
            }
            // a clamp shuts: a flash, and sparks that fly off
            let r = 150.0 * u;
            k.say("SR", r); k.say("SN", 7.0);
            for i in 0..7 {
                let z = (i as f32 + 0.6) / 7.6;
                k.pic(&format!("s{i}"), paint(r * 2.0, r * 2.0, |x, y| {
                    let (x, y) = ((x - r) / u, (y - r) / u);
                    let d = x.hypot(y);
                    let g = 0.80 * (1.0 - z).powi(2) * ((-(d / 26.0).powi(2)).exp() + 0.3 * (-(d / 62.0).powi(2)).exp());
                    let mut s = 0.0f32;
                    for j in 0..9 { let a = j as f32 * 0.698 + rnd(j as f32) * 0.5; let l = (24.0 + 118.0 * (1.0 - (1.0 - z).powi(3)) * (0.55 + 0.45 * rnd(j as f32 + 5.0))).min(136.0); let (c, n) = (a.cos(), a.sin()); let al = x * c + y * n; if al > l - 16.0 * (1.0 - z) - 2.0 && al < l { s = s.max(cl(1.5 - (y * c - x * n).abs()) * (1.0 - z).powf(1.2)); } }
                    lit([0.76 * g + 0.88 * s, 0.88 * g + 0.95 * s, g + s], x, y)
                }));
            }
            k.pic("white", m.white.clone());
        }
    }
    // a disk's password, a message
    let paper = if design.id == "comets" { rgb(0xe7e2f0) } else if design.id == "water" { rgb(0xd5e4e1) } else { BONE };
    k.pic("box", paint(340.0 * u, 56.0 * u, |x, y| {
        let (w, h, r) = (340.0, 56.0, 10.0);
        let (qx, qy) = (((x / u - w / 2.0).abs() - w / 2.0 + r).max(0.0), ((y / u - h / 2.0).abs() - h / 2.0 + r).max(0.0));
        let d = qx.hypot(qy) - r;
        let inn = cl(0.5 - d * u);
        let line = inn * cl(1.0 + (d + 1.8) * u);
        (mix3(mix3(NIGHT, paper, 0.18), paper, 0.7 * line), inn * mix(0.86, 1.0, line))
    }));
    k.pic("dot", paint(14.0 * u, 14.0 * u, |x, y| (paper, cl((5.8 - (x / u - 7.0).hypot(y / u - 7.0)) * u + 0.5))));
    k.pic("caret", paint((3.0 * u).max(1.0), 26.0 * u, |_, _| (m.color, 1.0)));
    let label = crate::i18n::tr("Disk password").to_string();
    word(&mut k, ink, "label", &label, 26.0 * u, paper, false);
    let lw = k.pics.last().map_or(0.0, |p| p.1.width() as f32);
    k.say("LABELW", lw);
    letters(&mut k, ink, "ct", 18.0 * u, false);
    Some(k)
}
fn m_warm() -> C3 { rgb(0xffbe8c) }

/// a word as a picture
fn word(k: &mut Kit, ink: &mut dyn Ink, n: &str, s: &str, size: f32, c: C3, mono: bool) {
    let w = ink.width(s, size, mono).ceil() + 4.0;
    let mut p = Pixmap::new((w as u32).max(1), ((size * 1.6) as u32).max(1)).unwrap();
    ink.text(&mut p.as_mut(), s, 2.0, size * 0.8, size, Color::from_rgba(c[0], c[1], c[2], 1.0).unwrap(), mono);
    k.pic(n, p);
}
/// what can be written in there: every plain letter, a picture each
fn letters(k: &mut Kit, ink: &mut dyn Ink, n: &str, size: f32, mono: bool) {
    let all: Vec<char> = (33u8..127).map(char::from).filter(|c| !matches!(c, '"' | '\\')).collect();
    let h = (size * 1.5).ceil();
    for (i, c) in all.iter().enumerate() {
        let c = c.to_string();
        let w = ink.width(&c, size, mono);
        let mut p = Pixmap::new(w.ceil() as u32 + 2, (h as u32).max(1)).unwrap();
        ink.text(&mut p.as_mut(), &c, 1.0, h / 2.0, size, Color::from_rgba(BONE[0], BONE[1], BONE[2], 1.0).unwrap(), mono);
        k.pic(&format!("{n}{i}"), p);
        k.know.push_str(&format!("F{0}X[\"{c}\"] = {1}; F{0}A[\"{c}\"] = {2};\n", n.to_uppercase(), i + 1, num(w)));
    }
    let n = n.to_uppercase();
    k.know.push_str(&format!("F{n}N = {};\n", all.len()));
    k.say(&format!("F{n}H"), h);
    k.say(&format!("F{n}S"), ink.width("n", size, mono) * if mono { 1.0 } else { 0.5 });
}
/// a picture in strips from the top down, a file each: `n0`, `n1`…
fn strips(k: &mut Kit, n: &str, p: &Pixmap, each: u32, upto: u32) {
    for (i, y) in (0..upto.min(p.height())).step_by(each as usize).enumerate() { let mut o = Pixmap::new(p.width(), each.min(p.height() - y)).unwrap(); lay(&mut o, p, 0, -(y as i32), 1.0); k.pic(&format!("{n}{i}"), o); }
}
/// a big one with nothing see-through in it: `Load` in common.script
fn solid(p: &Pixmap) -> bool { p.width() * p.height() >= 20_000 && p.pixels().iter().all(|q| q.alpha() == 255) }
fn file_of(n: &str, p: &Pixmap) -> String { format!("{n}.{}", if solid(p) { "bmp" } else { "png" }) }
/// a light laid on the one colour that's behind it: nothing see-through is left in it
fn on_ground(p: &Pixmap, c: [u8; 3]) -> Pixmap {
    let mut o = Pixmap::new(p.width(), p.height()).unwrap();
    o.fill(Color::from_rgba8(c[0], c[1], c[2], 255));
    lay(&mut o, p, 0, 0, 1.0);
    o
}
/// the last picture, as big as the screen, cut across in eight: `Bands`
fn bands(k: &mut Kit, n: &str) {
    let Some((_, p)) = k.pics.pop() else { return };
    let each = p.height().div_ceil(8);
    for i in 0..8 { let y = (i * each).min(p.height() - 1); let mut o = Pixmap::new(p.width(), each.min(p.height() - y)).unwrap(); lay(&mut o, &p, 0, -(y as i32), 1.0); k.pic(&format!("{n}{i}"), o); }
}
/// 24 bits a point, from the bottom up: the one kind of .bmp Plymouth reads
fn bmp_of(p: &Pixmap) -> Vec<u8> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let row = (w * 3).div_ceil(4) * 4;
    let mut o = Vec::with_capacity(54 + row * h);
    o.extend(b"BM"); o.extend(((54 + row * h) as u32).to_le_bytes()); o.extend([0; 4]); o.extend(54u32.to_le_bytes());
    o.extend(40u32.to_le_bytes()); o.extend((w as u32).to_le_bytes()); o.extend((h as u32).to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(24u16.to_le_bytes());
    o.extend(0u32.to_le_bytes()); o.extend(((row * h) as u32).to_le_bytes()); o.extend([0; 16]);
    for y in (0..h).rev() {
        for q in &p.pixels()[y * w..(y + 1) * w] { o.extend([q.blue(), q.green(), q.red()]); }
        o.resize(o.len() + row - w * 3, 0);
    }
    o
}
fn png_of(p: &Pixmap) -> Option<Vec<u8>> { p.encode_png().ok() }

/// how the pictures are made: counted up when they change, so the one in place is known to be older
pub const VERSION: u32 = 3;
/// what the script says it is: Settings reads it back to know what's in place
pub fn first_line(d: &Design, l: &Logo, w: u32, h: u32) -> String { format!("# monolith-boot {} {} {w}x{h} {VERSION}", d.id, l.id) }
/// the whole script of a theme
fn script(d: &Design, l: &Logo, k: &Kit) -> String { { let own = if d.id == "own" { own::script(l) } else { d.script.to_string() }; format!("{}\n# Made by Monolith (Settings, Boot animation). Made anew when you change it there.\n{}SOLID[\"-\"] = 0;\n{}\n{COMMON}\n{own}\nstart();\n", first_line(d, l, k.w, k.h), k.know, k.pics.iter().filter(|(_, p)| solid(p)).map(|(n, _)| format!("SOLID[\"{n}\"] = 1;\n")).collect::<String>()) } }

/// a theme's folder, ready for Plymouth
pub fn write(dir: &std::path::Path, d: &Design, l: &Logo, w: u32, h: u32, ink: &mut dyn Ink) -> Result<u64, String> {
    let k = make(d, l, w, h, ink).ok_or("the logo couldn't be drawn")?;
    let e = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(e)?;
    // (what an earlier design left there)
    for f in std::fs::read_dir(dir).map_err(e)?.flatten() { if f.path().extension().is_some_and(|x| x == "png" || x == "bmp" || x == "script") { std::fs::remove_file(f.path()).map_err(e)?; } }
    let mut size = 0;
    for (n, p) in &k.pics { let b = if solid(p) { bmp_of(p) } else { png_of(p).ok_or("a picture couldn't be made")? }; size += b.len() as u64; std::fs::write(dir.join(file_of(n, p)), b).map_err(e)?; }
    std::fs::write(dir.join("monolith.script"), script(d, l, &k)).map_err(e)?;
    std::fs::write(dir.join("monolith.plymouth"), format!("[Plymouth Theme]\nName=Monolith\nDescription={} with the {} logo\nModuleName=script\n\n[script]\nImageDir=/usr/share/plymouth/themes/monolith\nScriptFile=/usr/share/plymouth/themes/monolith/monolith.script\n", d.name, l.name)).map_err(e)?;
    Ok(size)
}

/// a theme running here, not at a start
pub struct Show { pub play: Play, out: Pixmap, t: f64 }
impl Show {
    pub fn new(d: &Design, l: &Logo, w: u32, h: u32, mode: &str, ink: &mut dyn Ink) -> Result<Show, String> {
        let k = make(d, l, w, h, ink).ok_or("the logo couldn't be drawn")?;
        let src = script(d, l, &k);
        let pics: HashMap<String, Rc<Pixmap>> = k.pics.into_iter().map(|(n, p)| (file_of(&n, &p), Rc::new(p))).collect();
        Ok(Show { play: Play::new(&src, w, h, mode, Box::new(move |n| pics.get(n).cloned()))?, out: Pixmap::new(w, h).ok_or("no picture")?, t: 0.0 })
    }
    /// a fiftieth of a second on; `goal`: how far the start is, as Plymouth guesses it
    pub fn step(&mut self, goal: f64) -> Result<(), String> { self.t += 0.02; self.play.tell("SetBootProgressFunction", &[V::Num(self.t), V::Num(goal)])?; self.play.tell("SetRefreshFunction", &[]) }
    pub fn picture(&mut self) -> &Pixmap { self.play.draw(&mut self.out); &self.out }
}

impl Ink for crate::draw::Painter {
    fn width(&mut self, s: &str, px: f32, mono: bool) -> f32 { let k = if mono { self.mono_k().0 } else { 5 }; self.width_k(s, px, k) }
    fn text(&mut self, pm: &mut PixmapMut, s: &str, x: f32, mid: f32, px: f32, col: Color, mono: bool) { let k = if mono { self.mono_k().0 } else { 5 }; self.text_k(pm, s, x, mid, px, col, k); }
}

/// how much bigger Plymouth draws everything on a screen: 1, or 2 on one with very fine pixels
/// (its own sum, ply-utils.c)
pub fn plymouth_scale(w: u32, h: u32, mm: (u32, u32)) -> u32 {
    if mm.0 == 0 || mm.1 == 0 || matches!(mm, (160, 90) | (160, 100) | (16, 9) | (16, 10)) { return 1; }
    let inches = (mm.0 as f32).hypot(mm.1 as f32) / 25.4;
    let dpi = (w as f32).hypot(h as f32) / inches;
    if dpi / if inches >= 20.0 { 110.0 } else { 135.0 } > 1.625 { 2 } else { 1 }
}

/// `monolith-bar boot-art write DIR DESIGN LOGO WxH`: a theme's folder made.
/// `boot-art film DIR DESIGN LOGO WxH MODE GOAL SECOND…`: pictures of it running (GOAL: how long the start takes)
pub fn main(a: &[String]) -> i32 {
    let s = |i: usize| a.get(i).map_or("", String::as_str);
    let Some((w, h)) = s(4).split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).filter(|(w, h): &(u32, u32)| (320..=8192).contains(w) && (200..=8192).contains(h)) else { eprintln!("boot-art write DIR DESIGN LOGO WxH"); return 2 };
    let dir = std::path::PathBuf::from(s(1));
    let mut ink = crate::draw::Painter::new();
    let (d, l) = (design(s(2)), logo_of(s(3)));
    let go = || -> Result<(), String> {
        match s(0) {
            "write" => { let n = write(&dir, d, l, w, h, &mut ink)?; println!("{} {} {n}", d.id, l.id); }
            "film" => {
                let took: f64 = s(6).parse().unwrap_or(3.0);
                let mut sh = Show::new(d, l, w, h, if s(5) == "password" || s(5) == "question" { "boot" } else { s(5) }, &mut ink)?;
                let (mut t, mut worst, mut all) = (0.0, 0.0f64, 0.0);
                for (i, at) in a[7..].iter().enumerate() {
                    let at: f64 = at.parse().unwrap_or(0.0);
                    while t < at {
                        t += 0.02;
                        let n = (t * 50.0).round() as u32;
                        if s(5) == "password" && n >= 50 && n % 12 == 0 { sh.play.tell("SetDisplayPasswordFunction", &[V::Str("Please enter passphrase for disk root:".into()), V::Num(((n - 50) / 12).min(9) as f64)])?; }
                        if s(5) == "question" && n == 60 { sh.play.tell("SetDisplayQuestionFunction", &[V::Str("Which one?".into()), V::Str("the first".into())])?; }
                        if s(5) == "boot" && n % 9 == 0 { sh.play.tell("SetUpdateStatusFunction", &[V::Str(["systemd-journald.service", "dev-sda2.swap", "boot-efi.mount", "NetworkManager.service", "bluetooth.service", "sddm.service"][(n / 9 % 6) as usize].into())])?; }
                        let c = std::time::Instant::now();
                        sh.step((t / took).min(1.0))?;
                        let ms = c.elapsed().as_secs_f64() * 1000.0;
                        worst = worst.max(ms); all += ms;
                    }
                    std::fs::write(dir.join(format!("{}-{}-{i}.png", d.id, s(5))), png_of(sh.picture()).ok_or("no picture")?).map_err(|e| e.to_string())?;
                }
                println!("{} {} {}: {:.1} ms a step, {worst:.0} at most; {}", d.id, l.id, s(5), all / (t * 50.0).max(1.0), if sh.play.wrong.is_empty() { "nothing wrong".into() } else { format!("{:?}", sh.play.wrong) });
            }
            _ => return Err("write or film".into()),
        }
        Ok(())
    };
    match { let mut go = go; go() } { Ok(()) => 0, Err(e) => { eprintln!("{e}"); 1 } }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// letters of nothing but their room: the tests need no font
    struct NoInk;
    impl Ink for NoInk { fn width(&mut self, s: &str, px: f32, _: bool) -> f32 { s.chars().count() as f32 * px * 0.6 } fn text(&mut self, _: &mut PixmapMut, _: &str, _: f32, _: f32, _: f32, _: Color, _: bool) {} }

    #[test]
    fn every_design_runs_a_start_a_shutdown_and_a_password() {
        for d in DESIGNS {
            for mode in ["boot", "shutdown", "updates"] {
                let mut s = Show::new(d, logo("gentoo"), 480, 270, mode, &mut NoInk).unwrap_or_else(|e| panic!("{} {mode}: {e}", d.id));
                for i in 0..260 {
                    if i == 60 { s.play.tell("SetDisplayPasswordFunction", &[V::Str("Which disk?".into()), V::Num(3.0)]).unwrap(); }
                    if i == 80 { s.play.tell("SetDisplayNormalFunction", &[]).unwrap(); s.play.tell("SetDisplayMessageFunction", &[V::Str("checking the disk (1 of 2)".into())]).unwrap(); }
                    if i == 90 { s.play.tell("SetHideMessageFunction", &[V::Str("checking the disk (1 of 2)".into())]).unwrap(); s.play.tell("SetUpdateStatusFunction", &[V::Str("sound.service".into())]).unwrap(); }
                    if mode == "updates" { s.play.tell("SetSystemUpdateFunction", &[V::Num(i as f64 / 2.0)]).unwrap(); }
                    s.step(i as f64 / 160.0).unwrap_or_else(|e| panic!("{} {mode} {i}: {e}", d.id));
                }
                assert!(s.play.wrong.is_empty(), "{} {mode}: {:?}", d.id, s.play.wrong);
                if mode == "shutdown" { assert!(s.play.value("P") < 0.01, "{}", d.id); } else { assert_eq!(s.play.value("E"), 1.0, "{} {mode} came to its end", d.id); }
                let lit = s.picture().pixels().iter().map(|p| p.red().max(p.green()).max(p.blue()) as u32).sum::<u32>() / (480 * 270);
                if mode == "shutdown" { assert!(lit < 25, "{} goes dark: {lit}", d.id); } else { assert!(lit > 4, "{} {mode} shows something: {lit}", d.id); }
            }
        }
    }
    /// whole after its own seconds, whatever Plymouth makes of the start and however few pictures a
    /// computer manages. (It waited for the start to be nearly done: a quick one cut it off)
    #[test]
    fn it_plays_to_its_end_in_its_own_time() {
        for d in DESIGNS {
            for each in [0.02, 0.11] {
                let mut s = Show::new(d, logo("gentoo"), 480, 270, "boot", &mut NoInk).unwrap();
                let (mut t, mut done) = (0.0, 0.0);
                while t < 6.0 && done == 0.0 {
                    // (a driver holds everything up for a second: the film waits, it doesn't jump)
                    if t > 1.0 && t < 1.0 + each { t += 1.0; }
                    t += each;
                    s.play.tell("SetBootProgressFunction", &[V::Num(t), V::Num(0.05)]).unwrap(); s.play.tell("SetRefreshFunction", &[]).unwrap();
                    if s.play.value("E") >= 1.0 { done = t; }
                }
                assert!((d.run + 1.5..d.run + 2.6).contains(&done), "{} at {each}: {done}", d.id);
            }
        }
    }
    /// what nothing shows through is a .bmp: Plymouth lays those down as they are
    #[test]
    fn whole_pictures_are_laid_down_whole() {
        let mut p = Pixmap::new(201, 150).unwrap();
        p.fill(Color::from_rgba8(10, 20, 30, 255));
        assert!(solid(&p));
        let b = bmp_of(&p);
        assert_eq!((b.len(), &b[..2], &b[54..57], b[28]), (54 + 604 * 150, &b"BM"[..], &[30u8, 20, 10][..], 24));
        p.pixels_mut()[7] = PremultipliedColorU8::TRANSPARENT;
        assert!(!solid(&p));
        for (d, l, n) in [("own", "gentoo", "o_sky0"), ("own", "zorin", "o_ray0"), ("water", "gentoo", "lit3"), ("gates", "gentoo", "pool"), ("own", "alpinelinux", "o_ra1")] {
            let k = make(design(d), logo(l), 960, 540, &mut NoInk).unwrap();
            assert!(solid(&k.pics.iter().find(|p| p.0 == n).unwrap_or_else(|| panic!("{d} {n}")).1), "{d} {n}");
            assert!(script(design(d), logo(l), &k).contains(&format!("SOLID[\"{n}\"] = 1;")), "{d} {n}");
        }
    }
    // (each logo's own: 31 more, in three tests so that they can run beside each other)
    fn own_runs(mode: &str) {
        for l in LOGOS {
            let mut s = Show::new(design("own"), l, 480, 270, mode, &mut NoInk).unwrap_or_else(|e| panic!("{} {mode}: {e}", l.id));
            let mut lit = 0;
            for i in 0..260 {
                if i == 60 { s.play.tell("SetDisplayPasswordFunction", &[V::Str("Which disk?".into()), V::Num(3.0)]).unwrap(); }
                if i == 75 { s.play.tell("SetDisplayNormalFunction", &[]).unwrap(); }
                if i == 200 && mode == "boot" { (s.play.w, s.play.h) = (360, 200); }
                s.step(i as f64 / 160.0).unwrap_or_else(|e| panic!("{} {mode} {i}: {e}", l.id));
                let early = if mode == "shutdown" { 5 } else { 40 };
                if i == early || i == 259 { lit = s.picture().pixels().iter().map(|p| p.red().max(p.green()).max(p.blue()) as u32).max().unwrap_or(0); }
                if i == early { assert!(lit > 40, "{} {mode} shows something: {lit}", l.id); }
            }
            assert!(s.play.wrong.is_empty(), "{} {mode}: {:?}", l.id, s.play.wrong);
            if mode == "shutdown" { assert!(lit < 8, "{} goes dark: {lit}", l.id); } else { assert_eq!(s.play.value("E"), 1.0, "{} {mode} came to its end", l.id); assert!(lit > 100, "{} {mode}: {lit}", l.id); }
        }
    }
    #[test]
    fn every_logos_own_runs_a_start() { own_runs("boot"); }
    #[test]
    fn every_logos_own_runs_a_shutdown() { own_runs("shutdown"); }
    #[test]
    fn every_logos_own_runs_an_update() { own_runs("updates"); }
    #[test]
    fn a_password_holds_the_start_and_a_smaller_screen_works() {
        for d in DESIGNS {
            let mut s = Show::new(d, logo("arch"), 480, 270, "boot", &mut NoInk).unwrap();
            for i in 0..40 { s.step(i as f64 / 400.0).unwrap(); }
            s.play.tell("SetDisplayPasswordFunction", &[V::Str("".into()), V::Num(0.0)]).unwrap();
            let p = s.play.value("P");
            for _ in 0..60 { s.step(1.0).unwrap(); }
            assert_eq!(s.play.value("P"), p, "{}", d.id);
            s.play.tell("SetDisplayNormalFunction", &[]).unwrap();
            // the graphics driver takes over with another resolution
            (s.play.w, s.play.h) = (360, 200);
            for _ in 0..200 { s.step(1.0).unwrap(); }
            assert_eq!(s.play.value("E"), 1.0, "{}", d.id);
            assert!(s.play.wrong.is_empty(), "{}: {:?}", d.id, s.play.wrong);
        }
    }
    /// Plymouth shows ONE picture on all screens, each its middle (seen on a real start with a
    /// 2560x1440 and a 1920x1080 screen: Console lost its logo's left and its times' right on the
    /// smaller one). Console is made for the smallest and stays that size; the others fill the biggest
    #[test]
    fn with_two_screens_console_is_whole_on_the_smaller_one() {
        let two = |id: &str| {
            let mut s = Show::new(design(id), logo("gentoo"), 960, 540, "boot", &mut NoInk).unwrap();
            s.play.also = vec![(1280, 720)];
            for i in 0..120 {
                if i == 20 { s.play.tell("SetUpdateStatusFunction", &[V::Str("systemd-userdb-load-credentials.service".into())]).unwrap(); }
                if i == 60 { s.play.tell("SetDisplayPasswordFunction", &[V::Str("Please enter passphrase for disk root:".into()), V::Num(5.0)]).unwrap(); }
                s.step(i as f64 / 200.0).unwrap();
            }
            assert!(s.play.wrong.is_empty(), "{id}: {:?}", s.play.wrong);
            s
        };
        let s = two("console");
        assert_eq!((s.play.value("W"), s.play.value("H"), s.play.value("K"), s.play.value("OX"), s.play.value("OY")), (1280.0, 720.0, 1.0, 160.0, 90.0));
        let (mut seen, mut out) = (0, Vec::new());
        for p in &s.play.sprites {
            let Some(i) = p.img.as_ref().filter(|_| p.op > 0.0 && p.held()) else { continue };
            seen += 1;
            if !(p.x >= 160.0 && p.y >= 90.0 && p.x + i.width() as f64 <= 1120.0 && p.y + i.height() as f64 <= 630.0) { out.push(format!("{:.0},{:.0} {}x{} z{} op{:.2}", p.x, p.y, i.width(), i.height(), p.z, p.op)); }
        }
        assert!(out.is_empty(), "outside the smaller screen: {} of {seen}: {:?}", out.len(), &out[..out.len().min(6)]);
        assert!(seen > 40, "{seen}");
        // one screen: as it always was
        let one = Show::new(design("console"), logo("gentoo"), 960, 540, "boot", &mut NoInk).unwrap();
        assert_eq!((one.play.value("K"), one.play.value("OX"), one.play.value("OY")), (1.0, 0.0, 0.0));
        let s = two("prism");
        assert!((s.play.value("K") - 4.0 / 3.0).abs() < 0.001, "{}", s.play.value("K"));
    }
    /// after the start no letter is read from the disk any more: by then the folder is the real
    /// disk's, which may hold another animation (seen in a test computer: b, g, i, j and w missing)
    #[test]
    fn every_letter_is_loaded_at_the_start() {
        for id in ["console", "prism", "own"] {
            let (d, l) = (design(id), logo("gentoo"));
            let k = make(d, l, 480, 270, &mut NoInk).unwrap();
            let src = script(d, l, &k);
            let pics: HashMap<String, Rc<Pixmap>> = k.pics.into_iter().map(|(n, p)| (file_of(&n, &p), Rc::new(p))).collect();
            let asked = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
            let a = asked.clone();
            let mut play = Play::new(&src, 480, 270, "boot", Box::new(move |n| { a.borrow_mut().push(n.to_string()); pics.get(n).cloned() })).unwrap();
            let at_start = asked.borrow().len();
            let all = [play.value("FCMN"), play.value("FCTN")].iter().filter(|n| !n.is_nan()).sum::<f64>() as usize;
            assert!(all >= 92, "{id}: {all}");
            assert_eq!(asked.borrow().iter().filter(|n| n.starts_with("cm") || n.starts_with("ct")).count(), all, "{id}");
            let mut t = 0.0;
            for i in 0..200 {
                if i == 10 { play.tell("SetUpdateStatusFunction", &[V::Str("The quick brown fox jumps over the lazy dog 0123456789 @ {}".into())]).unwrap(); }
                if i == 30 { play.tell("SetDisplayQuestionFunction", &[V::Str("Which one, Wj?".into()), V::Str("big Zq".into())]).unwrap(); }
                if i == 50 { play.tell("SetDisplayNormalFunction", &[]).unwrap(); play.tell("SetDisplayMessageFunction", &[V::Str("Xylophone & jazz: 42%".into())]).unwrap(); }
                t += 0.02;
                play.tell("SetBootProgressFunction", &[V::Num(t), V::Num(i as f64 / 180.0)]).unwrap();
                play.tell("SetRefreshFunction", &[]).unwrap();
            }
            let late: Vec<String> = asked.borrow()[at_start..].iter().filter(|n| n.starts_with("cm") || n.starts_with("ct")).cloned().collect();
            assert!(late.is_empty(), "{id}: letters read late: {late:?}");
            assert!(play.wrong.is_empty(), "{id}: {:?}", play.wrong);
        }
    }
    #[test]
    fn every_logo_can_be_drawn_and_cut_into_blocks() {
        for l in LOGOS {
            let m = Mark::new(l, 0.4, 1.0).unwrap_or_else(|| panic!("{}", l.id));
            assert!(m.w > 20.0 && m.h > 20.0, "{}", l.id);
            for n in [15, 22] { let b = blocks(l, n); if std::env::var_os("MONO_BLOCKS").is_some() { eprintln!("{} {n}", l.id); for r in &b { eprintln!("  {}", r.iter().map(|c| if c.is_some() { "██" } else { "  " }).collect::<String>()); } } let on = b.iter().flatten().flatten().count(); assert!(on > 20 && on < 500, "{} {n}: {on}", l.id); }
        }
    }
    #[test]
    fn your_systems_own_logo_is_found() {
        assert_eq!(logo_for("NAME=x\nID=arch\n").id, "archlinux");
        assert_eq!(logo_for("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"").id, "opensuse");
        assert_eq!(logo_for("ID=pop\nID_LIKE=\"ubuntu debian\"").id, "popos");
        assert_eq!(logo_for("ID=neon\nID_LIKE=\"ubuntu debian\"").id, "ubuntu");
        assert_eq!(logo_for("ID=something").id, "monolith");
        // (never a window manager's, whatever a system calls itself)
        assert_eq!(logo_for("ID=sway").id, "monolith");
    }
    #[test]
    fn plymouths_own_scale() { assert_eq!(plymouth_scale(3840, 2160, (600, 340)), 1); assert_eq!(plymouth_scale(3840, 2160, (345, 194)), 2); assert_eq!(plymouth_scale(1920, 1080, (0, 0)), 1); }
}
