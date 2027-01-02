//! The capture menu (Print), as the shell's capture/CaptureOverlay.qml and core/Capture.qml: every
//! screen frozen first (grim), then shown dimmed with the area you drag lit; a bar at the bottom:
//! photo or video, an area or a whole screen, then Save, Copy, Edit, Text (reader.rs), Translate
//! (translate.rs), QR code (zbarimg) or Record. Keys: Enter saves (or records, or edits when it was
//! opened to edit), Ctrl+C copies, E edits, T reads the text, L translates it, Q a QR code, Tab
//! photo/video, F the whole screen, Esc cancels. The picture is cut from what was frozen, so it's
//! what you saw when you pressed Print. Translate stays: the translation over the picture, which
//! Save, Copy, Edit and Pin then take as it's shown.

use std::io::Read;
use std::process::{Command, Stdio};

use tiny_skia::{Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::Painter;

/// a screen as it was when the menu opened: its pixels, and its logical size
pub struct Frozen { pub name: String, pub px: Pixmap, pub logical: (u32, u32), pub at: (i32, i32) }

/// a PPM (P6, 8 bits) into an opaque pixmap
pub fn ppm(b: &[u8]) -> Option<Pixmap> {
    let mut i = 0usize;
    let mut tok = || -> Option<String> {
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            if i < b.len() && b[i] == b'#' { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
            break;
        }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() { i += 1; }
        (s < i).then(|| String::from_utf8_lossy(&b[s..i]).to_string())
    };
    if tok()? != "P6" { return None; }
    let (w, h, max): (u32, u32, u32) = (tok()?.parse().ok()?, tok()?.parse().ok()?, tok()?.parse().ok()?);
    if max != 255 || w == 0 || h == 0 || w > 16384 || h > 16384 { return None; }
    i += 1;
    let data = b.get(i..i + (w * h * 3) as usize)?;
    let mut px = Pixmap::new(w, h)?;
    for (d, s) in px.data_mut().chunks_exact_mut(4).zip(data.chunks_exact(3)) { d[0] = s[0]; d[1] = s[1]; d[2] = s[2]; d[3] = 255; }
    Some(px)
}

/// every screen frozen: (name, logical size, position) each
pub fn freeze(screens: &[(String, (u32, u32), (i32, i32))]) -> Vec<Frozen> {
    // (each screen's grim read on a thread of its own, all given 4 s together: waited on with no
    // end, a grim that never answered (a compositor slow to hand over the screen) froze the whole
    // shell with it, and the picture never came. One that's late is stopped and left out)
    let (tx, rx) = std::sync::mpsc::channel();
    let mut kids = Vec::new();
    for (k, (n, _, _)) in screens.iter().enumerate() {
        let Ok(mut c) = Command::new("grim").args(["-t", "ppm", "-o", n, "-"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { continue };
        let Some(mut out) = c.stdout.take() else { continue };
        kids.push(c);
        let tx = tx.clone();
        std::thread::spawn(move || { let mut buf = Vec::new(); let ok = out.read_to_end(&mut buf).is_ok(); let _ = tx.send((k, ok.then_some(buf))); });
    }
    drop(tx);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut got: Vec<(usize, Vec<u8>)> = Vec::new();
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) { Ok((k, Some(b))) => got.push((k, b)), Ok((_, None)) => {}, Err(_) => break }
    }
    for mut c in kids { if !matches!(c.try_wait(), Ok(Some(_))) { let _ = c.kill(); } let _ = c.wait(); }
    got.sort_by_key(|g| g.0);
    got.into_iter().filter_map(|(k, buf)| { let (name, logical, at) = screens[k].clone(); Some(Frozen { name, px: ppm(&buf)?, logical, at }) }).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Photo, Video }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Region, Screen }

/// what a recording starts on: what was picked for the last one (capture.recordWhat), at first the
/// whole screen
pub fn record_mode() -> Mode { mode_of(&crate::settings::get("capture.recordWhat")) }
/// what a recording hears: the PC's sound (on till it's switched off) and the microphone (off till
/// it's switched on: nobody's voice is recorded unasked)
pub fn hears() -> (bool, bool) { hears_of(&crate::settings::get("capture.recordSound"), &crate::settings::get("capture.recordMic")) }
fn hears_of(sound: &serde_json::Value, mic: &serde_json::Value) -> (bool, bool) { (sound.as_bool().unwrap_or(true), mic.as_bool().unwrap_or(false)) }
fn mode_of(v: &serde_json::Value) -> Mode { if v.as_str() == Some("area") { Mode::Region } else { Mode::Screen } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Photo, Video, Region, Screen, Save, Copy, Edit, Pin, Text, Qr, Record, Close,
    /// what a recording hears: the PC's sound, the microphone (on or off)
    Sound, Mic,
    /// the text translated over the picture; that and the picture as it was, in turn; the list of
    /// languages, and one of them; the list's own box
    Translate, Flip, Langs, To(usize), Nothing }

/// the area's text translated
pub struct Tr {
    /// which one (an answer to another is dropped)
    pub id: u64,
    pub state: TrState,
    pub lines: Vec<crate::reader::Line>,
    /// translated, and waiting for a font with its letters (Japanese, say) before it's drawn in
    pub waiting: Option<(Vec<crate::translate::Block>, Vec<String>)>,
    pub from: String, pub to: String,
    /// the translation as text, a line for each block
    pub text: String,
    /// the picture with it drawn in (red first), and blue first as the screen takes it
    pub img: Option<(Pixmap, Vec<u8>)>,
    /// the translation shown, not the picture as it was
    pub shown: bool,
    pub since: std::time::Instant,
}
#[derive(Clone, PartialEq, Debug)]
pub enum TrState { Busy(String), Failed(String), Done }

impl Tr {
    /// how far the translation has come in (0 to 1)
    fn k(&self) -> f32 {
        if !crate::draw::animations_on() { return 1.0; }
        let d = crate::draw::ms(260.0);
        if d <= 0.0 { 1.0 } else { let x = (self.since.elapsed().as_secs_f32() / d).min(1.0); 1.0 - (1.0 - x).powi(3) }
    }
    /// what Copy copies: the words that show
    pub fn words(&self) -> String { if self.shown { self.text.clone() } else { crate::translate::plain(&self.lines) } }
    pub fn moving(&self) -> bool { (matches!(self.state, TrState::Busy(_)) && !crate::draw::still()) || self.k() < 1.0 }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag { New(f32, f32), Move(f32, f32) }

pub struct Cap {
    pub frozen: Vec<Frozen>,
    /// the screen the area is on, and the area (logical, on it)
    pub screen: String,
    pub sel: Option<[f32; 4]>,
    pub kind: Kind,
    pub mode: Mode,
    /// opened to edit: Enter edits
    pub edit: bool,
    pub drag: Option<Drag>,
    pub hover: Option<Hit>,
    /// the screen with the keyboard (the bar shows there until an area is drawn)
    pub focused: String,
    /// the tools switched on (Settings → Screenshots; Save is always there)
    pub tools: Vec<String>,
    /// the area's text translated (Translate pressed), and its list of languages open
    pub tr: Option<Tr>,
    pub langs: bool,
    /// Translate pressed with the area still in hand: done once it's let go
    pub tr_after: bool,
    /// drawn again and again by a timer just now (working, or coming in)
    pub ticking: bool,
    /// what a recording hears: the PC's sound, the microphone
    pub sound: bool, pub mic: bool,
}

impl Cap {
    /// an area or a screen picked for a recording: the next one starts on it
    pub fn keep_mode(&self) {
        if self.kind != Kind::Video || record_mode() == self.mode { return; }
        crate::settings::write("capture.recordWhat", serde_json::json!(if self.mode == Mode::Region { "area" } else { "screen" }));
    }

    /// the PC's sound or the microphone switched on or off, kept for the next one
    pub fn hear(&mut self, mic: bool) {
        let (now, key) = if mic { (&mut self.mic, "capture.recordMic") } else { (&mut self.sound, "capture.recordSound") };
        *now = !*now;
        crate::settings::write(key, serde_json::json!(*now));
    }

    pub fn has_sel(&self) -> bool { self.sel.is_some_and(|s| s[2] >= 2.0 && s[3] >= 2.0) }

    /// the area as it'll be taken: the whole screen in screen mode
    pub fn area(&self) -> Option<(&Frozen, [f32; 4])> {
        let f = self.frozen.iter().find(|f| f.name == self.screen)?;
        match self.mode { Mode::Screen => Some((f, [0.0, 0.0, f.logical.0 as f32, f.logical.1 as f32])), Mode::Region => self.sel.filter(|_| self.has_sel()).map(|s| (f, s)) }
    }

    /// a press on `screen` at (x, y) logical, not on the bar
    pub fn press(&mut self, screen: &str, x: f32, y: f32) {
        // (the list of languages open: it closes, nothing else. Else another area: the translation goes)
        if std::mem::take(&mut self.langs) { return; }
        self.tr = None;
        self.tr_after = false;
        if self.mode == Mode::Screen { self.screen = screen.into(); self.sel = None; return; }
        if self.screen == screen {
            if let Some(s) = self.sel {
                // a corner (14 px round it): resize; inside: move
                let corners = [(s[0], s[1]), (s[0] + s[2], s[1]), (s[0], s[1] + s[3]), (s[0] + s[2], s[1] + s[3])];
                // (a corner: the opposite one held where it was when the drag began. Worked out again
                // from the last box each move, past the other edge the box shrank as it went (#193))
                // (the nearest corner, and on a small box only from outside it or right at the
                // corner: the first in reach won, so a 10×10 box's lower right took its upper
                // left, and there was no inside left to move it by (#194))
                let reach = (s[2].min(s[3]) / 3.0).clamp(4.0, 14.0);
                let near = corners.iter().enumerate().map(|(k, c)| (k, (c.0 - x).abs().max((c.1 - y).abs()))).filter(|(_, d)| *d <= 14.0).min_by(|a, b| a.1.total_cmp(&b.1));
                let inside = x > s[0] + reach && x < s[0] + s[2] - reach && y > s[1] + reach && y < s[1] + s[3] - reach;
                if let Some((k, _)) = near.filter(|_| !inside) { let o = corners[3 - k]; self.drag = Some(Drag::New(o.0, o.1)); return; }
                if x >= s[0] && x <= s[0] + s[2] && y >= s[1] && y <= s[1] + s[3] { self.drag = Some(Drag::Move(x - s[0], y - s[1])); return; }
            }
        }
        self.screen = screen.into();
        self.sel = Some([x, y, 0.0, 0.0]);
        self.drag = Some(Drag::New(x, y));
    }

    pub fn motion(&mut self, screen: &str, x: f32, y: f32) {
        if screen != self.screen { return; }
        let Some(f) = self.frozen.iter().find(|f| f.name == screen) else { return };
        let (w, h) = (f.logical.0 as f32, f.logical.1 as f32);
        let (x, y) = (x.clamp(0.0, w), y.clamp(0.0, h));
        let was = self.sel;
        match (self.drag, self.sel) {
            (Some(Drag::New(x0, y0)), _) => self.sel = Some([x0.min(x), y0.min(y), (x - x0).abs(), (y - y0).abs()]),
            (Some(Drag::Move(dx, dy)), Some(s)) => self.sel = Some([(x - dx).clamp(0.0, w - s[2]), (y - dy).clamp(0.0, h - s[3]), s[2], s[3]]),
            _ => {}
        }
        // (another area: a translation is of the one it was made for)
        if self.sel != was { self.tr = None; self.langs = false; }
    }

    pub fn release(&mut self) { self.drag = None; }

    /// the area's picture as it's shown: with its translation while that's on it
    pub fn crop(&self) -> Option<Pixmap> {
        if let Some((px, _)) = self.tr.as_ref().filter(|t| t.shown).and_then(|t| t.img.as_ref()) { return Some(px.clone()); }
        self.crop_plain()
    }

    /// the area cut out of the frozen screen (its pixels: a screen scaled 2× gives twice as many)
    pub fn crop_plain(&self) -> Option<Pixmap> {
        let (f, a) = self.area()?;
        let k = f.px.width() as f32 / f.logical.0.max(1) as f32;
        let (x, y) = ((a[0] * k).round() as i32, (a[1] * k).round() as i32);
        let (w, h) = (((a[2] * k).round() as u32).max(1).min(f.px.width()), ((a[3] * k).round() as u32).max(1).min(f.px.height()));
        let mut out = Pixmap::new(w, h)?;
        crate::draw::blit_over(&mut out.as_mut(), &f.px, -x, -y, None);
        Some(out)
    }

    /// wf-recorder's -g for the area (the layout's logical coordinates), or the whole screen
    pub fn geometry(&self) -> Option<String> {
        let (f, a) = self.area()?;
        Some(format!("{},{} {}x{}", f.at.0 + a[0].round() as i32, f.at.1 + a[1].round() as i32, a[2].round() as i32, a[3].round() as i32))
    }
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
/// a colour at alpha `a` (the selected switch's word: the frame's colour solid, readable on the
/// light pill; at the panel's opacity it was gone under Liquid Glass)
fn alpha_to(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha(a.clamp(0.0, 1.0)); x }

/// Liquid Glass's frosted pane under a pill (device px): the frozen screen behind it blurred, cut
/// to the pill's shape. Its fill is a few per cent there (the glass carries it), and the overlay
/// has none of the menus' glass: the bar was see-through, the dock's icons sharp under its buttons.
/// (shrunk 8 times, blurred, drawn back: cheap enough for every frame of a drag)
fn frost(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, tint: tiny_skia::Color) {
    use tiny_skia::{FilterQuality, Mask};
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((x.floor() as i32).clamp(0, pw), (y.floor() as i32).clamp(0, ph));
    let (x1, y1) = (((x + w).ceil() as i32).clamp(0, pw), ((y + h).ceil() as i32).clamp(0, ph));
    let (rw, rh) = (x1 - x0, y1 - y0);
    if rw <= 0 || rh <= 0 { return; }
    let Some(mut region) = Pixmap::new(rw as u32, rh as u32) else { return };
    {
        let src = pm.as_ref();
        let src = src.data();
        let dst = region.data_mut();
        for row in 0..rh as usize {
            let a = ((y0 as usize + row) * pw as usize + x0 as usize) * 4;
            dst[row * rw as usize * 4..(row + 1) * rw as usize * 4].copy_from_slice(&src[a..a + rw as usize * 4]);
        }
    }
    let k = 8.0;
    let (sw, sh) = (((rw as f32) / k).ceil().max(1.0) as u32, ((rh as f32) / k).ceil().max(1.0) as u32);
    let Some(mut small) = Pixmap::new(sw, sh) else { return };
    small.draw_pixmap(0, 0, region.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(1.0 / k, 1.0 / k), None);
    crate::lock::blur(small.data_mut(), sw as usize, sh as usize, 2, 2);
    // (and toned towards the panels' colour: over a white page the glass was white, and so were the
    // words on it)
    if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, sw as f32, sh as f32) { let mut p = tiny_skia::Paint::default(); p.set_color(alpha_to(tint, 0.58)); small.fill_rect(all, &p, Transform::identity(), None); }
    let Some(mut mask) = Mask::new(pw as u32, ph as u32) else { return };
    crate::draw::pill_mask(&mut mask, x, y, w, h, r);
    pm.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, x0 as f32, y0 as f32), Some(&mask));
}

/// a screen's overlay: its frozen picture, dimmed but for the area; the bar where it belongs
/// a screen's frozen picture at its buffer's size, plain and dimmed: made once, so drawing the
/// area as it's dragged is two copies (the dimmed picture, then the area's rows of the plain one)
pub struct Base { pub w: u32, pub h: u32, lit: Vec<u8>, dim: Vec<u8> }

impl Base {
    pub fn new(cap: &Cap, name: &str, w: u32, h: u32) -> Option<Base> {
        Base::of(cap.frozen.iter().find(|f| f.name == name)?, w, h)
    }

    /// from one frozen screen (made on the thread that read the screens: made at the first
    /// draw, it held the shell some 20 ms for a 1440p screen as the menu opened)
    pub fn of(f: &Frozen, w: u32, h: u32) -> Option<Base> {
        // (the frozen picture is red, green, blue; the screen's buffer blue, green, red: shown as
        // it was, red and blue were the wrong way round under the capture)
        let mut lit = if f.px.width() == w && f.px.height() == h { f.px.data().to_vec() } else {
            let mut px = Pixmap::new(w, h)?;
            px.fill(tiny_skia::Color::BLACK);
            let k = w as f32 / f.px.width() as f32;
            px.draw_pixmap(0, 0, f.px.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k), None);
            px.take()
        };
        for p in lit.chunks_exact_mut(4) { p.swap(0, 2); }
        // (black at half over it: every channel halved, the picture being opaque)
        let mut dim = lit.clone();
        for p in dim.chunks_exact_mut(4) { p[0] /= 2; p[1] /= 2; p[2] /= 2; }
        Some(Base { w, h, lit, dim })
    }
}

/// what a picture of the overlay drew over the frozen screen (logical boxes): the area with its
/// edge, corners and size; the bar with its hint. Between two pictures only these change, so only
/// they are sent as changed: each move of the area sent the whole screen (15 MB at 1440p), and
/// the compositor took all of it in again on every frame of the drag
#[derive(Clone, Debug, PartialEq)]
pub struct Marks {
    /// the whole screen changed (the whole screen picked, a translation over the area, the
    /// list of languages): no boxes
    pub all: bool,
    pub over: Vec<[f32; 4]>,
    pub bar: Option<[f32; 4]>,
    /// what the bar shows (its buttons lit, which is picked): another, and the bar is sent again
    pub bar_key: String,
}

impl Marks {
    /// the boxes (buffer pixels, x y w h) that differ between the picture marked `was` and this
    /// one; None: all of it
    pub fn changed(was: Option<&Marks>, now: &Marks, s: f32, w: u32, h: u32) -> Option<Vec<[i32; 4]>> {
        let was = was?;
        if was.all || now.all { return None; }
        let meets = |a: &[f32; 4], b: &[f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
        let mut boxes: Vec<[f32; 4]> = was.over.iter().chain(now.over.iter()).copied().collect();
        // (the bar again when it shows something else, moved screens, or the area is under it:
        // its glass is the picture under it, blurred)
        let under = |b: &Option<[f32; 4]>| b.is_some_and(|b| boxes.iter().any(|o| meets(o, &b)));
        if was.bar != now.bar || was.bar_key != now.bar_key || under(&was.bar) || under(&now.bar) {
            boxes.extend(was.bar.iter().chain(now.bar.iter()).copied());
        }
        // (one place for a box that's in both)
        let mut seen: Vec<[f32; 4]> = Vec::new();
        boxes.retain(|b| { let new = !seen.contains(b); if new { seen.push(*b); } new });
        Some(boxes.iter().filter_map(|b| {
            let (x0, y0) = (((b[0] * s).floor() as i32).clamp(0, w as i32), ((b[1] * s).floor() as i32).clamp(0, h as i32));
            let (x1, y1) = ((((b[0] + b[2]) * s).ceil() as i32).clamp(0, w as i32), (((b[1] + b[3]) * s).ceil() as i32).clamp(0, h as i32));
            (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
        }).collect())
    }
}

impl Cap {
    /// what a screen shows, as text: the same text, the same picture (nothing to draw again)
    pub fn state_for(&self, name: &str) -> String {
        let here = self.screen == name;
        let bar_here = if self.screen.is_empty() { self.focused == name } else { here };
        if !here && !bar_here { return "idle".into(); }
        let tr = self.tr.as_ref().map(|t| format!("{} {:?} {} {} {}", t.id, t.state, t.shown, t.to, if t.moving() { t.since.elapsed().as_millis() } else { 0 }));
        format!("{here} {bar_here} {:?} {:?} {:?} {:?} {:?} {} {} {tr:?} {} {} {}", self.sel, self.mode, self.kind, self.hover, self.drag.is_some(), self.edit, self.screen, self.langs, self.sound, self.mic)
    }
}

/// a picture (blue first) laid on the screen's buffer at `at`, `z` times its size, as strong as `k`
#[allow(clippy::too_many_arguments)]
fn lay(canvas: &mut [u8], w: u32, h: u32, at: (f32, f32), z: f32, px: &[u8], pw: u32, ph: u32, k: f32) {
    let (x0, y0) = (at.0.round() as i32, at.1.round() as i32);
    let (dw, dh) = ((pw as f32 * z).round() as i32, (ph as f32 * z).round() as i32);
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    for y in y0.max(0)..(y0 + dh).min(h as i32) {
        let sy = (((y - y0) as f32 + 0.5) / z) as u32;
        let from = (sy.min(ph - 1) * pw * 4) as usize;
        let row = &px[from..from + (pw * 4) as usize];
        let (a, b) = (x0.max(0), (x0 + dw).min(w as i32));
        if a >= b { continue; }
        let o = ((y as u32 * w + a as u32) * 4) as usize;
        let out = &mut canvas[o..o + ((b - a) * 4) as usize];
        if k >= 256 && (z - 1.0).abs() < 0.001 { let i = ((a - x0) * 4) as usize; let n = out.len().min(row.len() - i); out[..n].copy_from_slice(&row[i..i + n]); continue; }
        for (n, d) in out.chunks_exact_mut(4).enumerate() {
            let sx = ((((a - x0) as f32 + n as f32 + 0.5) / z) as u32).min(pw - 1) as usize * 4;
            for c in 0..3 { d[c] = ((row[sx + c] as u32 * k + d[c] as u32 * (256 - k)) >> 8) as u8; }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, cap: &Cap, name: &str, base: Option<&Base>, marks: &mut Marks) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    let here = cap.screen == name;
    let hole = if here { match cap.mode { Mode::Screen => Some([0.0, 0.0, lw, lh]), Mode::Region => cap.sel } } else { None };
    *marks = Marks { all: base.is_none_or(|b| b.dim.len() != canvas.len()) || cap.langs || (here && (cap.mode == Mode::Screen || cap.tr.is_some())), over: Vec::new(), bar: None, bar_key: String::new() };
    // (the area with its edge, its corners (7 px round them) and its waves)
    if let Some(r) = hole.filter(|r| r[2] > 0.0 && r[3] > 0.0) { marks.over.push([r[0] - 12.0, r[1] - 12.0, r[2] + 24.0, r[3] + 24.0]); }
    // the frozen picture dimmed, and the area as it was (rows copied: no blending)
    match base {
        Some(b) if b.dim.len() == canvas.len() => {
            canvas.copy_from_slice(&b.dim);
            if let Some(r) = hole.filter(|r| r[2] > 0.0 && r[3] > 0.0) {
                let (x0, y0) = (((r[0] * s).floor().max(0.0) as usize).min(w as usize), ((r[1] * s).floor().max(0.0) as usize).min(h as usize));
                let (x1, y1) = ((((r[0] + r[2]) * s).ceil() as usize).min(w as usize), (((r[1] + r[3]) * s).ceil() as usize).min(h as usize));
                for y in y0..y1 { let a = (y * w as usize + x0) * 4; let z = (y * w as usize + x1) * 4; canvas[a..z].copy_from_slice(&b.lit[a..z]); }
            }
        }
        _ => canvas.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255])),
    }
    // its translation over it, coming in (and the other way when the picture as it was is asked for)
    if let Some((tr, (img, bgr))) = cap.tr.as_ref().filter(|_| here).and_then(|t| Some((t, t.img.as_ref()?))) {
        let k = if tr.shown { tr.k() } else { 1.0 - tr.k() };
        let ks = cap.frozen.iter().find(|f| f.name == name).map_or(s, |f| f.px.width() as f32 / f.logical.0.max(1) as f32);
        if let Some(a) = hole.filter(|_| k > 0.0) { lay(canvas, w, h, (a[0] * s, a[1] * s), s / ks, bgr, img.width(), img.height(), k); }
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = &p.colors;
    let (accent, text, sub) = (c.accent, c.text, c.m("on_surface_variant", (160, 160, 160), 1.0));
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let frame = c.frame();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let ring = alpha(text, 0.14);
    // the area's edge and size (the dimming is in the picture already)
    match hole {
        Some(r) if r[2] > 0.0 && r[3] > 0.0 => {
            if cap.mode == Mode::Region {
                // its edge in the accent (waving with wavy lines on), its corners to drag, its size
                crate::draw::frame_line(&mut pm, r[0] * s, r[1] * s, r[2] * s, r[3] * s, 2.0 * s, s, accent);
                if cap.drag.is_none() {
                    for (cx, cy) in [(r[0], r[1]), (r[0] + r[2], r[1]), (r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])] {
                        Painter::pill(&mut pm, (cx - 7.0) * s, (cy - 7.0) * s, 14.0 * s, 14.0 * s, 7.0 * s, on_accent);
                        Painter::pill(&mut pm, (cx - 5.0) * s, (cy - 5.0) * s, 10.0 * s, 10.0 * s, 5.0 * s, accent);
                    }
                }
                let t = format!("{} × {}", r[2].round(), r[3].round());
                let tw = p.width(&t, 11.0 * s) / s + 16.0;
                let ty = if r[1] > 34.0 { r[1] - 30.0 } else { r[1] + r[3] + 6.0 };
                marks.over.push([r[0] - 2.0, ty - 2.0, tw + 4.0, 28.0]);
                if crate::draw::look().liquid { frost(&mut pm, r[0] * s, ty * s, tw * s, 24.0 * s, 12.0 * s, frame); }
                Painter::pill(&mut pm, r[0] * s, ty * s, tw * s, 24.0 * s, 12.0 * s, frame);
                p.text_k(&mut pm, &t, (r[0] + 8.0) * s, (ty + 12.0) * s, 11.0 * s, text, 5);
            } else {
                Painter::pill(&mut pm, 0.0, 0.0, lw * s, 3.0 * s, 0.0, accent);
                Painter::pill(&mut pm, 0.0, (lh - 3.0) * s, lw * s, 3.0 * s, 0.0, accent);
            }
        }
        _ => {}
    }
    // (being read: a band of light going down it)
    if let (Some(r), Some(t)) = (hole, cap.tr.as_ref().filter(|t| matches!(t.state, TrState::Busy(_)) && crate::draw::animations_on())) {
        let turn = (t.since.elapsed().as_secs_f32() / 1.5).fract();
        let band = (r[3] * 0.3).clamp(12.0, 90.0);
        let top = r[1] - band + (r[3] + band) * turn;
        let n = 24;
        for i in 0..n {
            let (a, b) = (top + band * i as f32 / n as f32, top + band * (i + 1) as f32 / n as f32);
            let (a, b) = (a.max(r[1]), b.min(r[1] + r[3]));
            if b > a { let k = (i as f32 + 0.5) / n as f32; Painter::pill_plain(&mut pm, r[0] * s, (a * s).round(), r[2] * s, (b * s).round() - (a * s).round(), 0.0, alpha(accent, 0.34 * k * k)); }
        }
    }
    // the bar: on the area's screen, else the focused one
    let bar_here = if cap.screen.is_empty() { cap.focused == name } else { here };
    if !bar_here { return hits; }
    let photo = cap.kind == Kind::Photo;
    let tools: Vec<(Hit, &str, &str, &str, bool)> = if photo {
        let on = |t: &str| cap.tools.iter().any(|x| x == t);
        let mut t = vec![(Hit::Save, "save", "Save", if cap.edit { "" } else { "Enter" }, !cap.edit)];
        if on("copy") { t.push((Hit::Copy, "content_copy", "Copy", "Ctrl+C", false)); }
        // (opened to edit: Edit is there, whatever the setting)
        if on("edit") || cap.edit { t.push((Hit::Edit, "edit", "Edit", if cap.edit { "Enter" } else { "E" }, cap.edit)); }
        if on("pin") { t.push((Hit::Pin, "push_pin", "Pin", "P", false)); }
        let reads = cfg!(feature = "reader") || which("tesseract");
        let done = cap.tr.as_ref().is_some_and(|t| t.state == TrState::Done);
        if done {
            t.push((Hit::Text, "content_paste", if cap.tr.as_ref().is_some_and(|t| t.shown) { "Copy translation" } else { "Copy text" }, "T", false));
            t.push(if cap.tr.as_ref().is_some_and(|t| t.shown) { (Hit::Flip, "image", "Original", "O", false) } else { (Hit::Flip, "translate", "Translation", "O", false) });
            t.push((Hit::Langs, "language", "Language", "L", false));
        }
        if !done && on("text") && reads { t.push((Hit::Text, "document_scanner", "Text", "T", false)); }
        if !done && on("translate") && reads { t.push((Hit::Translate, "translate", "Translate", "L", false)); }
        if !done && on("qr") && which("zbarimg") { t.push((Hit::Qr, "qr_code_scanner", "QR code", "Q", false)); }
        t
    } else { vec![(Hit::Record, "radio_button_checked", "Record", "Enter", true), (Hit::Sound, if cap.sound { "volume_up" } else { "volume_off" }, "PC sound", "S", false), (Hit::Mic, if cap.mic { "mic" } else { "mic_off" }, "Microphone", "M", false)] };
    let seg_w = 200.0;
    let tool_ws: Vec<f32> = tools.iter().map(|t| (p.width(t.2, 11.0 * s) / s + 20.0).max(64.0)).collect();
    let bw = 10.0 + seg_w + 14.0 + 1.0 + 10.0 + tool_ws.iter().sum::<f32>() + 6.0 * tools.len() as f32 + 10.0 + 1.0 + 10.0 + 46.0 + 10.0;
    let bh = 78.0;
    let (bx, by) = ((lw - bw) / 2.0, lh - 36.0 - bh);
    // (the bar and the hint over it, across the screen: the hint's width goes with what it says)
    marks.bar = Some([0.0, by - 44.0, lw, bh + 48.0]);
    marks.bar_key = format!("{:?} {:?} {:?} {} {} {} {} {} {}", cap.hover, cap.kind, cap.mode, cap.has_sel(), cap.screen, cap.edit, cap.tools.join(","), cap.sound, cap.mic);
    let glassy = crate::draw::look().liquid;
    if glassy { frost(&mut pm, bx * s, by * s, bw * s, bh * s, 20.0 * s, frame); }
    Painter::pill(&mut pm, bx * s, by * s, bw * s, bh * s, 20.0 * s, frame);
    // the hint over it
    // (while it's translated: how that goes, or from what to what)
    let said = cap.tr.as_ref().map(|t| match &t.state {
        TrState::Busy(n) => n.clone(),
        TrState::Failed(n) => format!("{n}   ·   {}", crate::i18n::tr("Esc to go back")),
        TrState::Done if t.from == t.to => format!("{}   ·   {}", crate::i18n::trf("Already in {}", &[&crate::translate::name(&t.to)]), crate::i18n::tr("Esc to go back")),
        TrState::Done => format!("{} → {}   ·   {}", if t.from.is_empty() { "?".into() } else { crate::translate::name(&t.from) }, crate::translate::name(&t.to), crate::i18n::tr("Esc to go back")),
    });
    let busy = cap.tr.as_ref().is_some_and(|t| matches!(t.state, TrState::Busy(_)));
    let hint = said.as_deref().unwrap_or(if cap.mode == Mode::Screen { "Click a screen   ·   F for an area   ·   Esc to cancel" } else { "Drag to pick an area   ·   F for the whole screen   ·   Esc to cancel" });
    let turn = if busy { 20.0 } else { 0.0 };
    let hw = p.width(hint, 11.5 * s) / s + 24.0 + turn;
    if glassy { frost(&mut pm, ((lw - hw) / 2.0) * s, (by - 40.0) * s, hw * s, 30.0 * s, 15.0 * s, frame); }
    Painter::pill(&mut pm, ((lw - hw) / 2.0) * s, (by - 40.0) * s, hw * s, 30.0 * s, 15.0 * s, frame);
    p.text_k(&mut pm, hint, ((lw - hw) / 2.0 + 12.0 + turn) * s, (by - 25.0) * s, 11.5 * s, text, 0);
    if busy {
        // (a dot of light going round)
        let at = cap.tr.as_ref().filter(|_| !crate::draw::still()).map_or(0.0, |t| t.since.elapsed().as_secs_f32() * 1.1);
        for i in 0..8 {
            let a = i as f32 / 8.0 * std::f32::consts::TAU;
            let k = 1.0 - (at - i as f32 / 8.0).rem_euclid(1.0);
            let (cx, cy) = ((lw - hw) / 2.0 + 18.0 + a.sin() * 5.5, by - 25.0 - a.cos() * 5.5);
            Painter::pill_plain(&mut pm, (cx - 1.4) * s, (cy - 1.4) * s, 2.8 * s, 2.8 * s, 1.4 * s, alpha(accent, 0.2 + 0.8 * k * k));
        }
    }
    // photo / video, an area / a screen
    let mut x = bx + 10.0;
    for (row, opts) in [(0usize, [(Hit::Photo, "Photo", photo), (Hit::Video, "Video", !photo)]), (1, [(Hit::Region, "Area", cap.mode == Mode::Region), (Hit::Screen, "Screen", cap.mode == Mode::Screen)])] {
        let sy = by + 7.0 + row as f32 * 34.0;
        Painter::pill(&mut pm, x * s, sy * s, seg_w * s, 30.0 * s, 9.0 * s, high);
        for (i, (hit, label, on)) in opts.iter().enumerate() {
            let ox = x + 3.0 + i as f32 * (seg_w - 6.0) / 2.0;
            let ow = (seg_w - 6.0) / 2.0;
            if *on { Painter::pill(&mut pm, ox * s, (sy + 3.0) * s, ow * s, 24.0 * s, 7.0 * s, text); }
            else if cap.hover == Some(*hit) { Painter::pill(&mut pm, ox * s, (sy + 3.0) * s, ow * s, 24.0 * s, 7.0 * s, alpha(text, 0.12)); }
            let tw = p.width(label, 11.5 * s) / s;
            p.text_k(&mut pm, label, (ox + (ow - tw) / 2.0) * s, (sy + 15.0) * s, 11.5 * s, if *on { alpha_to(frame, 1.0) } else { text }, if *on { 5 } else { 0 });
            hits.push((ox, sy + 3.0, ow, 24.0, *hit));
        }
    }
    x += seg_w + 14.0;
    Painter::pill(&mut pm, x * s, (by + 14.0) * s, 1.0 * s, 50.0 * s, 0.0, ring);
    x += 11.0;
    let live = cap.has_sel() || cap.mode == Mode::Screen && !cap.screen.is_empty();
    for ((hit, icon, label, key, primary), tw) in tools.iter().zip(&tool_ws) {
        let ty = by + 10.0;
        // (the sound and the microphone: switches, there before an area is. On: filled)
        let switch = match hit { Hit::Sound => Some(cap.sound), Hit::Mic => Some(cap.mic), _ => None };
        let live = live || switch.is_some();
        let col_bg = if *primary { accent } else if switch == Some(true) { if cap.hover == Some(*hit) { alpha(text, 0.24) } else { alpha(text, 0.15) } } else if cap.hover == Some(*hit) && live { high } else { tiny_skia::Color::TRANSPARENT };
        Painter::pill(&mut pm, x * s, ty * s, tw * s, 58.0 * s, 14.0 * s, if live { col_bg } else { alpha(col_bg, 0.4) });
        let fg = if *primary { on_accent } else if switch == Some(false) { sub } else { text };
        let fg = if live { fg } else { alpha(fg, 0.4) };
        glyph_f(p, &mut pm, icon, x + tw / 2.0, ty + 16.0, 21.0, fg, s, *primary || switch == Some(true));
        let lw2 = p.width(label, 11.0 * s) / s;
        p.text_k(&mut pm, label, (x + (tw - lw2) / 2.0) * s, (ty + 36.0) * s, 11.0 * s, fg, if *primary { 5 } else { 0 });
        if !key.is_empty() {
            let kw = p.width(key, 9.5 * s) / s;
            p.text_k(&mut pm, key, (x + (tw - kw) / 2.0) * s, (ty + 49.0) * s, 9.5 * s, if *primary { alpha(on_accent, 0.7) } else { sub }, 0);
        }
        hits.push((x, ty, *tw, 58.0, *hit));
        x += tw + 6.0;
    }
    x += 4.0;
    Painter::pill(&mut pm, x * s, (by + 14.0) * s, 1.0 * s, 50.0 * s, 0.0, ring);
    x += 11.0;
    Painter::pill(&mut pm, x * s, (by + 16.0) * s, 46.0 * s, 46.0 * s, 23.0 * s, if cap.hover == Some(Hit::Close) { high } else { tiny_skia::Color::TRANSPARENT });
    glyph_f(p, &mut pm, "close", x + 23.0, by + 39.0, 22.0, text, s, false);
    hits.push((x, by + 16.0, 46.0, 46.0, Hit::Close));
    if cap.langs { lang_list(p, &mut pm, s, (lw, by), cap, &mut hits); }
    hits
}

/// the languages to translate to, over the bar: four columns, the one in use filled
fn lang_list(p: &mut Painter, pm: &mut PixmapMut, s: f32, (lw, by): (f32, f32), cap: &Cap, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let c = &p.colors;
    let (accent, text, frame) = (c.accent, c.text, c.frame());
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let cols = ((lw - 60.0) / 160.0).floor().clamp(2.0, 5.0) as usize;
    let n = crate::translate::TO.len();
    let per = n.div_ceil(cols);
    let (cw, ch) = (152.0, if by > per as f32 * 32.0 + 90.0 { 32.0 } else { 26.0 });
    let (w, h) = (cols as f32 * cw + 20.0, per as f32 * ch + 20.0);
    let (x0, y0) = ((lw - w) / 2.0, (by - 52.0 - h).max(8.0));
    if crate::draw::look().liquid { frost(pm, x0 * s, y0 * s, w * s, h * s, 18.0 * s, frame); }
    Painter::pill(pm, x0 * s, y0 * s, w * s, h * s, 18.0 * s, frame);
    let now = cap.tr.as_ref().map(|t| t.to.clone()).unwrap_or_default();
    // (put first: found before the area and the bar under it, the gaps between its rows too)
    let mut mine = Vec::new();
    for (i, l) in crate::translate::TO.iter().enumerate() {
        let (x, y) = (x0 + 10.0 + (i / per) as f32 * cw, y0 + 10.0 + (i % per) as f32 * ch);
        let on = l.0 == now;
        if on { Painter::pill(pm, (x + 1.0) * s, (y + 1.0) * s, (cw - 2.0) * s, (ch - 2.0) * s, 9.0 * s, accent); }
        else if cap.hover == Some(Hit::To(i)) { Painter::pill(pm, (x + 1.0) * s, (y + 1.0) * s, (cw - 2.0) * s, (ch - 2.0) * s, 9.0 * s, alpha(text, 0.12)); }
        crate::i18n::as_it_is(|| p.text_k(pm, l.1, (x + 12.0) * s, (y + ch / 2.0) * s, 12.0 * s, if on { on_accent } else { text }, if on { 5 } else { 0 }));
        mine.push((x, y, cw, ch, Hit::To(i)));
    }
    mine.push((x0, y0, w, h, Hit::Nothing));
    hits.splice(0..0, mine);
}

fn which(cmd: &str) -> bool {
    use std::sync::OnceLock;
    static TESS: OnceLock<bool> = OnceLock::new();
    static ZBAR: OnceLock<bool> = OnceLock::new();
    let look = || Command::new("sh").args(["-c", &format!("command -v {cmd}")]).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
    match cmd { "tesseract" => *TESS.get_or_init(look), "zbarimg" => *ZBAR.get_or_init(look), _ => look() }
}

/// words copied (the translation), said by a notification
pub fn copy_words(t: String) {
    std::thread::spawn(move || {
        let ok = Command::new("sh").args(["-c", "printf '%s' \"$1\" | wl-copy", "_", &t]).status().is_ok_and(|s| s.success());
        let (title, icon) = if ok { ("Text copied", "document-scanner") } else { ("Couldn't copy the text", "dialog-error") };
        crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", icon, "--", title, &crate::secure::cap(t, 160)]).spawn());
    });
}

/// where screenshots go (niri's screenshot-path's folder, else Screenshots in your Pictures folder,
/// as this system names it), and the format
pub fn folder() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    // (mango, DriftWM: Monolith's own setting, Settings → Capture)
    if crate::mango::here() || crate::drift::here() || crate::sway::here() || crate::umbriel::here() {
        let d = crate::settings::get("capture.folder").as_str().unwrap_or("").trim().to_string();
        let d = if d.is_empty() { crate::deskicons::user_dir("PICTURES", "Pictures").join("Screenshots").to_string_lossy().to_string() } else { d };
        return if let Some(r) = d.strip_prefix('~') { format!("{home}{r}") } else { d };
    }
    let p = crate::prefs::niri_read(&["-|screenshot-path".to_string()]).get("-|screenshot-path").and_then(|x| x.as_str()).map(|x| x.trim_matches('"').to_string()).unwrap_or_default();
    let d = std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| crate::deskicons::user_dir("PICTURES", "Pictures").join("Screenshots").to_string_lossy().to_string());
    if let Some(r) = d.strip_prefix('~') { format!("{home}{r}") } else { d }
}

/// a screenshot done: for its card in the corner (shotprev.rs)
pub struct Done { pub file: String, pub screen: String, pub saved: bool, pub thumb: Option<Pixmap> }
/// where a finished shot is told to the shell (set at its start)
pub static DONE: std::sync::OnceLock<std::sync::Mutex<calloop::channel::Sender<Done>>> = std::sync::OnceLock::new();

/// the picture small, for the card (640 × 360 at most, as the shell loaded it)
fn thumb(shot: &Pixmap) -> Option<Pixmap> {
    let k = (640.0 / shot.width() as f32).min(360.0 / shot.height() as f32).min(1.0);
    let (w, h) = (((shot.width() as f32 * k).round() as u32).max(1), ((shot.height() as f32 * k).round() as u32).max(1));
    let mut out = Pixmap::new(w, h)?;
    out.draw_pixmap(0, 0, shot.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(k, k), None);
    // (shown, never saved: in the buffers' order, blue first)
    for px in out.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
    Some(out)
}

/// where a picture to edit is handed to the shell (its own editor; set at its start): (file, where Save puts it)
pub static EDIT: std::sync::OnceLock<std::sync::Mutex<calloop::channel::Sender<(String, String)>>> = std::sync::OnceLock::new();

/// whether pictures are edited in Monolith's own editor (Settings → Screenshots → Editor)
fn own_editor() -> bool { !matches!(crate::prefs::load()["capture"]["editor"].as_str(), Some("satty" | "swappy")) }

/// a name not taken yet: the one given, else "… (2).png", "… (3).png": two shots in the same
/// second had the same name, and the second was written over the first (#32)
pub fn free_name(path: String) -> String {
    let p = std::path::Path::new(&path);
    if !p.exists() && !p.is_symlink() { return path; }
    let (stem, ext) = (p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    (2..10_000).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|c| !c.exists() && !c.is_symlink()).map(|c| c.to_string_lossy().to_string()).unwrap_or(path)
}

/// where an edited shot goes when nothing says: a new file next to the screenshots, in the format set
fn new_out() -> String {
    let format = crate::prefs::load()["capture"]["format"].as_str().unwrap_or("png").to_string();
    let date = Command::new("date").arg("+%Y%m%d_%H%M%S").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    free_name(format!("{}/Screenshot_{date}.{format}", folder()))
}

/// a file opened in the editor: Monolith's own, or Satty or Swappy when one of them is picked;
/// saved where `out` says (a saved shot: over itself), else next to the screenshots
pub fn edit_file(path: String, out: Option<String>) {
    if own_editor() {
        if let Some(tx) = EDIT.get() { if let Ok(tx) = tx.lock() { if tx.send((path.clone(), out.clone().unwrap_or_else(new_out))).is_ok() { return; } } }
    }
    edit_external(path, out);
}

/// an edited picture copied (the editor's Copy): said by a notification
pub fn copy_edited(shot: Pixmap) {
    std::thread::spawn(move || {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let tmp = crate::secure::runtime_dir().join(format!("monolith-shot-{stamp}.png"));
        let Ok(png) = shot.encode_png() else { return };
        if !crate::secure::write_private(&tmp, &png) { return; }
        let t = tmp.to_string_lossy().to_string();
        // (said copied only when wl-copy took it (#73))
        let ok = Command::new("sh").args(["-c", "wl-copy --type image/png < \"$1\"", "_", &t]).status().is_ok_and(|s| s.success());
        if ok { crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", &t, "Copied", "The edited screenshot is on the clipboard"]).spawn()); }
        else { crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", "Couldn't copy", "The clipboard didn't take it (is wl-clipboard installed?)"]).spawn()); }
    });
}

/// a file opened in Satty or Swappy
pub fn edit_external(path: String, out: Option<String>) {
    std::thread::spawn(move || {
        let v = crate::prefs::load();
        let ed = v["capture"]["editor"].as_str().unwrap_or("builtin").to_string();
        let ed = if ed == "satty" || ed == "swappy" { ed } else if which("satty") { "satty".into() } else { "swappy".into() };
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let date = Command::new("date").arg("+%Y%m%d_%H%M%S").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let out = out.unwrap_or_else(|| free_name(format!("{dir}/Screenshot_{date}_edited.png")));
        let _ = if ed == "satty" { Command::new("satty").args(["--filename", &path, "--output-filename", &out, "--copy-command", "wl-copy", "--early-exit"]).status() }
            else { Command::new("swappy").args(["-f", &path, "-o", &out]).status() };
        // (a pin's copy made for the editor: gone once the editor is (#198))
        if std::path::Path::new(&path).file_name().is_some_and(|n| n.to_string_lossy().starts_with("monolith-pin-")) { let _ = std::fs::remove_file(&path); }
    });
}

/// what's done with the picture: saved (as png, or the format set: magick), copied, edited (Satty
/// or Swappy), its text or QR code read and copied. On a thread; said by notification
pub fn finish(shot: Pixmap, action: Hit, screen: String) { finish_to(shot, action, screen, None) }

/// the same, saved to `to` when it's given (an edited shot goes where it was to go)
pub fn finish_to(shot: Pixmap, action: Hit, screen: String, to: Option<String>) { finish_with(shot, action, screen, to.map(|t| (t, false)), None) }

/// the editor's Save, told back how it went: the editor stays open till its picture is saved, and
/// stays for another try when it couldn't be (#71: it closed first, and a failed save lost the work)
/// Which editor asked goes with it, and the file it went to (None: not saved): a save that took a
/// while closed the next screenshot's editor, with its drawing (#842)
pub type Saved = (u64, Option<String>);
pub static SAVED: std::sync::OnceLock<std::sync::Mutex<calloop::channel::Sender<Saved>>> = std::sync::OnceLock::new();
fn tell_saved(s: Saved) { if let Some(tx) = SAVED.get() { if let Ok(tx) = tx.lock() { let _ = tx.send(s); } } }
/// `over`: `out` is the picture that was edited, written over
pub fn finish_edited(shot: Pixmap, screen: String, out: String, over: bool, id: u64) { finish_with(shot, Hit::Save, screen, Some((out, over)), Some(id)) }

/// a file of its own for a new picture: the name given, or the next free one, taken as it's
/// written. Looked for earlier (the editor opened), two shots of one second got the same name, and
/// the one saved last went over the other (#844)
fn own_file(path: &str) -> Option<String> {
    for _ in 0..50 {
        let p = free_name(path.to_string());
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Some(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
    }
    None
}

/// the picture at `png` written to `out` (made what its ending says): whole or not at all, the
/// file that was there kept when it can't be
fn put_picture(png: &str, out: &str, quality: u64) -> bool {
    let out = std::fs::canonicalize(out).unwrap_or_else(|_| out.into());
    let ext = out.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = out.with_file_name(format!(".{}.part.{ext}", out.file_stem().unwrap_or_default().to_string_lossy()));
    let ok = if ext == "png" { std::fs::copy(png, &tmp).is_ok() } else { Command::new("magick").arg(png).args(["-quality", &quality.to_string()]).arg(&tmp).status().is_ok_and(|s| s.success()) };
    if ok && std::fs::rename(&tmp, &out).is_ok() { return true; }
    let _ = std::fs::remove_file(&tmp);
    false
}

fn finish_with(shot: Pixmap, action: Hit, screen: String, to: Option<(String, bool)>, tell: Option<u64>) {
    std::thread::spawn(move || {
        let run_dir = crate::secure::runtime_dir();
        // (yesterday's shots go: a copied one is kept a day for its card and for pins)
        if let Ok(rd) = std::fs::read_dir(&run_dir) {
            for e in rd.flatten() {
                if { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("monolith-shot-") || n.starts_with("monolith-pin-") } && e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86400) { let _ = std::fs::remove_file(e.path()); }
            }
        }
        // (presenting: no card with the picture, and nothing on the clipboard that wasn't asked for)
        let presenting = crate::notify::presenting();
        let preview = crate::shotprev::on() && !presenting;
        // the card in the corner (Settings → Screenshots → Preview), or a notification
        let card = |file: &str, saved: bool, shot: &Pixmap| {
            if let Some(tx) = DONE.get() { if let Ok(tx) = tx.lock() { let _ = tx.send(Done { file: file.to_string(), screen: screen.clone(), saved, thumb: thumb(shot) }); } }
        };
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let tmp = run_dir.join(format!("monolith-shot-{stamp}.png"));
        let failed = |what: &str| {
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", "Couldn't save the screenshot", what]).spawn());
            if let Some(id) = tell { tell_saved((id, None)); }
        };
        let Ok(png) = shot.encode_png() else { failed("It couldn't be made into a PNG"); return };
        if !crate::secure::write_private(&tmp, &png) { failed("No room for it in the runtime folder"); return; }
        let t = tmp.to_string_lossy().to_string();
        let v = crate::prefs::load();
        let format = v["capture"]["format"].as_str().unwrap_or("png").to_string();
        let quality = v["capture"]["quality"].as_u64().unwrap_or(92);
        let copy_on_save = v["capture"]["copyOnSave"].as_bool() != Some(false) && !presenting;
        let dir = folder();
        let date = Command::new("date").arg("+%Y%m%d_%H%M%S").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let (out, over) = to.unwrap_or_else(|| (free_name(format!("{dir}/Screenshot_{date}.{format}")), false));
        let dir = std::path::Path::new(&out).parent().map(|d| d.to_string_lossy().to_string()).unwrap_or(dir);
        let notify = |title: &str, body: &str, icon: &str| { crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", icon, "--", title, body]).spawn()); };
        // (whether the clipboard took it: copies are said only when they happened (#73))
        let copy = |f: &str| Command::new("sh").args(["-c", "wl-copy --type image/png < \"$1\"", "_", f]).status().is_ok_and(|s| s.success());
        let text_copy = |t: &str| Command::new("sh").args(["-c", "printf '%s' \"$1\" | wl-copy", "_", t]).status().is_ok_and(|s| s.success());
        match action {
            Hit::Save => {
                let _ = std::fs::create_dir_all(&dir);
                let mine = if over { Some(out.clone()) } else { own_file(&out) };
                let mut ok = mine.as_ref().is_some_and(|o| put_picture(&t, o, quality));
                // (the name taken for it, given back)
                if let (false, false, Some(o)) = (ok, over, &mine) { let _ = std::fs::remove_file(o); }
                let mut out = mine.unwrap_or(out);
                // (JPEG and WebP are made by ImageMagick: without it the picture was lost. As a PNG then)
                if !ok && !over && !out.ends_with(".png") {
                    if let Some(o) = own_file(&std::path::Path::new(&out).with_extension("png").to_string_lossy()) {
                        ok = put_picture(&t, &o, quality);
                        if ok { out = o; } else { let _ = std::fs::remove_file(&o); }
                    }
                }
                if ok {
                    let copied = copy_on_save && copy(&t);
                    let home = std::env::var("HOME").unwrap_or_default();
                    if preview { card(&out, true, &shot); }
                    else { notify("Screenshot saved", &format!("{}{}", if copied { crate::i18n::tr("Copied too.").to_string() + " " } else if copy_on_save { crate::i18n::tr("Not copied: the clipboard didn't take it.").to_string() + " " } else { String::new() }, crate::i18n::trf("In {}", &[&dir.replacen(&home, "~", 1)])), &out); }
                } else { notify("Couldn't save the screenshot", &dir, "dialog-error"); }
                if let Some(id) = tell { tell_saved((id, ok.then_some(out))); }
            }
            // (its file's kept: the card edits, pins and copies it)
            Hit::Copy => {
                if !copy(&t) { notify("Couldn't copy the screenshot", "The clipboard didn't take it (is wl-clipboard installed?)", "dialog-error"); return; }
                if preview { card(&t, false, &shot); return; }
                notify("Screenshot copied", "", &t);
            }
            // (Monolith's own editor: the picture's kept for it)
            Hit::Edit if own_editor() => { edit_file(t.clone(), Some(out)); return; }
            Hit::Edit => {
                let _ = std::fs::create_dir_all(&dir);
                let ed = v["capture"]["editor"].as_str().unwrap_or("builtin").to_string();
                let ed = if ed == "satty" || ed == "swappy" { ed } else if which("satty") { "satty".into() } else { "swappy".into() };
                let _ = if ed == "satty" { Command::new("satty").args(["--filename", &t, "--output-filename", &out, "--copy-command", "wl-copy", "--early-exit"]).status() }
                    else { Command::new("swappy").args(["-f", &t, "-o", &out]).status() };
            }
            Hit::Text => {
                // (the first time, the reader is fetched: said, as it takes a moment)
                let told = std::cell::Cell::new(false);
                let say = |_: u32, all: u32| if !told.replace(true) { notify("Getting the text reader", &crate::i18n::trf("{} MB, only this once. The text is copied when it's read", &[&all]), "document-scanner"); };
                match crate::reader::read_more(&shot, &say) {
                    Err(why) => notify("Couldn't read the text", &crate::secure::cap(why, 160), "dialog-error"),
                    Ok((l, _)) if l.is_empty() => notify("No text found", "", "document-scanner"),
                    Ok((l, left)) => {
                        let o = crate::translate::plain(&l);
                        // (the languages it wasn't sure of and couldn't fetch a reader for are said (#960))
                        let title = if left.is_empty() { "Text copied".to_string() } else { crate::i18n::trf("Text copied. Couldn't fetch the reader for {}", &[&left.iter().map(|n| crate::i18n::tr(n)).collect::<Vec<_>>().join(", ")]) };
                        if text_copy(&o) { notify(&title, &crate::secure::cap(o, 160), "document-scanner"); }
                        else { notify("Couldn't copy the text", &crate::secure::cap(o, 160), "dialog-error"); }
                    }
                }
            }
            Hit::Qr => {
                // (zbarimg: 4 is "none found"; any other failure is said (#74))
                let r = Command::new("zbarimg").args(["-q", "--raw", &t]).stderr(Stdio::piped()).output();
                let why = match &r { Err(_) => Some("zbarimg isn't installed".to_string()), Ok(o) if !o.status.success() && o.status.code() != Some(4) => Some(String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it failed").trim().to_string()), _ => None };
                let o = r.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
                if let Some(why) = why { notify("Couldn't read the QR code", &crate::secure::cap(why, 160), "dialog-error"); }
                else if o.trim().is_empty() { notify("No QR code found", "", "qr-code"); }
                else if text_copy(o.trim()) { notify("QR code copied", &crate::secure::cap(o.trim().to_string(), 160), "qr-code"); }
                else { notify("Couldn't copy the QR code", &crate::secure::cap(o.trim().to_string(), 160), "dialog-error"); }
            }
            _ => {}
        }
        let _ = std::fs::remove_file(&tmp);
    });
}

#[cfg(test)]
mod save_tests {
    use super::*;
    /// a recording starts on the whole screen until an area was picked for one
    #[test]
    fn a_recording_starts_on_the_screen_or_on_what_was_picked_last() {
        for (v, want) in [(serde_json::Value::Null, Mode::Screen), ("screen".into(), Mode::Screen), ("area".into(), Mode::Region), (7.into(), Mode::Screen)] { assert_eq!(mode_of(&v), want, "{v}"); }
    }

    /// the PC's sound is recorded till it's switched off, the microphone only once it's switched on
    #[test]
    fn a_recording_hears_the_pc_and_never_the_microphone_unasked() {
        use serde_json::Value::Null;
        for (s, m, want) in [(Null, Null, (true, false)), (false.into(), Null, (false, false)), (Null, true.into(), (true, true)), (1.into(), "yes".into(), (true, false))] { assert_eq!(hears_of(&s, &m), want); }
    }

    #[test]
    fn two_shots_of_one_second_are_two_files() {
        let d = std::env::temp_dir().join(format!("monolith-shots-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |n: &str| d.join(n).to_string_lossy().to_string();
        let (a, b, out) = (at("a"), at("b"), at("Screenshot_1.png"));
        std::fs::write(&a, "first").unwrap();
        std::fs::write(&b, "second").unwrap();
        // (both given the same name when they were opened)
        let (one, two) = (own_file(&out).unwrap(), own_file(&out).unwrap());
        assert!(put_picture(&b, &two, 92) && put_picture(&a, &one, 92));
        assert_ne!(one, two);
        assert_eq!(std::fs::read_to_string(&one).unwrap() + &std::fs::read_to_string(&two).unwrap(), "firstsecond");
        // (a saved one edited: over itself; not written when that fails)
        assert!(put_picture(&b, &one, 92));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "second");
        assert!(!put_picture(&at("gone"), &one, 92));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "second");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 4);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod damage_tests {
    use super::*;

    fn screen(w: u32, h: u32, s: u32) -> Frozen {
        let mut px = Pixmap::new(w * s, h * s).unwrap();
        for (i, p) in px.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % (w * s), i as u32 / (w * s));
            p.copy_from_slice(&[(x * 7 % 251) as u8, (y * 5 % 241) as u8, ((x + y) % 256) as u8, 255]);
        }
        Frozen { name: "A".into(), px, logical: (w, h), at: (0, 0) }
    }

    /// every pixel that differs between two pictures is inside what was said to have changed
    #[test]
    fn only_what_changed_is_sent_and_all_of_it() {
        for s in [1u32, 2] {
            let (lw, lh) = (900u32, 600u32);
            let (w, h) = (lw * s, lh * s);
            let mut cap = Cap { frozen: vec![screen(lw, lh, s)], screen: String::new(), sel: None, kind: Kind::Photo, mode: Mode::Region, edit: false, drag: None, hover: None, focused: "A".into(), tools: vec!["copy".into(), "edit".into(), "pin".into()], tr: None, langs: false, tr_after: false, ticking: false, sound: true, mic: false };
            let base = Base::of(&cap.frozen[0], w, h).unwrap();
            // (as it was: a whole copy, then the swap and halving one pixel at a time)
            let mut lit = cap.frozen[0].px.data().to_vec();
            for p in lit.chunks_exact_mut(4) { p.swap(0, 2); }
            let dim: Vec<u8> = lit.chunks_exact(4).flat_map(|p| [p[0] / 2, p[1] / 2, p[2] / 2, p[3]]).collect();
            assert!(base.lit == lit && base.dim == dim);
            let mut p = Painter::new();
            let steps: Vec<Box<dyn Fn(&mut Cap)>> = vec![
                Box::new(|c| { c.press("A", 100.0, 80.0); }),
                Box::new(|c| { c.motion("A", 300.0, 200.0); }),
                Box::new(|c| { c.motion("A", 420.0, 330.0); }),
                Box::new(|c| { c.release(); }),
                Box::new(|c| { c.hover = Some(Hit::Save); }),
                Box::new(|c| { c.hover = None; c.press("A", 200.0, 150.0); }),
                // (the area moved under the bar and out again)
                Box::new(|c| { c.motion("A", 400.0, 560.0); }),
                Box::new(|c| { c.motion("A", 250.0, 120.0); }),
                Box::new(|c| { c.release(); }),
                Box::new(|c| { c.press("A", 10.0, 10.0); c.motion("A", 40.0, 30.0); c.release(); }),
                Box::new(|c| { c.mode = Mode::Screen; }),
                Box::new(|c| { c.mode = Mode::Region; c.press("A", 500.0, 100.0); c.motion("A", 600.0, 180.0); }),
            ];
            let mut was_px = vec![0u8; (w * h * 4) as usize];
            let mut was_marks = Marks { all: true, over: Vec::new(), bar: None, bar_key: String::new() };
            paint(&mut p, &mut was_px, w, h, s as f32, &cap, "A", Some(&base), &mut was_marks);
            let mut sent: Vec<usize> = Vec::new();
            for (n, step) in steps.iter().enumerate() {
                step(&mut cap);
                let mut now_px = vec![0u8; (w * h * 4) as usize];
                let mut now_marks = Marks { all: true, over: Vec::new(), bar: None, bar_key: String::new() };
                paint(&mut p, &mut now_px, w, h, s as f32, &cap, "A", Some(&base), &mut now_marks);
                if let Some(boxes) = Marks::changed(Some(&was_marks), &now_marks, s as f32, w, h) {
                    let inside = |x: i32, y: i32| boxes.iter().any(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]);
                    for (i, (a, b)) in was_px.chunks_exact(4).zip(now_px.chunks_exact(4)).enumerate() {
                        let (x, y) = ((i as u32 % w) as i32, (i as u32 / w) as i32);
                        assert!(a == b || inside(x, y), "scale {s}, step {n}: ({x}, {y}) changed outside {boxes:?}");
                    }
                    sent.push(boxes.iter().map(|b| (b[2] * b[3]) as usize).sum::<usize>());
                } else {
                    sent.push((w * h) as usize);
                }
                was_px = now_px;
                was_marks = now_marks;
            }
            // (a step of the drag away from the bar: the area's old and new place only, not the
            // bar, nor the whole screen)
            assert!(sent[2] < (w * h) as usize / 4, "scale {s}: {sent:?}");
            // (the whole screen picked: all of it)
            assert_eq!(sent[10], (w * h) as usize);
        }
    }
}
