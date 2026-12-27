//! The virtual keyboard (`monolith keyboard`, the bar's Virtual keyboard module): its keys and where
//! they are, what each types on your own keyboard layout, the held Shift, Ctrl, Alt and AltGr, and its
//! picture. Its window, and the keys it sends to the app in use: oskwin.rs.

use tiny_skia::{Color, PixmapMut};
use xkbcommon::xkb;

use crate::draw::Painter;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum K {
    /// a key as the kernel numbers it (evdev)
    Key(u32),
    Shift, Caps, Ctrl, Alt, AltGr,
    /// the launcher, the next keyboard language, the emojis
    Launcher, Layout, Emoji,
    /// the row over the keys: the F keys shown or not, let go of the edge or back to it, put away; and
    /// where it's held to move it
    Fkeys, Float, Hide, Grip,
    /// its size changed by its edges and corners: on, and done
    Size,
}

/// a key: what it is, and its box (logical)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cap { pub k: K, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

/// as set in Settings (osk.*)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Opts { pub size: f32, /// its keys' height for their width: 1 as made, more is taller
    pub tall: f32, pub fkeys: bool, pub float: bool, pub room: bool }
impl Opts {
    pub fn load() -> Opts {
        let v = crate::settings::current();
        let o = &v["osk"];
        Opts { size: o["size"].as_f64().unwrap_or(1.0).clamp(MIN as f64, MAX as f64) as f32, tall: o["tall"].as_f64().unwrap_or(1.0).clamp(0.4, 2.5) as f32, fkeys: o["fkeys"].as_bool() == Some(true), float: o["float"].as_bool() == Some(true), room: o["room"].as_bool() != Some(false) }
    }
}

const U: f32 = 54.0;
const KH: f32 = 48.0;
const GAP: f32 = 6.0;
const TOP: f32 = 30.0;
const R: f32 = 22.0;
const MIN: f32 = 0.5;
const MAX: f32 = 2.5;

fn rows(o: &Opts) -> f32 { if o.fkeys { 6.0 } else { 5.0 } }

/// how much of their full size its keys are drawn at on this screen, across and down (never past its
/// sides nor over most of its height, however big it's set)
fn scales(o: &Opts, screen: (f32, f32)) -> (f32, f32) {
    let across = o.size.clamp(MIN, MAX).min((screen.0 - 24.0).max(200.0) / (15.0 * U + 2.0 * 16.0));
    let most = (screen.1 * 0.8 / (TOP + rows(o) * (KH + GAP) + 28.0)).max(0.4);
    (across, (across * o.tall).clamp(MIN * 0.8, MAX).min(most))
}
/// the size of what's on the keys and between them: the smaller of the two
pub fn scale(o: &Opts, screen: (f32, f32)) -> f32 { let (a, b) = scales(o, screen); a.min(b) }

/// set so that it's as near this size as it can be (its edge dragged there)
pub fn fitted(o: &Opts, screen: (f32, f32), want: (f32, f32)) -> Opts {
    let mut o = *o;
    // (what's round the keys doesn't grow quite as they do: a few goes get it to the pixel)
    let (mut a, mut b) = scales(&o, screen);
    for _ in 0..5 {
        let (w, h) = size(&o, screen);
        a = (a * want.0 / w as f32).clamp(MIN, MAX);
        b = (b * want.1 / h as f32).clamp(MIN * 0.8, MAX);
        (o.size, o.tall) = (a, (b / a).clamp(0.4, 2.5));
        (a, b) = scales(&o, screen);
        (o.size, o.tall) = (a, b / a);
    }
    let near = |v: f32| (v * 1000.0).round() / 1000.0;
    (o.size, o.tall) = (near(o.size), near(o.tall));
    o
}

/// the edges a point holds while it's being resized: 1 left, 2 right, 4 top, 8 bottom (two of them:
/// that corner). At the bottom of the screen it has no bottom edge to pull
pub fn edges(o: &Opts, screen: (f32, f32), x: f32, y: f32) -> u8 {
    let k = scale(o, screen).clamp(0.6, 1.4);
    let (w, h) = size(o, screen);
    let (w, h) = (w as f32, h as f32);
    let (side, corner) = (26.0 * k, 52.0 * k);
    let pick = |near: f32| ((x < near) as u8) | (((x > w - near) as u8) << 1);
    let down = |near: f32| (((y < near) as u8) << 2) | (((o.float && y > h - near) as u8) << 3);
    let c = pick(corner) | down(corner);
    // (a corner reaches further along both its sides)
    if c & 3 != 0 && c & 12 != 0 { return c; }
    pick(side) | down(side)
}

fn pad(k: f32) -> f32 { crate::draw::pad_in(R, 15.0 * U * k, 300.0, 14.0 * k).min(30.0) }

/// its size (logical)
pub fn size(o: &Opts, screen: (f32, f32)) -> (u32, u32) {
    let ((a, b), k) = (scales(o, screen), scale(o, screen));
    ((15.0 * U * a - GAP * k + 2.0 * pad(k)).ceil() as u32, (TOP * k + rows(o) * (KH + GAP) * b - GAP * k + pad(k) * 1.6).ceil() as u32)
}

/// its keys, a row at a time: each its width, all of a row fifteen across. `iso`: there's a key
/// between the left Shift and Z that types something of its own; `altgr`: the right Alt gives a third
/// sign; `langs`: more than one keyboard language
pub fn caps(o: &Opts, screen: (f32, f32), iso: bool, altgr: bool, langs: bool) -> Vec<Cap> {
    use K::*;
    let ((kx, ky), k) = (scales(o, screen), scale(o, screen));
    let p = pad(k);
    let (w, _) = size(o, screen);
    let mut rows: Vec<Vec<(K, f32)>> = Vec::new();
    let run = |a: u32, b: u32, w: f32| (a..=b).map(move |c| (Key(c), w));
    if o.fkeys {
        // (F11 and F12 are numbered apart)
        rows.push(std::iter::once((Key(1), 1.5)).chain(run(59, 68, 1.0)).chain(run(87, 88, 1.0)).chain([(Key(99), 1.5)]).collect());
        rows.push(std::iter::once((Key(41), 1.0)).chain(run(2, 13, 1.0)).chain([(Key(14), 2.0)]).collect());
    } else {
        rows.push([(Key(1), 1.0), (Key(41), 0.95)].into_iter().chain(run(2, 13, 0.95)).chain([(Key(14), 1.65)]).collect());
    }
    rows.push(std::iter::once((Key(15), 1.5)).chain(run(16, 27, 1.0)).chain([(Key(43), 1.5)]).collect());
    rows.push(std::iter::once((Caps, 1.75)).chain(run(30, 40, 1.0)).chain([(Key(28), 2.25)]).collect());
    let mut r = if iso { vec![(Shift, 1.0), (Key(86), 1.0)] } else { vec![(Shift, 2.0)] };
    r.extend(run(44, 53, 1.0));
    r.extend([(Shift, 1.0), (Key(103), 1.0), (Key(111), 1.0)]);
    rows.push(r);
    let mut r = vec![(Ctrl, 1.25), (Launcher, 1.25), (Alt, 1.25), (Key(57), 0.0)];
    if altgr { r.push((AltGr, 1.25)); }
    if langs { r.push((Layout, 1.0)); }
    r.extend([(Emoji, 1.0), (Key(105), 1.0), (Key(108), 1.0), (Key(106), 1.0)]);
    let used: f32 = r.iter().map(|x| x.1).sum();
    r[3].1 = 15.0 - used;
    rows.push(r);
    let mut out = Vec::new();
    let mut y = p * 0.6 + TOP * k;
    for r in rows {
        let mut x = p;
        for (key, u) in r {
            out.push(Cap { k: key, x, y, w: u * U * kx - GAP * k, h: (KH + GAP) * ky - GAP * k });
            x += u * U * kx;
        }
        y += (KH + GAP) * ky;
    }
    // the row over them
    let (bw, bh, by) = (40.0 * k, 24.0 * k, p * 0.6);
    let end = w as f32 - p;
    out.push(Cap { k: Fkeys, x: p, y: by, w: bw, h: bh });
    out.push(Cap { k: Hide, x: end - bw, y: by, w: bw, h: bh });
    out.push(Cap { k: Float, x: end - 2.0 * bw - 4.0 * k, y: by, w: bw, h: bh });
    out.push(Cap { k: Size, x: end - 3.0 * bw - 8.0 * k, y: by, w: bw, h: bh });
    if o.float { out.push(Cap { k: Grip, x: p + bw + 8.0 * k, y: 0.0, w: end - 4.0 * bw - 24.0 * k - p, h: by + bh }); }
    out
}

/// the key at a point: gaps between keys belong to the nearest one, a finger lands beside them often
pub fn at(caps: &[Cap], x: f32, y: f32) -> Option<usize> {
    let far = |c: &Cap| { let (dx, dy) = ((c.x - x).max(x - c.x - c.w).max(0.0), (c.y - y).max(y - c.y - c.h).max(0.0)); dx * dx + dy * dy };
    // (the grip only when it's really on it: a key's slack goes before it)
    let (i, d) = caps.iter().enumerate().map(|(i, c)| (i, far(c))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (d <= GAP * GAP).then_some(i)
}

/// a held-down modifier: not, for the next key, or until it's pressed again
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hold { #[default] Off, Once, Kept }
impl Hold {
    /// pressed again (`twice`: soon after the last time): for one key, twice for good, then off
    pub fn press(self, twice: bool) -> Hold { match self { Hold::Off => Hold::Once, Hold::Once if twice => Hold::Kept, _ => Hold::Off } }
    pub fn on(self) -> bool { self != Hold::Off }
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Mods { pub shift: Hold, pub ctrl: Hold, pub alt: Hold, pub altgr: Hold, pub caps: bool }
impl Mods {
    pub fn of(&mut self, k: K) -> Option<&mut Hold> { match k { K::Shift => Some(&mut self.shift), K::Ctrl => Some(&mut self.ctrl), K::Alt => Some(&mut self.alt), K::AltGr => Some(&mut self.altgr), _ => None } }
    /// a key was typed: the ones held for one key are let go; whether any was
    pub fn spent(&mut self) -> bool {
        let mut any = false;
        for h in [&mut self.shift, &mut self.ctrl, &mut self.alt, &mut self.altgr] { if *h == Hold::Once { *h = Hold::Off; any = true; } }
        any
    }
}

/// your keyboard layout, as the desktop gave it to the shell
pub struct Map { pub text: String, map: xkb::Keymap }
impl Map {
    pub fn new(text: &str) -> Option<Map> {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let map = xkb::Keymap::new_from_string(&ctx, text.to_string(), xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS)?;
        Some(Map { text: text.to_string(), map })
    }
    /// (none given: the system's own default)
    /// the US keyboard, whatever's set here
    pub fn us() -> Option<Map> {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let map = xkb::Keymap::new_from_names(&ctx, "evdev", "pc105", "us", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS)?;
        Some(Map { text: map.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1), map })
    }
    pub fn plain() -> Option<Map> {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let map = xkb::Keymap::new_from_names(&ctx, "", "", "", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS)?;
        Some(Map { text: map.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1), map })
    }
    /// its languages, by name
    pub fn names(&self) -> Vec<String> { self.map.layouts().map(String::from).collect() }
    /// which of them is in use, by what the desktop says: its name, its number, and of how many.
    /// Some (mango, DriftWM) only name the one in use, always as the first
    pub fn group_of(&self, name: &str, idx: usize, of: usize) -> usize {
        let names = self.names();
        if of == names.len() { return idx; }
        names.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or(idx)
    }
    pub fn group(&self, g: usize) -> u32 { (g as u32).min(self.map.num_layouts().saturating_sub(1)) }
    fn state(&self, g: usize) -> xkb::State {
        let mut st = xkb::State::new(&self.map);
        st.update_mask(0, 0, 0, 0, 0, self.group(g));
        st
    }
    /// the modifiers as the desktop is told them (held, locked), with these on: asked of the layout
    /// itself, which one AltGr is differs between them
    pub fn mask(&self, g: usize, m: &Mods) -> (u32, u32) {
        let mut st = self.state(g);
        if m.caps { for d in [xkb::KeyDirection::Down, xkb::KeyDirection::Up] { st.update_key(code(58), d); } }
        for (on, c) in [(m.shift, 42), (m.ctrl, 29), (m.alt, 56), (m.altgr, 100)] { if on.on() { st.update_key(code(c), xkb::KeyDirection::Down); } }
        (st.serialize_mods(xkb::STATE_MODS_DEPRESSED), st.serialize_mods(xkb::STATE_MODS_LOCKED))
    }
    /// what a key types with these modifiers on (Ctrl and Alt make no difference to what's on it)
    pub fn label(&self, g: usize, c: u32, m: &Mods) -> String {
        let mut st = self.state(g);
        let only = Mods { ctrl: Hold::Off, alt: Hold::Off, ..*m };
        let (held, locked) = self.mask(g, &only);
        st.update_mask(held, 0, locked, 0, 0, self.group(g));
        let t = st.key_get_utf8(code(c));
        if !t.is_empty() && !t.chars().any(char::is_control) { return t; }
        dead(&xkb::keysym_get_name(st.key_get_one_sym(code(c)))).unwrap_or_default().to_string()
    }
    /// the sign a key gives by itself (its keysym), in a language
    pub fn sym(&self, g: usize, c: u32) -> u32 { self.state(g).key_get_one_sym(code(c)).raw() }
    /// the right Alt gives a third sign here
    pub fn altgr(&self, g: usize) -> bool { xkb::keysym_get_name(self.state(g).key_get_one_sym(code(100))) == "ISO_Level3_Shift" }
    /// the key by the left Shift types something no other key does
    pub fn iso(&self, g: usize) -> bool {
        let (no, up) = (Mods::default(), Mods { shift: Hold::Once, ..Default::default() });
        let t = self.label(g, 86, &no);
        !t.trim().is_empty() && !(2..=13).chain(16..=27).chain(30..=41).chain(43..=53).any(|c| self.label(g, c, &no) == t || self.label(g, c, &up) == t)
    }
}
/// (xkb counts keys from 8 on)
fn code(c: u32) -> xkb::Keycode { xkb::Keycode::new(c + 8) }

/// an accent waiting for its letter, as the sign on the key
fn dead(name: &str) -> Option<&'static str> {
    Some(match name.strip_prefix("dead_")? {
        "acute" => "´", "grave" => "`", "circumflex" => "^", "tilde" => "~", "diaeresis" => "¨", "caron" => "ˇ", "cedilla" => "¸", "abovering" => "˚", "macron" => "¯", "breve" => "˘",
        "ogonek" => "˛", "abovedot" => "˙", "doubleacute" => "˝", "stroke" => "/", "belowdot" => ".", "greek" => "µ", "currency" => "¤", "iota" => "ͺ", "psili" => "᾿", "dasia" => "῾", _ => return None,
    })
}

/// what's on a key that types no sign: an icon, or words
fn face(k: K) -> (&'static str, &'static str) {
    match k {
        K::Key(1) => ("", "Esc"), K::Key(14) => ("backspace", ""), K::Key(15) => ("", "Tab"), K::Key(28) => ("", "Enter"), K::Key(99) => ("", "PrtSc"), K::Key(111) => ("", "Del"),
        K::Key(103) => ("arrow_upward", ""), K::Key(105) => ("arrow_back", ""), K::Key(106) => ("arrow_forward", ""), K::Key(108) => ("arrow_downward", ""),
        K::Shift => ("shift", ""), K::Caps => ("keyboard_capslock", ""), K::Ctrl => ("", "Ctrl"), K::Alt => ("", "Alt"), K::AltGr => ("", "AltGr"),
        K::Launcher => ("apps", ""), K::Layout => ("language", ""), K::Emoji => ("", ""), K::Hide => ("keyboard_hide", ""), K::Fkeys => ("", "Fn"), _ => ("", ""),
    }
}
/// F1 to F12's name
fn fkey(c: u32) -> Option<String> { match c { 59..=68 => Some(format!("F{}", c - 58)), 87 | 88 => Some(format!("F{}", c - 76)), _ => None } }

pub struct View<'a> { pub caps: &'a [Cap], pub o: Opts, pub k: f32, pub map: &'a Map, pub group: usize, pub mods: Mods, pub hover: Option<usize>, pub down: &'a [usize], pub lang: &'a str,
    /// being resized by its edges: the ones under the pointer (or held)
    pub sizing: Option<u8> }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the keyboard
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, v: &View) {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, dim, accent) = (c.text, c.dim, c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let (low, high, highest) = (c.m("surface_container", (20, 20, 20), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0));
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::cc::edged(&mut pm, 0.0, 0.0, wf, hf, R, s, c.drop_fill(), if ow > 0.0 { oc } else { c.hair });
    crate::finish::panel(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s);
    let k = v.k;
    let shifted = Mods { shift: Hold::Once, caps: false, ..v.mods };
    let bare = Mods { shift: Hold::Off, caps: false, ..v.mods };
    // (Liquid glass lights the rims of what's 56 px and more: Enter had one and the letters beside it
    // not, and all of them got one at once as it was dragged larger. No key has one)
    let plain = crate::draw::look().liquid;
    // (resized: the keys faint, so what's to pull stands out; only its own button over them)
    let faint = if v.sizing.is_some() { 0.45 } else { 1.0 };
    for (i, cap) in v.caps.iter().enumerate() {
        if v.sizing.is_some() && matches!(cap.k, K::Fkeys | K::Float | K::Hide | K::Grip) { continue; }
        let faint = if cap.k == K::Size { 1.0 } else { faint };
        let (x, y, cw, ch) = (cap.x, cap.y, cap.w, cap.h);
        let (cx, cy) = (x + cw / 2.0, y + ch / 2.0);
        if cap.k == K::Grip {
            // (a short line, as on a sheet that's pulled)
            Painter::pill(&mut pm, (cx - 24.0 * k) * s, (y + ch * 0.55 - 2.0 * k) * s, 48.0 * k * s, 4.0 * k * s, 2.0 * k * s, if v.hover == Some(i) || v.down.contains(&i) { text } else { alpha(dim, 0.6) });
            continue;
        }
        let held = match cap.k { K::Shift => v.mods.shift, K::Ctrl => v.mods.ctrl, K::Alt => v.mods.alt, K::AltGr => v.mods.altgr, K::Caps if v.mods.caps => Hold::Kept, K::Fkeys if v.o.fkeys => Hold::Once, K::Float if v.o.float => Hold::Once, K::Size if v.sizing.is_some() => Hold::Kept, _ => Hold::Off };
        let down = v.down.contains(&i);
        let letters = matches!(cap.k, K::Key(c) if c != 1 && c != 14 && c != 15 && c != 28 && c != 99 && c != 111 && fkey(c).is_none() && !(103..=108).contains(&c));
        let strip = matches!(cap.k, K::Fkeys | K::Float | K::Hide | K::Size);
        // (held for the next key: outlined; for good, or pressed now: filled)
        let full = down || held == Hold::Kept;
        let body = if full { accent } else if v.hover == Some(i) { highest } else if strip { alpha(high, 0.0) } else if letters { high } else { low };
        let r = (10.0 * k).min(ch / 2.0);
        if plain { Painter::pill_plain(&mut pm, x * s, y * s, cw * s, ch * s, r * s, alpha(body, faint)); } else { Painter::pill(&mut pm, x * s, y * s, cw * s, ch * s, r * s, alpha(body, faint)); }
        if held == Hold::Once && !down { crate::cc::edged(&mut pm, x, y, cw, ch, r, s, crate::draw::lerp(high, accent, 0.22), accent); }
        let ink = if full { on_accent } else if held.on() { text } else if letters { text } else { crate::draw::lerp(dim, text, 0.5) };
        let ink = alpha(ink, faint);
        let (icon, words) = face(cap.k);
        let icon = if cap.k == K::Size { if v.sizing.is_some() { "check" } else { "open_in_full" } } else if cap.k == K::Float { if v.o.float { "dock_to_bottom" } else { "open_with" } } else { icon };
        if !icon.is_empty() { crate::cc::glyph_f(p, &mut pm, icon, cx, cy, if strip { 16.0 } else { 20.0 } * k, ink, s, held.on()); continue; }
        if cap.k == K::Emoji { smile(&mut pm, cx * s, cy * s, 9.0 * k * s, 1.7 * k * s, ink); continue; }
        let own;
        let (t, px) = match cap.k {
            K::Key(57) => (v.lang, 12.0),
            K::Key(c) if fkey(c).is_some() => { own = fkey(c).unwrap_or_default(); (own.as_str(), 12.0) }
            K::Key(c) if letters => { own = v.map.label(v.group, c, &v.mods); (own.as_str(), 18.0) }
            _ => (words, 12.0),
        };
        let t = p.fit(t, px * k * s, 0, (cw - 6.0 * k) * s);
        let tw = p.width_k(&t, px * k * s, 0) / s;
        p.text_k(&mut pm, &t, (cx - tw / 2.0) * s, cy * s, px * k * s, if cap.k == K::Key(57) && !full { alpha(dim, faint) } else { ink }, 0);
        // (the sign Shift gives, small in the corner: on the keys whose isn't just the capital)
        if let K::Key(c) = cap.k { if letters && c != 57 && !v.mods.shift.on() {
            let (a, b) = (v.map.label(v.group, c, &bare), v.map.label(v.group, c, &shifted));
            if !b.trim().is_empty() && b != a && a.to_uppercase() != b {
                let bw = p.width_k(&b, 10.0 * k * s, 0) / s;
                p.text_k(&mut pm, &b, (x + cw - bw - 6.0 * k) * s, (y + 10.0 * k) * s, 10.0 * k * s, if full { on_accent } else { alpha(dim, faint) }, 0);
            }
        } }
    }
    if let Some(over) = v.sizing { handles(p, &mut pm, (wf, hf), s, over, v, (text, accent)); }
}

/// what's to pull while it's resized: its edges and corners, the one under the pointer larger; and
/// what to do with them, where its line and its F keys' button were
fn handles(p: &mut Painter, pm: &mut PixmapMut, (w, h): (f32, f32), s: f32, over: u8, v: &View, (text, accent): (Color, Color)) {
    let k = v.k.clamp(0.6, 1.4);
    let (ow, _) = crate::draw::outline(text, accent);
    crate::cc::edged(pm, 0.0, 0.0, w, h, R, s, Color::TRANSPARENT, accent);
    let mut bar = |x: f32, y: f32, bw: f32, bh: f32, on: bool| {
        let grow = if on { 1.35 } else { 1.0 };
        let (bw, bh) = (bw * grow, bh * grow);
        // (a dark edge round it: seen on a bright wallpaper through the glass too)
        let e = if ow > 0.0 { 0.0 } else { 1.5 };
        Painter::pill_plain(pm, (x - bw / 2.0 - e) * s, (y - bh / 2.0 - e) * s, (bw + 2.0 * e) * s, (bh + 2.0 * e) * s, (bw.min(bh) / 2.0 + e) * s, Color::from_rgba(0.0, 0.0, 0.0, 0.35).unwrap_or(Color::BLACK));
        Painter::pill_plain(pm, (x - bw / 2.0) * s, (y - bh / 2.0) * s, bw * s, bh * s, bw.min(bh) / 2.0 * s, if on { text } else { accent });
    };
    let (long, thick, far) = (52.0 * k, 6.0 * k, 7.0 * k);
    bar(far, h / 2.0, thick, long, over == 1);
    bar(w - far, h / 2.0, thick, long, over == 2);
    bar(w / 2.0, far, long, thick, over == 4);
    if v.o.float { bar(w / 2.0, h - far, long, thick, over == 8); }
    let (dot, at) = (14.0 * k, 12.0 * k);
    for (x, y, e) in [(at, at, 5u8), (w - at, at, 6), (at, h - at, 9), (w - at, h - at, 10)] {
        if e & 8 == 0 || v.o.float { bar(x, y, dot, dot, over == e); }
    }
    let Some(b) = v.caps.iter().find(|c| c.k == K::Size) else { return };
    let (px, x) = (13.0 * v.k.max(0.7), 30.0 * k);
    // (as far as the handle in the middle)
    let words = p.fit(crate::i18n::tr("Drag an edge or a corner"), px * s, 0, (w / 2.0 - 40.0 * k - x) * s);
    p.text_k(pm, &words, x * s, (b.y + b.h / 2.0) * s, px * s, text, 0);
}

/// a smiling face (the icon font here has none), its middle at (x, y)
fn smile(pm: &mut PixmapMut, x: f32, y: f32, r: f32, line: f32, ink: Color) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(ink);
    paint.anti_alias = true;
    let at = tiny_skia::Transform::identity();
    let stroke = tiny_skia::Stroke { width: line, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    if let Some(c) = tiny_skia::PathBuilder::from_circle(x, y, r) { pm.stroke_path(&c, &paint, &stroke, at, None); }
    for d in [-1.0, 1.0] { if let Some(c) = tiny_skia::PathBuilder::from_circle(x + d * r * 0.36, y - r * 0.24, line * 0.75) { pm.fill_path(&c, &paint, tiny_skia::FillRule::Winding, at, None); } }
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(x - r * 0.46, y + r * 0.22);
    b.quad_to(x, y + r * 0.80, x + r * 0.46, y + r * 0.22);
    if let Some(m) = b.finish() { pm.stroke_path(&m, &paint, &stroke, at, None); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn map(l: &str) -> Map {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let m = xkb::Keymap::new_from_names(&ctx, "", "pc105", l, "", None, xkb::KEYMAP_COMPILE_NO_FLAGS).expect("xkeyboard-config");
        Map::new(&m.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)).unwrap()
    }
    const O: Opts = Opts { size: 1.0, tall: 1.0, fkeys: false, float: false, room: true };

    #[test]
    fn labels_are_the_layouts_own() {
        let (us, de, gr) = (map("us"), map("de"), map("us,gr"));
        let no = Mods::default();
        let up = Mods { shift: Hold::Once, ..no };
        assert_eq!((us.label(0, 16, &no), us.label(0, 16, &up), us.label(0, 3, &up)), ("q".into(), "Q".into(), "@".into()));
        assert_eq!((de.label(0, 21, &no), de.label(0, 26, &no)), ("z".into(), "ü".into()));
        assert_eq!(de.label(0, 16, &Mods { altgr: Hold::Once, ..no }), "@");
        assert_eq!(de.label(0, 13, &no), "´", "an accent waiting for its letter");
        assert_eq!((gr.label(0, 30, &no), gr.label(1, 30, &no)), ("a".into(), "α".into()));
        assert_eq!(us.label(0, 30, &Mods { ctrl: Hold::Once, caps: true, ..no }), "A", "Caps Lock counts, Ctrl doesn't");
        assert_eq!(us.label(0, 3, &Mods { caps: true, ..no }), "2");
        assert!(de.altgr(0) && !us.altgr(0));
        assert!(de.iso(0) && !us.iso(0));
        assert_eq!(gr.names(), ["English (US)", "Greek"]);
        assert_eq!((gr.group_of("Greek", 0, 1), gr.group_of("English (US)", 1, 2), gr.group_of("Something", 0, 1)), (1, 1, 0));
        assert_eq!(gr.group(7), 1, "a language that's gone: the last there is");
    }

    #[test]
    fn the_modifiers_are_said() {
        let us = map("us");
        assert_eq!(us.mask(0, &Mods::default()), (0, 0));
        assert_eq!(us.mask(0, &Mods { shift: Hold::Once, ctrl: Hold::Kept, ..Default::default() }), (1 | 4, 0));
        assert_eq!(us.mask(0, &Mods { caps: true, ..Default::default() }), (0, 2));
        assert_eq!(us.mask(0, &Mods { alt: Hold::Once, ..Default::default() }).0, 8);
        assert_ne!(map("de").mask(0, &Mods { altgr: Hold::Once, ..Default::default() }).0, 0);
    }

    #[test]
    fn held_for_one_or_for_good() {
        assert_eq!(Hold::Off.press(false), Hold::Once);
        assert_eq!(Hold::Once.press(true), Hold::Kept);
        assert_eq!(Hold::Once.press(false), Hold::Off);
        assert_eq!(Hold::Kept.press(true), Hold::Off);
        let mut m = Mods { shift: Hold::Once, ctrl: Hold::Kept, ..Default::default() };
        assert!(m.spent() && !m.shift.on() && m.ctrl.on() && !m.spent());
    }

    // (every row as wide as the others and inside the keyboard, nothing over anything else, at any
    // size, on a small screen and a big one)
    #[test]
    fn the_keys_fit() {
        for (size_, tall, fkeys, float) in [(1.0, 1.0, false, false), (1.6, 1.0, true, true), (0.6, 1.0, true, false), (2.5, 0.5, true, true), (0.5, 2.0, false, true)] {
            for sw in [(640.0, 480.0), (1280.0, 720.0), (3840.0, 2160.0), (1080.0, 1920.0)] {
                let o = Opts { size: size_, tall, fkeys, float, ..O };
                let (w, h) = size(&o, sw);
                assert!(w as f32 <= sw.0 && h as f32 <= sw.1 * 0.9, "{w}x{h} on {sw:?}");
                for (iso, altgr, langs) in [(false, false, false), (true, true, true)] {
                    let c = caps(&o, sw, iso, altgr, langs);
                    for a in &c { assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= w as f32 + 0.5 && a.y + a.h <= h as f32 + 0.5 && a.w > 5.0, "{a:?} in {w}x{h}"); }
                    for (i, a) in c.iter().enumerate() { for b in &c[i + 1..] {
                        assert!(a.x + a.w <= b.x + 0.1 || b.x + b.w <= a.x + 0.1 || a.y + a.h <= b.y + 0.1 || b.y + b.h <= a.y + 0.1, "{a:?} over {b:?}");
                    } }
                    // (every key but the ones it can do without is there once, both Shifts)
                    for want in (2..=57).filter(|k| ![29, 42, 54, 55, 56].contains(k)).chain([1, 103, 105, 106, 108, 111]) { assert_eq!(c.iter().filter(|x| x.k == K::Key(want)).count(), 1, "key {want}"); }
                    assert_eq!(c.iter().any(|x| x.k == K::Key(86)), iso);
                }
            }
        }
        let c = caps(&O, (1280.0, 720.0), false, false, false);
        let q = c.iter().position(|x| x.k == K::Key(16)).unwrap();
        assert_eq!(at(&c, c[q].x + 3.0, c[q].y + 3.0), Some(q));
        assert!(at(&c, c[q].x - 3.0, c[q].y - 3.0).is_some(), "the gap between keys is somebody's");
        assert_eq!(at(&c, -200.0, 0.0), None);
    }
    /// dragged to a size: it gets there to the pixel, or as near as it goes; the other way untouched
    #[test]
    fn dragged_to_a_size() {
        let sc = (2560.0, 1440.0);
        for float in [true, false] {
            let o = Opts { float, ..O };
            let (w, h) = size(&o, sc);
            for (dw, dh) in [(0.0, 0.0), (300.0, 0.0), (0.0, 120.0), (-200.0, 0.0), (400.0, -40.0), (-150.0, 90.0)] {
                let n = fitted(&o, sc, (w as f32 + dw, h as f32 + dh));
                let (nw, nh) = size(&n, sc);
                assert!((nw as f32 - w as f32 - dw).abs() < 3.0 && (nh as f32 - h as f32 - dh).abs() < 3.0, "{dw} {dh}: {nw}x{nh} from {w}x{h}");
            }
            // (pulled far past what it can be, and to nothing)
            for want in [(9000.0, 9000.0), (1.0, 1.0)] {
                let n = fitted(&o, sc, want);
                let (nw, nh) = size(&n, sc);
                assert!(nw as f32 <= sc.0 && nh as f32 <= sc.1 * 0.9 && nw > 300 && nh > 90, "{nw}x{nh}");
            }
        }
    }
    #[test]
    fn its_edges_and_corners() {
        let sc = (1920.0, 1080.0);
        let o = Opts { float: true, ..O };
        let (w, h) = size(&o, sc);
        let (w, h) = (w as f32, h as f32);
        for (x, y, want) in [(3.0, h / 2.0, 1), (w - 3.0, h / 2.0, 2), (w / 2.0, 3.0, 4), (w / 2.0, h - 3.0, 8), (20.0, 20.0, 5), (w - 20.0, 20.0, 6), (20.0, h - 20.0, 9), (w - 20.0, h - 20.0, 10), (w / 2.0, h / 2.0, 0)] {
            assert_eq!(edges(&o, sc, x, y), want, "{x} {y}");
        }
        let o = Opts { float: false, ..O };
        assert_eq!((edges(&o, sc, w / 2.0, h - 3.0), edges(&o, sc, 20.0, h - 20.0)), (0, 1));
        // (its own button isn't on any of them)
        let c = caps(&o, sc, false, false, false);
        let b = c.iter().find(|c| c.k == K::Size).unwrap();
        assert!(edges(&o, sc, b.x + b.w / 2.0, b.y + b.h / 2.0) & 3 == 0);
    }
}
