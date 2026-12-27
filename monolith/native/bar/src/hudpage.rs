//! Settings → Gaming: the performance overlay's editor (what it shows, as it looks, its numbers dragged
//! in, out and about) and the keys on screen's (each key dragged where it should be, picked with a
//! click). What they are and how they're drawn: gamehud.rs.

use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

use crate::barpage::{edged, tones, wrap, ZBox, ZDrag};
use crate::cc::glyph_f;
use crate::draw::Painter;
use crate::gamehud::{self, Key};
use crate::prefs::{intern, Ctl, Do, Hit, Lit, Prefs, Row, Show};

/// the zones chips are dragged between: the numbers shown, the ones not; the keys
pub const ON: usize = 60;
pub const OFF: usize = 61;
pub const KEYS: usize = 62;

/// what's in a zone, in order
pub fn list(v: &Value, zone: usize) -> Vec<String> {
    match zone {
        ON => gamehud::items(v),
        OFF => { let on = gamehud::items(v); gamehud::ITEMS.iter().map(|i| i.0).filter(|i| !on.iter().any(|o| o == i)).map(String::from).collect() }
        _ => gamehud::keys(v).iter().map(|k| k.code.to_string()).collect(),
    }
}

/// the key picked in the editor, whose words and width show under it
pub fn picked(v: &Value) -> Option<Key> { let c = v["settings"]["padKey"].as_u64()?; gamehud::keys(v).into_iter().find(|k| k.code as u64 == c) }

/// the picked key's own settings, and why there's no key to show
pub fn rows(page: &str, v: &Value) -> Vec<&'static Row> {
    let mut out = Vec::new();
    let mut put = |r: Row| out.push(crate::prefs::intern_row(r));
    if page != "Pad" { return out; }
    if v["gaming"]["keys"].as_bool() == Some(true) && crate::keyfeed::SOURCE.load(std::sync::atomic::Ordering::Relaxed) == 3 {
        put(Row { page: "Pad", key: "", def: Lit::Null, icon: "warning", title: "The keys can't be read here", desc: if crate::umbriel::bedrock() { "This Bedrock is from before keys on screen: log out and in again" } else {
            "Wayland tells no program which keys are pressed in another one. Bedrock tells Monolith just the keys you pick; on this desktop your user has to be in the input group, which lets every program you run read the whole keyboard. If that's fine with you: sudo usermod -aG input $USER, then log out and in again" }, ctl: Ctl::Info, show: Show::Always });
    }
    if let Some(k) = picked(v) {
        put(Row { page: "Pad", key: "pad-key", def: Lit::Null, icon: "keyboard", title: "Which key it is", desc: "Click, then press the key it should be instead", ctl: Ctl::Keybind, show: Show::Always });
        put(Row { page: "Pad", key: intern(&format!("gaming.pad.keys.k{}.l", k.code)), def: Lit::S(intern(&k.label)), icon: "title", title: "What's written on it", desc: "Only the words: it stays the same key", ctl: Ctl::Field { placeholder: "A" }, show: Show::Always });
        put(Row { page: "Pad", key: intern(&format!("gaming.pad.keys.k{}.w", k.code)), def: Lit::N(k.w as f64), icon: "width", title: "How wide it is", desc: "In keys", ctl: Ctl::Number { from: 1.0, to: 8.0, step: 0.5, scale: 1.0, unit: "", zero: "" }, show: Show::Always });
        put(Row { page: "Pad", key: "", def: Lit::Null, icon: "delete", title: "Take it away", desc: "Or drag it out of the box", ctl: Ctl::Button { label: "Remove", act: "pad.remove" }, show: Show::Always });
    }
    out
}

pub fn part(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> Option<f32> {
    match kind { "hud:editor" => Some(hud_editor(p, pm, x, y, w, s, st, hits)), "pad:editor" => Some(pad_editor(p, pm, x, y, w, s, st, hits)), _ => None }
}

/// a zone's box as drawn last, for where a drop lands
fn put_box(st: &mut Prefs, b: ZBox) { st.zgeo.retain(|z| z.zone != b.zone); st.zgeo.push(b); }

fn words(p: &mut Painter, pm: Option<&mut PixmapMut>, t: &str, x: f32, y: f32, w: f32, s: f32, c: Color) -> f32 {
    let lines = wrap(p, t, 11.0 * s, w * s);
    if let Some(pm) = pm { for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, x * s, (y + 8.0 + i as f32 * 15.0) * s, 11.0 * s, c, 0); } }
    8.0 + lines.len() as f32 * 15.0
}

/// chips in rows inside `w`: their places, how tall the rows are
fn flow(ws: &[f32], w: f32) -> (Vec<(f32, f32)>, f32) {
    let (mut x, mut y, mut out) = (0.0f32, 0.0f32, Vec::new());
    for cw in ws { if x > 0.0 && x + cw > w { x = 0.0; y += 42.0; } out.push((x, y)); x += cw + 6.0; }
    (out, y + 36.0)
}

fn item(id: &str) -> (&'static str, &'static str) { gamehud::ITEMS.iter().find(|i| i.0 == id).map_or(("?", "help"), |i| (i.1, i.2)) }
fn item_n(id: &str) -> usize { 9000 + gamehud::ITEMS.iter().position(|i| i.0 == id).unwrap_or(0) }

fn hud_editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    // as it looks, with every number there could be, over your wallpaper
    let h = gamehud::Hud::of(&st.v);
    let n = gamehud::Now::sample();
    let ls = gamehud::lines(&h.items, &n);
    let (hw, hh) = gamehud::hud_size(p, &h, &ls);
    let (hw, hh) = (hw as f32, hh as f32);
    let k = ((w - 40.0) / hw).min(260.0 / hh).min(1.0);
    let ph = (hh * k + 40.0).max(110.0);
    if let Some(pm) = pm.as_deref_mut() {
        edged(pm, x, y, w, ph, 16.0, t.low, 1.0, t.ring, s);
        crate::pages::wall_thumb(pm, &st.v, x + 1.0, y + 1.0, w - 2.0, ph - 2.0, 15.0, s);
        if ls.is_empty() {
            let m = crate::i18n::tr("Nothing on it: drag something here from below");
            let tw = p.width(m, 12.0 * s);
            p.text_k(pm, m, x * s + (w * s - tw) / 2.0, (y + ph / 2.0) * s, 12.0 * s, t.text, 0);
        } else {
            gamehud::paint_hud(p, pm, &h, &ls, n.fps.as_ref().map_or(&[][..], |f| &f.times), (((x + (w - hw * k) / 2.0) * s).round(), ((y + (ph - hh * k) / 2.0) * s).round()), s * k);
        }
    }
    let mut cy = y + ph + 10.0;
    cy += words(p, pm.as_deref_mut(), "Drag them into the order you want. The numbers of one thing (the CPU's, the GPU's) share a line. A click takes one off or puts it on.", x + 6.0, cy, w - 12.0, s, t.sub) + 6.0;
    let dragging = st.zdrag.as_ref().filter(|d| d.moved && (d.from == ON || d.from == OFF)).cloned();
    let over = dragging.as_ref().and_then(|d| crate::barpage::zone_at(st, d.at.0, d.at.1)).map(|b| b.zone);
    for zone in [ON, OFF] {
        let l = list(&st.v, zone);
        let ws: Vec<f32> = l.iter().map(|i| (p.width(crate::i18n::tr(item(i).0), 12.0 * s) / s + 47.0).min(w - 16.0)).collect();
        let (at, fh) = flow(&ws, w - 16.0);
        let bh = fh + 40.0;
        let hot = over == Some(zone);
        if let Some(pm) = pm.as_deref_mut() {
            let hk = st.motion.to(crate::draw::mid("zonehot", zone), hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
            edged(pm, x, cy, w, bh, 14.0, crate::draw::lerp(t.container, crate::draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, crate::draw::lerp(t.ring, t.accent, hk), s);
            p.text_k(pm, if zone == ON { "On the overlay, in this order" } else { "Not on it" }, (x + 12.0) * s, (cy + 15.0) * s, 10.0 * s, t.sub, 0);
        }
        put_box(st, ZBox { zone, rect: [x, cy, w, bh], chips: at.iter().zip(&ws).map(|(a, cw)| [x + 8.0 + a.0, cy + 30.0 + a.1, *cw, 36.0]).collect() });
        for (i, ((a, cw), id)) in at.iter().zip(&ws).zip(&l).enumerate() {
            let hit = Hit::Chip(zone, i);
            let (mut cx, mut ty) = (x + 8.0 + a.0, cy + 30.0 + a.1);
            if let Some(pm) = pm.as_deref_mut() {
                let n = item_n(id);
                // (it glides to its new place; from the editor's own corner, so scrolling doesn't move it)
                cx = x + st.motion.to(crate::draw::mid("chipx", n), cx - x, 380.0, crate::draw::SPRINGY);
                ty = y + st.motion.to(crate::draw::mid("chipy", n), ty - y, 380.0, crate::draw::SPRINGY);
                let held = dragging.as_ref().is_some_and(|d| d.from == zone && d.index == i);
                let hk = st.motion.to(crate::draw::mid("chiphov", n), (st.hover.as_ref() == Some(&hit) && dragging.is_none()) as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
                chip(p, pm, id, cx, ty, *cw, if held { 0.3 } else { 1.0 }, hk, s);
            }
            hits.push((cx, ty, *cw, 36.0, hit));
        }
        cy += bh + 8.0;
    }
    cy - 8.0 - y
}

fn chip(p: &mut Painter, pm: &mut PixmapMut, id: &str, x: f32, y: f32, w: f32, a: f32, hk: f32, s: f32) {
    let t = tones(p);
    let fade = |mut c: Color| { c.set_alpha(c.alpha() * a); c };
    let (name, icon) = item(id);
    edged(pm, x, y, w, 36.0, 10.0, fade(crate::draw::lerp(t.high, crate::draw::lerp(t.high, t.text, 0.1), hk)), 1.0, fade(t.ring), s);
    glyph_f(p, pm, icon, x + 20.5, y + 18.0, 17.0, fade(t.accent), s, false);
    let l = p.fit(crate::i18n::tr(name), 12.0 * s, 0, (w - 45.0) * s);
    p.text_k(pm, &l, (x + 35.0) * s, (y + 18.0) * s, 12.0 * s, fade(t.text), 0);
}

/// what's under the pointer while it's carried
pub fn carried(p: &mut Painter, pm: &mut PixmapMut, st: &Prefs, d: &ZDrag, s: f32) {
    if d.from == ON || d.from == OFF {
        let w = st.zgeo.iter().find(|z| z.zone == d.from).and_then(|z| z.chips.get(d.index)).map_or(120.0, |c| c[2]);
        chip(p, pm, &d.key, d.at.0 - w / 2.0, d.at.1 - 18.0, w, 0.95, 1.0, s);
    } else if let (Some(k), Some(b)) = (gamehud::keys(&st.v).into_iter().find(|k| k.code.to_string() == d.key), st.zgeo.iter().find(|z| z.zone == KEYS).and_then(|z| z.chips.get(d.index))) {
        cap(p, pm, &k.label, d.at.0 - (d.start.0 - b[0]), d.at.1 - (d.start.1 - b[1]), b[2], b[3], 0.95, true, s);
    }
}

fn cap(p: &mut Painter, pm: &mut PixmapMut, label: &str, x: f32, y: f32, w: f32, h: f32, a: f32, on: bool, s: f32) {
    let t = tones(p);
    let fade = |mut c: Color| { c.set_alpha(c.alpha() * a); c };
    edged(pm, x, y, w, h, 9.0, fade(if on { t.acc_box } else { t.high }), if on { 2.0 } else { 1.0 }, fade(if on { t.accent } else { t.ring }), s);
    let l = p.fit(label, 14.0 * s, 5, (w - 6.0) * s);
    let tw = p.width_k(&l, 14.0 * s, 5);
    p.text_k(pm, &l, x * s + (w * s - tw) / 2.0, (y + h / 2.0) * s, 14.0 * s, fade(if on { t.on_acc_box } else { t.text }), 5);
}

/// the keys' board: how big one key's place is on it, and its size
fn pitch(l: &[Key], w: f32) -> f32 { let gw = l.iter().map(|k| k.x + k.w).fold(1.0, f32::max); ((w - 80.0) / (gw + 2.0)).clamp(18.0, 54.0) }

fn pad_editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let l = gamehud::keys(&st.v);
    let u = pitch(&l, w);
    let (gw, gh) = l.iter().fold((1.0f32, 1.0f32), |a, k| (a.0.max(k.x + k.w), a.1.max(k.y + 1.0)));
    let top = words(p, pm.as_deref_mut(), "Drag each key where it should be; dropped on another they change places, out of the box it's gone. A click picks one.", x + 6.0, y, w - 12.0, s, t.sub) + 6.0;
    // (room for one more row and column all round)
    let bh = (gh + 2.0) * u + 12.0;
    let (ox, oy) = (x + (w - gw * u) / 2.0, y + top + 6.0 + u);
    let dragging = st.zdrag.as_ref().filter(|d| d.moved && d.from == KEYS).cloned();
    let sel = picked(&st.v).map(|k| k.code);
    let boxes: Vec<[f32; 4]> = l.iter().map(|k| [ox + k.x * u, oy + k.y * u, k.w * u - 5.0, u - 5.0]).collect();
    put_box(st, ZBox { zone: KEYS, rect: [x, y + top, w, bh], chips: boxes.clone() });
    if let Some(pm) = pm.as_deref_mut() {
        let out = dragging.as_ref().is_some_and(|d| !(d.at.0 >= x && d.at.0 <= x + w && d.at.1 >= y + top && d.at.1 <= y + top + bh));
        edged(pm, x, y + top, w, bh, 14.0, t.container, 1.0, if out { p.colors.m("error", (255, 180, 171), 1.0) } else { t.ring }, s);
        // (where keys can go: a dot at each)
        let mut dot = t.text; dot.set_alpha(0.25);
        let (mut gx, x1) = (ox - ((ox - x - 10.0) / u).floor() * u, x + w - 10.0);
        while gx < x1 { let mut gy = oy - u; while gy < y + top + bh - 6.0 { Painter::pill_plain(pm, (gx - 3.5) * s, (gy - 3.5) * s, 2.0 * s, 2.0 * s, s, dot); gy += u; } gx += u; }
        if l.is_empty() {
            let m = crate::i18n::tr("No keys yet: add some below");
            let tw = p.width(m, 12.0 * s);
            p.text_k(pm, m, x * s + (w * s - tw) / 2.0, (y + top + bh / 2.0) * s, 12.0 * s, t.sub, 0);
        }
        // (where the carried one would land)
        if let Some(d) = dragging.as_ref().filter(|_| !out) {
            if let Some(k) = l.get(d.index) {
                let (nx, ny) = landing(d, k, u);
                let mut c = t.accent; c.set_alpha(0.18);
                edged(pm, ox + nx * u, oy + ny * u, k.w * u - 5.0, u - 5.0, 9.0, c, 1.5, t.accent, s);
            }
        }
    }
    for (i, (k, b)) in l.iter().zip(&boxes).enumerate() {
        let hit = Hit::Chip(KEYS, i);
        if let Some(pm) = pm.as_deref_mut() {
            let held = dragging.as_ref().is_some_and(|d| d.index == i);
            cap(p, pm, &k.label, b[0], b[1], b[2], b[3], if held { 0.25 } else if st.hover.as_ref() == Some(&hit) { 0.9 } else { 1.0 }, sel == Some(k.code), s);
        }
        hits.push((b[0], b[1], b[2], b[3], hit));
    }
    top + bh
}

/// where a carried key goes: its own place and how far it was carried, to the nearest half key
fn landing(d: &ZDrag, k: &Key, u: f32) -> (f32, f32) {
    let half = |a: f32| (a * 2.0).round() / 2.0;
    (half(k.x + (d.at.0 - d.start.0) / u), half(k.y + (d.at.1 - d.start.1) / u))
}

/// a key put down: the keys as they are then
fn dropped(mut l: Vec<Key>, i: usize, (nx, ny): (f32, f32)) -> Vec<Key> {
    let Some(k) = l.get(i).cloned() else { return l };
    // (on another one, most of it: they change places)
    let on = l.iter().position(|o| o.code != k.code && (ny - o.y).abs() < 0.5 && (nx + k.w).min(o.x + o.w) - nx.max(o.x) > o.w.min(k.w) * 0.5);
    match on {
        Some(j) => { let (a, b) = ((k.x, k.y), (l[j].x, l[j].y)); (l[i].x, l[i].y) = b; (l[j].x, l[j].y) = a; }
        None => (l[i].x, l[i].y) = (nx, ny),
    }
    gamehud::tidied(l)
}

pub fn release(st: &mut Prefs, d: ZDrag) -> Do {
    if d.from == KEYS {
        if !d.moved { return Do::Write("pad:pick", d.key.parse::<u64>().unwrap_or(0).into()); }
        let l = gamehud::keys(&st.v);
        let Some(k) = l.get(d.index).cloned() else { return Do::Nothing };
        let Some(b) = st.zgeo.iter().find(|z| z.zone == KEYS).cloned() else { return Do::Nothing };
        let inside = d.at.0 >= b.rect[0] && d.at.0 <= b.rect[0] + b.rect[2] && d.at.1 >= b.rect[1] && d.at.1 <= b.rect[1] + b.rect[3];
        if !inside { return Do::Write("gaming.pad.keys", gamehud::keys_value(&gamehud::tidied(l.into_iter().filter(|o| o.code != k.code).collect()))); }
        let u = b.chips.get(d.index).map_or(40.0, |c| c[3] + 5.0);
        return Do::Write("gaming.pad.keys", gamehud::keys_value(&dropped(l, d.index, landing(&d, &k, u))));
    }
    let mut l = gamehud::items(&st.v);
    if !d.moved { if d.from == ON { l.retain(|i| *i != d.key); } else { l.push(d.key.clone()); } return Do::Write("gaming.hud.items", l.into()); }
    let Some(b) = crate::barpage::zone_at(st, d.at.0, d.at.1).filter(|b| b.zone == ON || b.zone == OFF).cloned() else {
        // (out of both: taken off, as on the bar's page)
        if d.from == ON { l.retain(|i| *i != d.key); return Do::Write("gaming.hud.items", l.into()); }
        return Do::Nothing;
    };
    if b.zone == OFF { if d.from == OFF { return Do::Nothing; } l.retain(|i| *i != d.key); return Do::Write("gaming.hud.items", l.into()); }
    let mut i = b.chips.iter().filter(|c| { let (cx, cy) = (c[0] + c[2] / 2.0, c[1] + c[3] / 2.0); cy < d.at.1 - 18.0 || ((cy - d.at.1).abs() <= 18.0 && cx < d.at.0) }).count();
    if d.from == ON { if d.index < i { i -= 1; } l.retain(|x| *x != d.key); }
    l.insert(i.min(l.len()), d.key.clone());
    Do::Write("gaming.hud.items", l.into())
}

/// the words for a key just pressed: what it types, or its name
pub fn label(code: u32, sym: smithay_client_toolkit::seat::keyboard::Keysym) -> String {
    let known = match code {
        1 => "Esc", 14 => "Bksp", 15 => "Tab", 28 => "Enter", 29 => "Ctrl", 97 => "RCtrl", 42 => "Shift", 54 => "RShift", 56 => "Alt", 100 => "AltGr", 57 => "Space", 58 => "Caps", 125 | 126 => "Super",
        96 => "Enter", 102 => "Home", 103 => "Up", 104 => "PgUp", 105 => "Left", 106 => "Right", 107 => "End", 108 => "Down", 109 => "PgDn", 110 => "Ins", 111 => "Del", _ => "",
    };
    if !known.is_empty() { return known.into(); }
    if let Some(c) = sym.key_char().filter(|c| !c.is_control() && !c.is_whitespace()) { return c.to_uppercase().collect(); }
    let n = sym.name().unwrap_or("").trim_start_matches("XK_").trim_start_matches("XF86XK_").replace("dead_", "");
    if n.is_empty() { format!("#{code}") } else { n.chars().take(8).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drag(from: usize, index: usize, key: &str, start: (f32, f32), at: (f32, f32)) -> ZDrag { ZDrag { key: key.into(), from, index, at, start, moved: true } }

    #[test]
    fn a_key_lands_on_half_places_and_swaps() {
        let l = gamehud::preset("4k");
        assert_eq!(landing(&drag(KEYS, 0, "32", (0.0, 0.0), (65.0, 22.0)), &l[0], 40.0), (1.5, 0.5));
        // (onto the third: the two change places)
        let n = dropped(l.clone(), 0, (2.0, 0.0));
        assert_eq!((n[0].x, n[2].x), (2.0, 0.0));
        // (over the others: everything moves so the first is at the top)
        let n = dropped(l.clone(), 0, (0.0, -1.0));
        assert_eq!((n[0].y, n[1].y), (0.0, 1.0));
        // (between two rows: no swap)
        let n = dropped(l, 0, (1.0, 0.5));
        assert_eq!((n[0].x, n[0].y, n[1].x, n[1].y), (0.0, 0.5, 0.0, 0.0));
    }
    #[test]
    fn every_number_is_on_it_or_beside_it() {
        let v = serde_json::json!({ "gaming": { "hud": { "items": ["gpu", "nonsense", "fps", "gpu"] } } });
        assert_eq!(list(&v, ON), ["gpu", "fps"]);
        assert_eq!(list(&v, OFF).len(), gamehud::ITEMS.len() - 2);
    }
}
