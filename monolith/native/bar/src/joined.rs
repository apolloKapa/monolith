//! Menus out of the Frame style's frame (Bar → Style → Frame): one that opens out of the bar or a
//! side of the screen (Where menus open) is a piece of the frame, as the dock and Quick access are:
//! against the frame's inside edge, in its colour, curving into it, the frame's line going on round
//! it. Its surface starts at the frame's inside edge; the two curves at its foot, and the bit of
//! frame that covers the line it opens, are a picture under it (shadow::frame_skirt, on the surface
//! its shadow would have). It slides out of the edge, cut to the shape that's out so far.

use tiny_skia::{Color, PixmapMut};
use crate::island;

/// what a menu comes out of: the edge (0 top, 1 bottom, 2 left, 3 right), how far in the frame's
/// inside edge is there, and the straight stretch between the frame's corners: from the screen's
/// start along that edge, and from its end (all logical, on the screen). `fr`: the frame's corners.
/// `corner`: a menu at an end of the edge goes right into the frame's corner, part of both its sides
/// (not with a see-through frame: the corner it covers would show through it)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Join { pub edge: u8, pub base: f32, pub lo: f32, pub hi: f32, pub fr: f32, pub corner: bool }

/// where along its edge a menu goes
pub enum Along { Start, Mid, End, At(f32), From(f32) }

/// a clear stretch of straight line between the frame's corner and the menu's curve
const CLEAR: f32 = 8.0;

impl Join {
    /// out of this edge, with these bar settings (None: the bar isn't a Frame)
    pub fn of(isl: &island::Spec, edge: u8) -> Option<Join> {
        if isl.style != "frame" { return None; }
        let (fw, fr) = isl.frame_wr();
        let bar = match isl.edge() { "bottom" => 1, "left" => 2, "right" => 3, _ => 0 };
        let thick = |e: u8| if e == bar { isl.reserve() as f32 } else { fw.round() };
        let (a, b) = if edge < 2 { (2, 3) } else { (0, 1) };
        Some(Join { edge, base: thick(edge), lo: thick(a) + fr, hi: thick(b) + fr, fr, corner: isl.opacity > 0.995 && !island::FRAME_CLEAR.load(std::sync::atomic::Ordering::Relaxed) })
    }

    /// the menu's top and left on the screen (both in the menu's own measure: the screen that much
    /// bigger when it's shown smaller, `fit`)
    pub fn place(&self, screen: (i32, i32), size: (i32, i32), fit: f32, along: Along) -> (i32, i32) {
        let (sw, sh) = screen;
        let (n, s) = if self.edge < 2 { (sw, size.0) } else { (sh, size.1) };
        let room = crate::quick::ear() + CLEAR;
        let (lo, hi) = (((self.lo + room) / fit).ceil() as i32, n - s - ((self.hi + room) / fit).ceil() as i32);
        // (in the corner: against the side there too)
        let (c0, c1) = (((self.lo - self.fr) / fit).round() as i32, n - s - ((self.hi - self.fr) / fit).round() as i32);
        let u = match along { Along::Start => c0, Along::End => c1, Along::Mid => (n - s) / 2, Along::At(k) => (n as f32 * k) as i32 - s / 2, Along::From(x) => x.round() as i32 };
        // (too long for the straight stretch: in the middle of it, its curves as big as there's room for)
        let u = if hi < lo { (self.lo / fit) as i32 + (n - s - ((self.lo + self.hi) / fit) as i32) / 2 } 
            else if u < lo && self.corner && u < (c0 + lo) / 2 { c0 } else if u > hi && self.corner && u > (c1 + hi) / 2 { c1 } else { u.clamp(lo, hi) }.clamp(0, (n - s).max(0));
        let b = (self.base / fit).round() as i32;
        match self.edge { 0 => (b, u), 1 => (sh - size.1 - b, u), 2 => (u, b), _ => (u, sw - size.0 - b) }
    }

}

fn word(edge: u8) -> &'static str { match edge { 1 => "bottom", 2 => "left", 3 => "right", _ => "top" } }

// ── the card, drawn as part of the frame ──

// (its edge, its fill; how far the frame's corners are from the menu's start and its end, for `feather`)
thread_local! { static CARD: std::cell::Cell<Option<Laid>> = const { std::cell::Cell::new(None) }; }
#[derive(Clone, Copy)]
struct Laid { edge: u8, fill: Color, d: Drawn, /// the menu's box in its picture (px), once `boxed` was given it
    area: Option<(f32, f32, f32, f32)> }
/// while it's held, a menu's card is the frame's: its fill, no outline of its own, square where it
/// meets the frame (its far corners are cut by Drawn::finish)
pub struct Card(Option<Laid>);
impl Drop for Card { fn drop(&mut self) { CARD.with(|c| c.set(self.0)); } }
pub fn card(d: Option<Drawn>) -> Card { Card(CARD.with(|c| c.replace(d.map(|d| Laid { edge: d.join.edge, fill: d.fill, d, area: None })))) }
/// for what keeps a drawn card: which card it is
pub fn stamp() -> String { CARD.with(|c| c.get()).map_or(String::new(), |l| format!(" joined {} {:?} {:?}", l.edge, l.fill, (l.d.at, l.d.n, l.d.join))) }
/// this menu comes out of the Frame: its picture is the card whole, with no corners of its own
pub fn on() -> bool { CARD.with(|c| c.get()).is_some() }
/// the card laid: the whole canvas in the frame's colour. False: not joined, the menu draws its own
pub fn lay(pm: &mut PixmapMut) -> bool {
    let Some(l) = CARD.with(|c| c.get()) else { return false };
    if l.fill.alpha() < 0.995 {
        // (see-through as the frame is: what's behind it frosted, its far corners round)
        use crate::finish::Flat::Box;
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        let r = crate::draw::corner_now(l.d.r, w / l.d.sc, h / l.d.sc) * l.d.sc;
        let half = match l.edge { 0 => Box(0.0, 0.0, w, h / 2.0, 0.0), 1 => Box(0.0, h / 2.0, w, h / 2.0, 0.0), 2 => Box(0.0, 0.0, w / 2.0, h, 0.0), _ => Box(w / 2.0, 0.0, w / 2.0, h, 0.0) };
        crate::finish::flat(pm, &[Box(0.0, 0.0, w, h, r), half], 1.0);
        crate::draw::Painter::pill_plain(pm, 0.0, 0.0, w, h, 0.0, l.fill);
        return true;
    }
    pm.fill(l.fill);
    true
}
/// how strong a colour of the menu's own (the Media page's wash of the cover, the lava lamp) is at
/// each column and each row of its picture, `w`×`h` px, `s` px to its measure: fading out towards the
/// frame, so the menu goes on into it. The frame round it has none: they ended in a hard edge there,
/// and in a square corner under the frame's curves. None: not joined, whole everywhere
pub fn fades(w: usize, h: usize, s: f32) -> Option<(Vec<f32>, Vec<f32>)> {
    let l = CARD.with(|c| c.get())?;
    let (x, y, bw, bh) = l.area.unwrap_or((0.0, 0.0, w as f32, h as f32));
    let sh = l.d.shape((x / s, y / s, bw / s, bh / s), s);
    let (from, to) = (crate::quick::ear() * 0.4 * s, crate::quick::ear() * 3.0 * s);
    let ramp = |v: f32| { let k = ((v - from) / (to - from)).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) };
    let line = |n: usize, (a, z): (f32, f32), start: bool, end: bool| -> Vec<f32> {
        (0..n).map(|i| { let v = i as f32 + 0.5; (if start { ramp(v - a) } else { 1.0 }) * if end { ramp(z - v) } else { 1.0 } }).collect()
    };
    // (the edge it comes out of, and in a corner the frame's side there)
    let (across, along) = ((x, x + bw), (y, y + bh));
    Some(if l.edge < 2 { (line(w, across, sh.c0, sh.c1), line(h, along, l.edge == 0, l.edge == 1)) } else { (line(w, across, l.edge == 2, l.edge == 3), line(h, along, sh.c0, sh.c1)) })
}
/// a whole picture of such a colour faded so
pub fn feather(pic: &mut tiny_skia::Pixmap, s: f32) {
    let (w, h) = (pic.width() as usize, pic.height() as usize);
    let Some((across, along)) = fades(w, h, s) else { return };
    for (row, ky) in pic.data_mut().chunks_exact_mut(w * 4).zip(&along) {
        for (px, kx) in row.chunks_exact_mut(4).zip(&across) {
            let k = kx * ky;
            if k < 1.0 { for b in px { *b = (*b as f32 * k).round() as u8; } }
        }
    }
}
/// `f` draws such a colour straight on the menu's picture: what's under it kept near the frame, and
/// laid back over it as much as it fades there (only those edges looked at)
pub fn faded(pm: &mut PixmapMut, f: impl FnOnce(&mut PixmapMut)) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let Some((across, along)) = CARD.with(|c| c.get()).and_then(|l| fades(w, h, l.d.sc)) else { f(pm); return };
    // (each row's stretches that fade: all of it in the rows by the frame, else its two ends)
    let a = across.iter().take_while(|k| **k < 1.0).count();
    let z = across.iter().skip(a).position(|k| *k < 1.0).map_or(w, |i| a + i);
    let parts = |y: usize| if along[y] < 1.0 { [(0, w), (w, w)] } else { [(0, a), (z, w)] };
    let mut under = Vec::new();
    for y in 0..h { for (x0, x1) in parts(y) { under.extend_from_slice(&pm.data_mut()[(y * w + x0) * 4..(y * w + x1) * 4]); } }
    f(pm);
    let data = pm.data_mut();
    let mut at = 0;
    for y in 0..h { for (x0, x1) in parts(y) {
        for x in x0..x1 {
            let k = (across[x] * along[y] * 256.0) as i32;
            for i in (y * w + x) * 4..(y * w + x) * 4 + 4 { let u = under[at] as i32; data[i] = (u + ((data[i] as i32 - u) * k >> 8)) as u8; at += 1; }
        }
    } }
}
/// the box a menu's finishes go on (px, corner `r`): on past the frame's edge when it's joined, so
/// they have no corner and no rim there
pub fn boxed(x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32, f32, f32) {
    let more = 2.0 * r + 8.0;
    CARD.with(|c| if let Some(mut l) = c.get() { l.area = Some((x, y, w, h)); c.set(Some(l)); });
    match CARD.with(|c| c.get()).map(|c| c.edge) {
        Some(0) => (x, y - more, w, h + more),
        Some(1) => (x, y, w, h + more),
        Some(2) => (x - more, y, w + more, h),
        Some(_) => (x, y, w + more, h),
        None => (x, y, w, h),
    }
}

// ── where the frame's line is open ──

// (a see-through frame: covering its line with its own colour would show twice, so the frame and the
// bar leave it out there themselves. Which menus are out, by panel: the screen, the edge, from and to)
type Open = (u64, wayland_client::backend::ObjectId, u8, f32, f32, Option<Bend>);
/// how what comes out there is bent: its curves' size at each end, and how far it leans along the
/// edge for each step out of it (None: as it stands still, the bar's own curves)
pub type Bend = (f32, f32, f32);
thread_local! {
    static OPEN: std::cell::RefCell<Vec<Open>> = const { std::cell::RefCell::new(Vec::new()) };
    static TURN: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}
/// a menu's part of that: gone when the menu is
#[derive(Default)]
pub struct Mouth(u64);
impl Mouth {
    /// this menu's, now (logical, along the screen's edge)
    pub fn set(&mut self, d: &Drawn, rect: (f32, f32, f32, f32), screen: wayland_client::backend::ObjectId) {
        if d.fill.alpha() > 0.995 || d.line.is_none() { self.shut(); return; }
        let sh = Drawn { sc: 1.0, ..*d }.shape(rect, d.z);
        let (a, b) = (d.at + sh.u0 - sh.e, d.at + sh.u1 + sh.e);
        self.span(screen, d.join.edge, a, b);
    }
    /// open from `a` to `b` along `edge` of `screen` (logical), whatever comes out there
    pub fn span(&mut self, screen: wayland_client::backend::ObjectId, edge: u8, a: f32, b: f32) { self.span_bent(screen, edge, a, b, None); }
    /// the same for one that leans as it's dragged
    pub fn span_bent(&mut self, screen: wayland_client::backend::ObjectId, edge: u8, a: f32, b: f32, bend: Option<Bend>) {
        if self.0 == 0 { TURN.with(|t| { let (n, g) = t.get(); t.set((n + 1, g)); self.0 = n + 1; }); }
        let now = (self.0, screen, edge, a, b, bend);
        OPEN.with(|o| {
            let mut o = o.borrow_mut();
            if o.contains(&now) { return; }
            o.retain(|x| x.0 != self.0);
            o.push(now);
            turned();
        });
    }
    pub fn shut(&mut self) {
        OPEN.with(|o| { let mut o = o.borrow_mut(); let n = o.len(); o.retain(|x| x.0 != self.0); if o.len() != n { turned(); } });
    }
}
impl Drop for Mouth { fn drop(&mut self) { self.shut(); } }
fn turned() { TURN.with(|t| { let (n, g) = t.get(); t.set((n, g + 1)); }); }
/// goes up when one opens, moves or shuts: the frame and the bar are drawn again
pub fn turn() -> u64 { TURN.with(|t| t.get().1) }
/// the stretches open along this edge of this screen
pub fn open(screen: &wayland_client::backend::ObjectId, edge: u8) -> Vec<(f32, f32)> {
    OPEN.with(|o| o.borrow().iter().filter(|x| &x.1 == screen && x.2 == edge).map(|x| (x.3, x.4)).collect())
}
/// the same, and how what's out there is bent
pub fn open_bent(screen: &wayland_client::backend::ObjectId, edge: u8) -> Vec<(f32, f32, Option<Bend>)> {
    OPEN.with(|o| o.borrow().iter().filter(|x| &x.1 == screen && x.2 == edge).map(|x| (x.3, x.4, x.5)).collect())
}
/// a piece of the frame with its line left out from `a` to `b` along it (px): what's beside the line
/// laid over it. `at`: the frame's inside edge in the piece, `lw`: how wide the line is (px)
pub fn leave_out(canvas: &mut [u8], w: i32, h: i32, edge: u8, at: f32, lw: f32, (a, b): (f32, f32)) {
    let (at, lw) = (at.round() as i32, lw.ceil() as i32);
    let (from, rows) = match edge { 0 | 2 => (at - lw - 1, at - lw..at), _ => (at + lw, at..at + lw) };
    let (along, deep) = if edge < 2 { (w, h) } else { (h, w) };
    let (a, b) = ((a.round() as i32).clamp(0, along), (b.round() as i32).clamp(0, along));
    if from < 0 || from >= deep || canvas.len() < (w * h * 4) as usize { return; }
    let px = |u: i32, v: i32| (if edge < 2 { v * w + u } else { u * w + v }) as usize * 4;
    for v in rows.filter(|v| (0..deep).contains(v)) { for u in a..b { let k = px(u, from); canvas.copy_within(k..k + 4, px(u, v)); } }
}

// ── one after the other ──

// Two of them out at once lay over each other, each with its own line round it: one opened while
// another was still going back in waits in the frame until that one is in, and that one hurries
#[derive(Clone, PartialEq)]
struct There { id: u64, screen: wayland_client::backend::ObjectId, at: [f32; 4], going: bool, hurry: bool }
thread_local! {
    static THERE: std::cell::RefCell<Vec<There>> = const { std::cell::RefCell::new(Vec::new()) };
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
fn over(a: &[f32; 4], b: &[f32; 4]) -> bool { a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3] }
/// a menu's part of that: gone when the menu is
#[derive(Default)]
pub struct Turn(u64);
impl Turn {
    /// where this one is on its screen (x, y, w, h), and whether it's going
    pub fn set(&mut self, screen: wayland_client::backend::ObjectId, at: [f32; 4], going: bool) {
        if self.0 == 0 { self.0 = NEXT.with(|n| { n.set(n.get() + 1); n.get() }); }
        let id = self.0;
        THERE.with(|t| {
            let mut t = t.borrow_mut();
            match t.iter_mut().find(|x| x.id == id) {
                Some(x) => { x.screen = screen; x.at = at; x.going = going; }
                None => t.push(There { id, screen, at, going, hurry: false }),
            }
        });
    }
    /// another is still going where this one is about to come: that one's told to hurry
    pub fn waits(&self) -> bool {
        THERE.with(|t| {
            let mut t = t.borrow_mut();
            let Some(me) = t.iter().find(|x| x.id == self.0).cloned() else { return false };
            let mut found = false;
            for x in t.iter_mut().filter(|x| x.id != me.id && x.going && x.screen == me.screen && over(&x.at, &me.at)) { x.hurry = true; found = true; }
            found
        })
    }
    /// one is waiting for this one to be gone
    pub fn hurry(&self) -> bool { self.0 != 0 && THERE.with(|t| t.borrow().iter().any(|x| x.id == self.0 && x.hurry)) }
    pub fn done(&mut self) { let id = self.0; THERE.with(|t| t.borrow_mut().retain(|x| x.id != id)); }
}
/// is a menu out of the top of this screen between `a` and `b` (logical), coming, there or going:
/// the bar has no edge of its own there then (`base`: where the bar ends)
pub fn covers(screen: &wayland_client::backend::ObjectId, (a, b): (f32, f32), base: f32) -> bool {
    THERE.with(|t| t.borrow().iter().any(|x| &x.screen == screen && meets(&x.at, a, b, base)))
}
fn meets(at: &[f32; 4], a: f32, b: f32, base: f32) -> bool { at[1] <= base + 24.0 && at[0] < b && at[0] + at[2] > a }
impl Drop for Turn { fn drop(&mut self) { self.done(); } }

// ── its shape ──

/// how a joined menu is drawn this frame
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drawn {
    /// how far out it is (0 in the frame … 1 out), and how solid
    pub k: f32, pub a: f32,
    /// the frame's fill, its line (colour, width on the screen)
    pub fill: Color, pub line: Option<(Color, f32)>,
    /// its far corners as given to Painter::pill, in the menu's measure
    pub r: f32,
    /// what it comes out of; where its surface starts along the edge, and how long that edge is
    /// (logical, on the screen)
    pub join: Join, pub at: f32, pub n: f32,
    /// how much smaller it's shown than it's drawn, the screen's scale
    pub z: f32, pub sc: f32,
}

/// a joined shape in pixels: where it starts and ends along the edge, how far out it is now, its
/// far corners, its curves (each side's), and how flat both are
/// `c0`, `c1`: its start, its end in the frame's corner, with the curve out of the side there (`fr`)
struct Shape { u0: f32, u1: f32, vis: f32, r: f32, e: f32, q: f32, c0: bool, c1: bool, fr: f32 }

impl Drawn {
    /// the shape for the menu's box (logical, in its surface), at `s` pixels to its measure
    fn shape(&self, (x, y, w, h): (f32, f32, f32, f32), s: f32) -> Shape {
        let (u, long, deep) = if self.join.edge < 2 { (x, w, h) } else { (y, h, w) };
        let deep = deep * s;
        let vis = (deep - ((1.0 - self.k.clamp(0.0, 1.0)) * deep).round()).max(0.0);
        let r = crate::draw::corner_now(self.r, w, h) * s;
        // (how far it is from where the frame's corners start: room for its curves)
        let (r0, r1) = (self.at + u * self.z - self.join.lo, self.n - (self.at + (u + long) * self.z) - self.join.hi);
        let (c0, c1) = (self.join.corner && r0 <= 1.0 - self.join.fr, self.join.corner && r1 <= 1.0 - self.join.fr);
        let room = if c0 { r1 } else if c1 { r0 } else { r0.min(r1) };
        let e = crate::quick::ear().min(room.max(0.0)) * s / self.z;
        let q = if r + e > vis && r + e > 0.0 { vis / (r + e) } else { 1.0 };
        Shape { u0: (u * s).round(), u1: ((u + long) * s).round(), vis, r, e, q, c0, c1, fr: self.join.fr * s / self.z }
    }

    /// the menu's own picture cut to what's out of the frame, and the frame's line round it.
    /// `rect`: the menu's box in its surface (logical; None: all of it)
    pub fn finish(&self, canvas: &mut [u8], w: i32, h: i32, rect: Option<(f32, f32, f32, f32)>) {
        // (still in the frame: nothing of it, its line neither. It lay over one going back in there)
        if self.k <= 0.0 { canvas.fill(0); return; }
        let s = self.sc;
        let (wf, hf) = (w as f32, h as f32);
        let sh = self.shape(rect.unwrap_or((0.0, 0.0, wf / s, hf / s)), s);
        let n = (w * h * 4) as usize;
        if canvas.len() < n || n == 0 { return; }
        let Some(mut pm) = PixmapMut::from_bytes(&mut canvas[..n], w as u32, h as u32) else { return };
        let base = match self.join.edge { 0 | 2 => 0.0, 1 => hf, _ => wf };
        if let Some((c, lw)) = self.line.filter(|l| l.1 > 0.0) {
            let mut c = c;
            c.set_alpha((c.alpha() * self.a).clamp(0.0, 1.0));
            line(&mut pm, word(self.join.edge), base, &sh, lw * s / self.z, c);
        }
        // (its far corners cut: only the corners, not a path over the whole menu)
        if let Some(p) = corners(word(self.join.edge), base, &sh) {
            let mut paint = tiny_skia::Paint::default();
            paint.anti_alias = true;
            paint.blend_mode = tiny_skia::BlendMode::DestinationOut;
            paint.set_color(Color::BLACK);
            pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
        // (nothing past its sides nor past how far it's out)
        let (a, b, v) = (sh.u0.max(0.0) as i32, sh.u1.max(0.0) as i32, sh.vis.ceil() as i32);
        let (x0, x1, y0, y1) = match self.join.edge { 0 => (a, b, 0, v), 1 => (a, b, h - v, h), 2 => (0, v, a, b), _ => (w - v, w, a, b) };
        let (x0, x1, y0, y1) = (x0.clamp(0, w), x1.clamp(0, w), y0.clamp(0, h), y1.clamp(0, h));
        let row = w as usize * 4;
        canvas[..y0 as usize * row].fill(0);
        canvas[(y1.max(y0)) as usize * row..n].fill(0);
        if x0 > 0 || x1 < w { for y in y0..y1 {
            let l = &mut canvas[y as usize * row..(y as usize + 1) * row];
            l[..x0 as usize * 4].fill(0);
            l[x1.max(x0) as usize * 4..].fill(0);
        } }
    }

    /// Settings goes on into the bar: what's in the last stretch before the edge it comes out of
    /// fades into the frame's colour. Its cards, its background and an outline of its own were cut
    /// off straight there, another colour than the bar's, with a line across. Before `finish`
    pub fn melt(&self, canvas: &mut [u8], w: i32, h: i32) {
        let (w, h) = (w.max(0) as usize, h.max(0) as usize);
        if canvas.len() < w * h * 4 || self.fill.alpha() < 0.995 { return; }
        // (at the bottom the page runs under the edge: a longer fade there. Elsewhere only the margin)
        let deep = ((if self.join.edge == 1 { 30.0 } else { 9.0 }) * self.sc / self.z).round() as usize;
        let c = self.fill.premultiply().to_color_u8();
        let c = [c.red() as i32, c.green() as i32, c.blue() as i32, c.alpha() as i32];
        // (how much of the menu's own there is, `v` pixels from the edge)
        let own = |v: usize| { let k = ((v as f32 - 0.1 * deep as f32) / (0.9 * deep as f32)).clamp(0.0, 1.0); (k * k * (3.0 - 2.0 * k) * 256.0) as i32 };
        let mix = |px: &mut [u8], k: i32| for (b, c) in px.iter_mut().zip(c) { *b = (c + ((*b as i32 - c) * k >> 8)) as u8; };
        if self.join.edge < 2 {
            for v in 0..deep.min(h) {
                let y = if self.join.edge == 0 { v } else { h - 1 - v };
                let k = own(v);
                for px in canvas[y * w * 4..(y + 1) * w * 4].chunks_exact_mut(4) { mix(px, k); }
            }
        } else {
            for row in canvas[..w * h * 4].chunks_exact_mut(w.max(1) * 4) {
                for v in 0..deep.min(w) { let x = if self.join.edge == 2 { v } else { w - 1 - v }; mix(&mut row[x * 4..x * 4 + 4], own(v)); }
            }
        }
    }

    /// the picture under it: where it is (in the menu's surface `size`, logical, as shown on the
    /// screen) and how big
    pub fn skirt_box(&self, rect: (f32, f32, f32, f32), size: (f32, f32)) -> ((i32, i32), (i32, i32)) {
        let e = crate::quick::ear().ceil() + 2.0;
        let lw = self.line.map_or(0.0, |l| l.1).ceil();
        let z = self.z;
        let (x, y, w, h) = (rect.0 * z, rect.1 * z, rect.2 * z, rect.3 * z);
        let (sw, sh) = ((size.0 * z).round(), (size.1 * z).round());
        // (in a corner: down the other side of the frame too, to the curve at the menu's far side)
        let c = { let s = self.shape(rect, 1.0); s.c0 || s.c1 };
        let d = |deep: f32| if c { deep + self.join.fr.ceil() + 2.0 } else { e };
        let (x0, y0, x1, y1) = match self.join.edge {
            0 => (x - e, -lw, x + w + e, d(h)),
            1 => (x - e, sh - d(h), x + w + e, sh + lw),
            2 => (-lw, y - e, d(w), y + h + e),
            _ => (sw - d(w), y - e, sw + lw, y + h + e),
        };
        let at = (x0.floor() as i32, y0.floor() as i32);
        (at, ((x1.ceil() as i32 - at.0).max(1), (y1.ceil() as i32 - at.1).max(1)))
    }

    /// the two curves into the frame, on the picture under it (px)
    pub fn curves(&self, at: (i32, i32), rect: (f32, f32, f32, f32), size: (f32, f32)) -> Vec<crate::finish::Flat> {
        let s = self.sc;
        let mut sh = self.shape(rect, s * self.z);
        let off = (if self.join.edge < 2 { at.0 } else { at.1 }) as f32 * s;
        sh.u0 -= off; sh.u1 -= off;
        let base = match self.join.edge { 0 => -at.1 as f32 * s, 2 => -at.0 as f32 * s, 1 => ((size.1 * self.z).round() - at.1 as f32) * s, _ => ((size.0 * self.z).round() - at.0 as f32) * s };
        let (e, ev, f) = (sh.e, sh.e * sh.q, sh.fr);
        [(sh.c0, true, sh.u0), (sh.c1, false, sh.u1)].into_iter().map(|(corner, start, u)| {
            // (its box: from `a` along the edge, from `v` out of it)
            let (a, v, long, deep) = if corner { (if start { u } else { u - f }, sh.vis, f, f) } else { (if start { u - e } else { u }, 0.0, e, ev) };
            // (round its empty corner: away from the menu at its foot, further out in a corner)
            let after = start == corner;
            let cut = |right: bool, down: bool| 1 + right as u8 + 2 * down as u8;
            use crate::finish::Flat::Cut;
            match self.join.edge {
                0 => Cut(a, base + v, long, deep, cut(after, true)),
                1 => Cut(a, base - v - deep, long, deep, cut(after, false)),
                2 => Cut(base + v, a, deep, long, cut(true, after)),
                _ => Cut(base - v - deep, a, deep, long, cut(false, after)),
            }
        }).collect()
    }

    /// the picture under it drawn: the two curves into the frame, the frame's colour over the line
    /// it opens (not `see`-through: it would be there twice; the frame leaves its line out itself),
    /// and the line round the curves
    pub fn skirt(&self, canvas: &mut [u8], pw: u32, ph: u32, at: (i32, i32), rect: (f32, f32, f32, f32), size: (f32, f32)) {
        canvas.fill(0);
        if self.k <= 0.0 { return; }
        let Some(mut pm) = PixmapMut::from_bytes(canvas, pw, ph) else { return };
        let s = self.sc;
        let mut sh = self.shape(rect, s * self.z);
        let edge = word(self.join.edge);
        let off = (if self.join.edge < 2 { at.0 } else { at.1 }) as f32 * s;
        sh.u0 -= off; sh.u1 -= off;
        let base = match self.join.edge { 0 => -at.1 as f32 * s, 2 => -at.0 as f32 * s, 1 => ((size.1 * self.z).round() - at.1 as f32) * s, _ => ((size.0 * self.z).round() - at.0 as f32) * s };
        let fade = |c: Color| { let mut c = c; c.set_alpha((c.alpha() * self.a).clamp(0.0, 1.0)); c };
        let (fill, e) = (fade(self.fill), sh.e);
        let lw = self.line.map_or(0.0, |l| l.1) * s;
        // (each end: the curve out of this edge, or in a corner the one out of the side there)
        let (l0, l1) = (if sh.c0 { sh.u0 - lw } else { sh.u0 - e }, if sh.c1 { sh.u1 + lw } else { sh.u1 + e });
        let f = sh.fr;
        let curves = self.curves(at, rect, size);
        // (see-through, on what the shell frosts itself: Bedrock is told of them, curves())
        if self.fill.alpha() < 0.995 && !crate::finish::real() {
            let _sub = crate::finish::glass_sub(at.0 as f32, at.1 as f32, (pw, ph));
            crate::finish::flat(&mut pm, &curves, self.a);
        }
        for c in curves { if let crate::finish::Flat::Cut(x, y, w, h, c) = c { island::ear_oval_px(&mut pm, x, y, w, h, c % 2 == 0, c > 2, fill); } }
        if self.fill.alpha() > 0.995 && lw > 0.0 {
            let mut cover = |u: f32, v: f32, long: f32, deep: f32| {
                let (x, y, w, h) = match self.join.edge { 0 => (u, base + v, long, deep), 1 => (u, base - v - deep, long, deep), 2 => (base + v, u, deep, long), _ => (base - v - deep, u, deep, long) };
                crate::draw::Painter::pill_plain(&mut pm, x, y, w, h, 0.0, fill);
            };
            cover(l0, -lw, l1 - l0, lw);
            if sh.c0 { cover(sh.u0 - lw, 0.0, lw, sh.vis + f); }
            if sh.c1 { cover(sh.u1, 0.0, lw, sh.vis + f); }
        }
        if let Some((c, w)) = self.line.filter(|l| l.1 > 0.0) {
            line(&mut pm, edge, base, &sh, w * s, fade(c));
        }
        // (only the curves' own stretch; where the menu is, nothing: it's the menu's to draw)
        let (pwf, phf) = (pw as f32, ph as f32);
        let mut clear = |x: f32, y: f32, w: f32, h: f32| if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h).filter(|_| w > 0.0 && h > 0.0) {
            let mut paint = tiny_skia::Paint::default();
            paint.blend_mode = tiny_skia::BlendMode::Clear;
            paint.anti_alias = false;
            pm.fill_rect(r, &paint, tiny_skia::Transform::identity(), None);
        };
        let (l0, l1) = (l0.floor(), l1.ceil());
        if self.join.edge < 2 { clear(0.0, 0.0, l0, phf); clear(l1, 0.0, pwf - l1, phf); } else { clear(0.0, 0.0, pwf, l0); clear(0.0, l1, pwf, phf - l1); }
        // (in a corner: no line past its curve there, the frame's own goes on)
        let (long, far) = (sh.u1 - sh.u0, sh.vis + f);
        match self.join.edge { 0 => clear(sh.u0, base, long, sh.vis), 1 => clear(sh.u0, base - sh.vis, long, sh.vis), 2 => clear(base, sh.u0, sh.vis, long), _ => clear(base - sh.vis, sh.u0, sh.vis, long) }
        match self.join.edge { 0 => clear(0.0, base + far, pwf, phf), 1 => clear(0.0, 0.0, pwf, base - far), 2 => clear(base + far, 0.0, pwf, phf), _ => clear(0.0, 0.0, base - far, phf) }
        // (but for a sliver along the edge, under the menu: shown smaller, or on a scaled screen, its
        // last row is only partly there, and what's behind showed through as a line along the bar)
        if self.fill.alpha() > 0.995 && self.k >= 1.0 {
            let deep = (2.0 * s).min(sh.vis);
            let (x, y, w, h) = match self.join.edge { 0 => (sh.u0, base - 1.0, long, deep + 1.0), 1 => (sh.u0, base - deep, long, deep + 1.0), 2 => (base - 1.0, sh.u0, deep + 1.0, long), _ => (base - deep, sh.u0, deep + 1.0, long) };
            crate::draw::Painter::pill_plain(&mut pm, x, y, w, h, 0.0, fill);
        }
    }
}

/// what's outside a joined shape at its two far corners, as a path
fn corners(edge: &str, base: f32, sh: &Shape) -> Option<tiny_skia::Path> {
    let r = sh.r.min((sh.u1 - sh.u0) / 2.0).max(0.0);
    let rv = (r * sh.q).min(sh.vis);
    if r < 0.3 || rv < 0.1 { return None; }
    let at = |u: f32, v: f32| -> (f32, f32) { match edge { "top" => (u, base + v), "left" => (base + v, u), "right" => (base - v, u), _ => (u, base - v) } };
    let mut pb = tiny_skia::PathBuilder::new();
    for (end, dir, corner) in [(sh.u0, 1.0f32, sh.c0), (sh.u1, -1.0, sh.c1)] {
        if corner { continue; }
        let (cu, cv) = (end + dir * r, sh.vis - rv);
        let mut pts = vec![(end - 2.0 * dir, sh.vis + 2.0), (end - 2.0 * dir, cv)];
        for i in 0..=24 {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / 24.0;
            pts.push((cu - dir * r * a.cos(), cv + rv * a.sin()));
        }
        pts.push((cu, sh.vis + 2.0));
        for (k, (u, v)) in pts.into_iter().enumerate() { let (x, y) = at(u, v); if k == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); } }
        pb.close();
    }
    pb.finish()
}

/// the frame's line round a joined shape, `w` wide, just inside it: as island::joined_line, and at an
/// end that's in the frame's corner down that side of the frame and round the curve out of it
fn line(pm: &mut PixmapMut, edge: &str, base: f32, sh: &Shape, w: f32, col: Color) {
    if w <= 0.0 || sh.u1 <= sh.u0 { return; }
    let o = -w / 2.0;
    let (wf, hf) = (pm.width() as f32, pm.height() as f32);
    let (len, deep) = if edge == "left" || edge == "right" { (hf, wf) } else { (wf, hf) };
    let r = sh.r.min((sh.u1 - sh.u0) / 2.0).max(0.0).max(w);
    let at = |u: f32, v: f32| -> (f32, f32) { match edge { "top" => (u, base + v), "left" => (base + v, u), "right" => (base - v, u), _ => (u, base - v) } };
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let arc = |pts: &mut Vec<(f32, f32)>, cu: f32, cv: f32, ru: f32, rv: f32, a0: f32, a1: f32| for i in 0..=16 {
        let a = a0 + (a1 - a0) * i as f32 / 16.0;
        pts.push((cu + ru * a.cos(), cv + rv.max(0.0) * a.sin()));
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    let (ev, rv, f) = (sh.e * sh.q, r * sh.q, sh.fr);
    // (all but in: straight across)
    if sh.vis < 0.25 { pts.push((-w, o)); pts.push((len + w, o)); }
    else {
        if sh.c0 {
            pts.push((sh.u0 + o, deep + sh.vis + f));
            arc(&mut pts, sh.u0 + f, sh.vis + f, f - o, f - o, PI, 3.0 * FRAC_PI_2);
        } else {
            pts.push((-w, o));
            arc(&mut pts, sh.u0 - sh.e, ev, sh.e - o, ev - o, -FRAC_PI_2, 0.0);
            arc(&mut pts, sh.u0 + r, sh.vis - rv, r + o, rv + o, PI, FRAC_PI_2);
        }
        if sh.c1 {
            arc(&mut pts, sh.u1 - f, sh.vis + f, f - o, f - o, -FRAC_PI_2, 0.0);
            pts.push((sh.u1 - o, deep + sh.vis + f));
        } else {
            arc(&mut pts, sh.u1 - r, sh.vis - rv, r + o, rv + o, FRAC_PI_2, 0.0);
            arc(&mut pts, sh.u1 + sh.e, ev, sh.e - o, ev - o, PI, 3.0 * FRAC_PI_2);
            pts.push((len + w, o));
        }
    }
    let mut pb = tiny_skia::PathBuilder::new();
    for (k, (u, v)) in pts.into_iter().enumerate() { let (x, y) = at(u, v); if k == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); } }
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: island::whole_stroke(w), line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
}

#[cfg(test)]
mod test {
    use super::*;

    // (a menu in the frame's top left corner: its colours are gone at the frame's two sides, whole
    // in the middle and at its own sides)
    #[test]
    fn a_menus_own_colours_fade_into_the_frame() {
        let j = Join { edge: 2, base: 40.0, lo: 28.0, hi: 28.0, fr: 20.0, corner: true };
        let d = |at: f32| Drawn { k: 1.0, a: 1.0, fill: Color::BLACK, line: None, r: 16.0, join: j, at, n: 1400.0, z: 1.0, sc: 1.0 };
        let _c = card(Some(d(8.0)));
        let mut pic = tiny_skia::Pixmap::new(700, 600).unwrap();
        pic.fill(Color::WHITE);
        feather(&mut pic, 1.0);
        let at = |x: u32, y: u32| pic.pixel(x, y).unwrap().alpha();
        assert_eq!((at(0, 300), at(350, 0), at(699, 2)), (0, 0, 0), "clear at the frame");
        assert_eq!((at(350, 300), at(699, 300), at(350, 599)), (255, 255, 255), "whole elsewhere");
        // (and drawn straight on the menu, over what's there)
        let mut pic = tiny_skia::Pixmap::new(700, 600).unwrap();
        pic.fill(Color::BLACK);
        faded(&mut pic.as_mut(), |pm| pm.fill(Color::WHITE));
        let at = |x: u32, y: u32| pic.pixel(x, y).unwrap().red();
        assert_eq!((at(0, 300), at(350, 0), at(699, 2), at(350, 300), at(699, 300), at(350, 599)), (0, 0, 0, 255, 255, 255));
        drop(_c);
        // (away from the corner: only at the edge it comes out of)
        let _c = card(Some(d(400.0)));
        let (x, y) = fades(700, 600, 1.0).unwrap();
        assert!(x[0] < 0.01 && x[350] == 1.0 && y.iter().all(|k| *k == 1.0));
        drop(_c);
        assert!(fades(700, 600, 1.0).is_none(), "a menu that floats keeps them whole");
    }

    // (Settings out of the bar: at the join it's the bar's very colour, further in its own)
    #[test]
    fn settings_runs_into_the_bar() {
        let page = || vec![200u8; 300 * 200 * 4];
        let at = |c: &[u8], x: usize, y: usize| c[(y * 300 + x) * 4];
        let bar = (0.1f32 * 255.0).round() as u8;
        for (edge, join, near, inside) in [(0, (150, 0), (150, 4), (150, 12)), (1, (150, 199), (150, 185), (150, 165)), (2, (0, 100), (4, 100), (12, 100)), (3, (299, 100), (295, 100), (285, 100))] {
            let mut c = page();
            d(j(edge, false), 100.0, 300.0, 1.0, 1.0).melt(&mut c, 300, 200);
            let mid = at(&c, near.0, near.1);
            assert!(at(&c, join.0, join.1).abs_diff(bar) <= 1 && mid > bar && mid < 200, "edge {edge}: {} {mid}", at(&c, join.0, join.1));
            assert_eq!(at(&c, inside.0, inside.1), 200, "edge {edge}");
        }
        // (a see-through bar has nothing to run into)
        let mut c = page();
        d(j(1, false), 100.0, 300.0, 1.0, 0.6).melt(&mut c, 300, 200);
        assert!(c == page());
    }

    fn j(edge: u8, corner: bool) -> Join { Join { edge, base: if edge == 0 { 45.0 } else { 10.0 }, lo: 30.0, hi: 30.0, fr: 20.0, corner } }
    fn d(join: Join, at: f32, n: f32, k: f32, op: f32) -> Drawn {
        Drawn { k, a: 1.0, fill: Color::from_rgba(0.1, 0.1, 0.1, op).unwrap(), line: Some((Color::WHITE, 2.0)), r: 16.0, join, at, n, z: 1.0, sc: 1.0 }
    }

    /// against the frame's inside edge, and either whole clear of the frame's corner or right in it
    #[test]
    fn a_menu_goes_against_the_frame() {
        let (screen, size) = ((2560, 1440), (800, 600));
        for corner in [true, false] {
            for (edge, n, long) in [(0u8, 2560, 800), (1, 2560, 800), (2, 1440, 600), (3, 1440, 600)] {
                let j = j(edge, corner);
                let clear = (30.0 + crate::quick::ear() + CLEAR).ceil() as i32;
                for along in [Along::Start, Along::Mid, Along::End, Along::At(0.0), Along::At(0.3), Along::At(1.0), Along::From(60.0)] {
                    let (top, left) = j.place(screen, size, 1.0, along);
                    let (u, v) = if edge < 2 { (left, top) } else { (top, left) };
                    let deep = if edge < 2 { (1440, 600) } else { (2560, 800) };
                    assert_eq!(v, if edge % 2 == 0 { j.base as i32 } else { deep.0 - deep.1 - j.base as i32 }, "edge {edge}");
                    let free = u >= clear && u + long <= n - clear;
                    assert!(free || (corner && (u == 10 || u + long == n - 10)), "edge {edge} corner {corner}: {u}");
                }
            }
        }
    }

    /// longer than the straight stretch: still whole on the screen
    #[test]
    fn a_long_menu_stays_on_the_screen() {
        for s in [560, 600, 700, 720] {
            let (top, _) = j(2, true).place((1280, 720), (400, s), 1.0, Along::At(0.9));
            assert!(top >= 0 && top + s <= 720, "{s}: {top}");
        }
    }

    /// nothing drawn past how far it's out, on any edge; all of it when it's out
    #[test]
    fn cut_to_what_is_out() {
        let (w, h) = (200i32, 160i32);
        for edge in 0..4u8 { for k in [0.0f32, 0.3, 1.0] {
            let mut px = vec![255u8; (w * h * 4) as usize];
            d(j(edge, false), 400.0, 2560.0, k, 1.0).finish(&mut px, w, h, None);
            let on = |x: i32, y: i32| px[((y * w + x) * 4 + 3) as usize] > 0;
            let deep = if edge < 2 { h } else { w };
            let out = deep - ((1.0 - k) * deep as f32).round() as i32;
            for v in 0..deep {
                let (x, y) = match edge { 0 => (w / 2, v), 1 => (w / 2, h - 1 - v), 2 => (v, h / 2), _ => (w - 1 - v, h / 2) };
                assert_eq!(on(x, y), v < out, "edge {edge} out {k} at {v}");
            }
            // (its far corners round, its foot square)
            if k == 1.0 { let (far, foot) = match edge { 0 => ((0, h - 1), (0, 0)), 1 => ((0, 0), (0, h - 1)), 2 => ((w - 1, 0), (0, 0)), _ => ((0, 0), (w - 1, 0)) }; assert!(!on(far.0, far.1) && on(foot.0, foot.1), "edge {edge}"); }
        } }
    }

    /// the picture under it: the curves beside the menu, nothing where the menu is
    #[test]
    fn the_curves_are_beside_the_menu() {
        for edge in 0..4u8 {
            let size = (200.0, 160.0);
            let rect = (0.0, 0.0, 200.0, 160.0);
            let d = d(j(edge, false), 400.0, 2560.0, 1.0, 1.0);
            let (at, dest) = d.skirt_box(rect, size);
            let mut px = vec![0u8; (dest.0 * dest.1 * 4) as usize];
            d.skirt(&mut px, dest.0 as u32, dest.1 as u32, at, rect, size);
            let on = |x: i32, y: i32| { let (x, y) = (x - at.0, y - at.1); x >= 0 && y >= 0 && x < dest.0 && y < dest.1 && px[((y * dest.0 + x) * 4 + 3) as usize] > 0 };
            let spot = |u: i32, v: i32| match edge { 0 => (u, v), 1 => (u, 159 - v), 2 => (v, u), _ => (199 - v, u) };
            let long = if edge < 2 { 200 } else { 160 };
            let s = |u, v| { let (x, y) = spot(u, v); on(x, y) };
            assert!(s(-1, 1) && s(long, 1), "edge {edge}: no curve");
            assert!(!s(5, 3) && !s(long / 2, 3), "edge {edge}: drawn under the menu");
        }
    }

    /// a menu waits only for one that's going, where it comes itself, and only till that's gone
    #[test]
    fn a_menu_under_a_notification_is_seen() {
        // (the control center over the bar's middle; a menu at the right end; one low on the screen)
        assert!(super::meets(&[20.0, 40.0, 1280.0, 560.0], 470.0, 860.0, 42.0));
        assert!(!super::meets(&[900.0, 40.0, 360.0, 400.0], 470.0, 860.0, 42.0));
        assert!(!super::meets(&[500.0, 700.0, 360.0, 400.0], 470.0, 860.0, 42.0));
    }
    #[test]
    fn a_menu_waits_for_the_one_going_back_in() {
        let id = wayland_client::backend::ObjectId::null();
        let (mut a, mut b, mut c) = (Turn::default(), Turn::default(), Turn::default());
        a.set(id.clone(), [1900.0, 40.0, 440.0, 260.0], false);
        b.set(id.clone(), [1950.0, 40.0, 400.0, 300.0], false);
        assert!(!b.waits() && !a.hurry(), "both stay: nothing to wait for");
        a.set(id.clone(), [1900.0, 40.0, 440.0, 260.0], true);
        assert!(b.waits() && a.hurry() && !b.hurry());
        c.set(id.clone(), [200.0, 40.0, 400.0, 300.0], false);
        assert!(!c.waits(), "somewhere else on the screen");
        a.done();
        assert!(!b.waits() && !a.hurry());
        b.done(); c.done();
    }

    /// a see-through frame leaves its line out while the menu is there, and has it back after
    #[test]
    fn the_line_is_left_out_and_comes_back() {
        // (a bar 20 tall, its line the last two rows)
        let (w, h) = (100i32, 20i32);
        let mut px = vec![7u8; (w * h * 4) as usize];
        for k in 18 * 400..20 * 400 { px[k] = 255; }
        leave_out(&mut px, w, h, 0, 20.0, 2.0, (30.0, 60.0));
        for x in 0..w { for y in 18..20 { assert_eq!(px[((y * w + x) * 4) as usize], if (30..60).contains(&x) { 7 } else { 255 }); } }
        // (off the piece: nothing, no panic)
        leave_out(&mut px, w, h, 1, 19.0, 4.0, (-50.0, 900.0));
        leave_out(&mut px, w, h, 3, 99.0, 4.0, (-50.0, 900.0));
        let id = wayland_client::backend::ObjectId::null();
        let mut m = Mouth::default();
        m.set(&d(j(0, false), 400.0, 2560.0, 1.0, 1.0), (0.0, 0.0, 200.0, 160.0), id.clone());
        assert!(open(&id, 0).is_empty(), "a solid frame covers its line itself");
        let before = turn();
        m.set(&d(j(0, false), 400.0, 2560.0, 1.0, 0.6), (0.0, 0.0, 200.0, 160.0), id.clone());
        let o = open(&id, 0);
        assert!(o.len() == 1 && o[0].0 < 400.0 && o[0].1 > 600.0 && turn() > before && open(&id, 1).is_empty());
        drop(m);
        assert!(open(&id, 0).is_empty());
    }
}
