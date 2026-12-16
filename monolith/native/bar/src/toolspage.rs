//! Tools (control center → Tools, the shell's hub/ToolsPage.qml): a timer (a ring that empties as
//! it runs, quick lengths or any, a notification when it's done), your notes (core/Notes.qml's
//! notes.list: pinned first, then the newest; click one to write in it, saved as you type; deleted
//! ones kept in notes.trash) and a unit converter.

use serde_json::{json, Value};
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: f32 = 940.0;
pub const H: f32 = 470.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Preset(u32), Less, More, Start, Pause, NewNote, Note(usize), Pin, Delete, Editor, Kind(usize), From(usize), To(usize), Amount, NotesUp, NotesDown }

/// the page's own state: the note open (its id) and whether you're writing in it (the cursor, in
/// characters), the custom timer length, the converter's choices and amount
#[derive(Clone, Debug, PartialEq)]
pub struct Tools { pub sel: Option<String>, pub editing: bool, pub cursor: usize, pub custom: u32, pub kind: usize, pub from: usize, pub to: usize, pub amount: String, pub amount_on: bool,
    /// the first note the list shows (it shows nine): older ones were out of reach (#64)
    pub notes_top: usize }
impl Default for Tools { fn default() -> Self { Tools { sel: None, editing: false, cursor: 0, custom: 20, kind: 0, from: 0, to: 1, amount: "1".into(), amount_on: false, notes_top: 0 } } }

/// how many notes the list shows at once
pub const NOTES_SHOWN: usize = 9;

/// the timer: its length, what's left (seconds), running, and when it ends while it runs (what's
/// left is read off that: a second taken per tick ended it up to a second early, or late when
/// ticks were missed (#63))
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timer { pub total: u64, pub remaining: u64, pub timing: bool, pub ends: Option<std::time::Instant> }

impl Timer {
    /// paused or going again: what's left kept while it waits, its end set again when it goes
    pub fn pause_toggle(&mut self) {
        if self.timing { self.timing = false; self.ends = None; }
        else { self.timing = true; self.ends = Some(std::time::Instant::now() + std::time::Duration::from_secs(self.remaining)); }
    }
    /// minutes added (its end later too)
    pub fn add(&mut self, secs: u64) {
        self.total += secs;
        self.remaining += secs;
        if let Some(e) = &mut self.ends { *e += std::time::Duration::from_secs(secs); }
    }
}

pub const KINDS: &[(&str, &[(&str, f64)])] = &[
    ("Length", &[("m", 1.0), ("km", 1000.0), ("cm", 0.01), ("mm", 0.001), ("mi", 1609.344), ("ft", 0.3048), ("in", 0.0254)]),
    ("Weight", &[("kg", 1.0), ("g", 0.001), ("lb", 0.45359237), ("oz", 0.028349523)]),
    ("Temperature", &[("°C", 0.0), ("°F", 0.0), ("K", 0.0)]),
    ("Data", &[("MB", 1.0), ("GB", 1000.0), ("TB", 1e6), ("MiB", 1.048576), ("GiB", 1073.741824)]),
];

pub fn convert(kind: usize, from: usize, to: usize, v: f64) -> f64 {
    let Some((name, u)) = KINDS.get(kind) else { return 0.0 };
    if *name == "Temperature" {
        let c = match from { 1 => (v - 32.0) * 5.0 / 9.0, 2 => v - 273.15, _ => v };
        return match to { 1 => c * 9.0 / 5.0 + 32.0, 2 => c + 273.15, _ => c };
    }
    let (Some(a), Some(b)) = (u.get(from), u.get(to)) else { return 0.0 };
    v * a.1 / b.1
}

pub fn fmt(s: u64) -> String { format!("{}:{:02}", s / 60, s % 60) }

#[derive(Clone, Debug, PartialEq)]
pub struct Note { pub id: String, pub title: String, pub content: String, pub pinned: bool, pub updated: u64 }

/// the notes, pinned first, then the most recently changed
pub fn notes() -> Vec<Note> {
    let v = crate::prefs::load();
    let mut l: Vec<Note> = match v["notes"]["list"].as_array() {
        Some(a) => a.iter().filter_map(|n| Some(Note { id: n["id"].as_str()?.to_string(), title: n["title"].as_str().unwrap_or("").into(), content: n["content"].as_str().unwrap_or("").into(), pinned: n["pinned"].as_bool() == Some(true), updated: n["updatedAt"].as_u64().unwrap_or(0) })).collect(),
        None => v["notes"]["text"].as_str().filter(|t| !t.is_empty()).map(|t| vec![Note { id: "n1".into(), title: String::new(), content: t.into(), pinned: false, updated: now() }]).unwrap_or_default(),
    };
    l.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated.cmp(&a.updated)));
    l
}

fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

fn save(l: &[Note]) -> bool {
    let a: Vec<Value> = l.iter().map(|n| json!({ "id": n.id, "title": n.title, "content": n.content, "pinned": n.pinned, "updatedAt": n.updated })).collect();
    crate::settings::write("notes.list", Value::Array(a))
}

pub fn create() -> String {
    let mut l = notes();
    let id = format!("n{:x}", now());
    l.insert(0, Note { id: id.clone(), title: String::new(), content: String::new(), pinned: false, updated: now() });
    let _ = save(&l);
    id
}

/// a note's text saved. Not saved (the settings file couldn't be written): said, once a minute at
/// most, while what's typed stays on screen to copy (#66: it looked saved, and the old text came back)
pub fn set_content(id: &str, content: &str) {
    let mut l = notes();
    if let Some(n) = l.iter_mut().find(|n| n.id == id) {
        if n.content != content {
            n.content = content.to_string();
            n.updated = now();
            if !save(&l) {
                static SAID: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
                let mut s = SAID.lock().unwrap_or_else(|e| e.into_inner());
                if s.is_none_or(|t| t.elapsed().as_secs() >= 60) {
                    *s = Some(std::time::Instant::now());
                    crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "Notes", "Couldn't save your note: copy what you typed somewhere safe"]).spawn());
                }
            }
        }
    }
}

pub fn toggle_pin(id: &str) { let mut l = notes(); if let Some(n) = l.iter_mut().find(|n| n.id == id) { n.pinned = !n.pinned; let _ = save(&l); } }

/// a note taken away (kept in the trash, the last 30, unless it was empty). Only once it's in the
/// trash: if that couldn't be written the note stays, and false says so (#65: it went from the
/// list either way, and could be in neither)
pub fn remove(id: &str) -> bool {
    let l = notes();
    if let Some(n) = l.iter().find(|n| n.id == id) {
        if !n.title.trim().is_empty() || !n.content.trim().is_empty() {
            let v = crate::prefs::load_raw();
            let mut t: Vec<Value> = v["notes"]["trash"].as_array().cloned().unwrap_or_default();
            t.insert(0, json!({ "id": n.id, "title": n.title, "content": n.content, "pinned": n.pinned, "updatedAt": n.updated, "deletedAt": now() }));
            t.truncate(30);
            if !crate::settings::write("notes.trash", Value::Array(t)) {
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Notes", "Couldn't move the note to the trash, so it's kept"]).spawn());
                return false;
            }
        }
    }
    save(&l.into_iter().filter(|n| n.id != id).collect::<Vec<_>>())
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the words of `t` broken into lines that fit `room` (its own line breaks kept); each line's
/// start (in characters)
fn lines(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut at = 0usize;
    for para in t.split('\n') {
        let chars: Vec<char> = para.chars().collect();
        let mut start = 0usize;
        if chars.is_empty() { out.push((at, String::new())); }
        while start < chars.len() {
            let mut end = start;
            while end < chars.len() && p.width(&chars[start..=end].iter().collect::<String>(), px) <= room { end += 1; }
            if end == start { end = start + 1; }
            // (at a space when the line is cut)
            if end < chars.len() { if let Some(sp) = chars[start..end].iter().rposition(|c| *c == ' ') { if sp > 0 { end = start + sp + 1; } } }
            out.push((at + start, chars[start..end].iter().collect()));
            start = end;
        }
        at += chars.len() + 1;
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, wf: f32, t: &Tools, timer: Timer, notes: &[Note], hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let card = c.card();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let x0 = (wf - W) / 2.0;
    let (cw1, cw2, gap) = (250.0, 380.0, 10.0);
    let cw3 = W - cw1 - cw2 - 2.0 * gap;
    let ch = H - 10.0;
    let chip = |p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, label: &str, on: bool, hit: Hit, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| -> f32 {
        let w = p.width(label, 12.0 * s) / s + 22.0;
        Painter::pill(pm, x * s, y * s, w * s, 30.0 * s, 15.0 * s, if on { accent } else if hover == Some(hit) { highest } else { high });
        p.text_k(pm, label, (x + 11.0) * s, (y + 15.0) * s, 12.0 * s, if on { on_accent } else { text }, if on { 5 } else { 0 });
        hits.push((x, y, w, 30.0, hit));
        w
    };
    // ── the timer ──
    let (tx, ty) = (x0, top);
    Painter::pill(pm, tx * s, ty * s, cw1 * s, ch * s, 16.0 * s, card);
    // (a card's title moves in from its corner as far as Roundness makes it cut in)
    let ce = (crate::draw::pad_in(16.0, cw1.min(cw2).min(cw3), ch, 16.0) - 16.0).max(0.0);
    p.text_k(pm, "Timer", (tx + 16.0 + ce) * s, (ty + 22.0) * s, 13.5 * s, text, 5);
    // a ring that empties as the time runs out
    let (rcx, rcy, rr) = (tx + cw1 / 2.0, ty + 150.0, 78.0);
    let frac = if timer.total > 0 { timer.remaining as f32 / timer.total as f32 } else { 0.0 };
    ring(pm, rcx * s, rcy * s, rr * s, 7.0 * s, 1.0, alpha(text, 0.12));
    if frac > 0.0 { ring(pm, rcx * s, rcy * s, rr * s, 7.0 * s, frac, accent); }
    let big = if timer.total > 0 { fmt(timer.remaining) } else { "Timer".into() };
    let bpx = if timer.total > 0 { 34.0 } else { 20.0 };
    let bw = p.width(&big, bpx * s) / s;
    p.text_k(pm, &big, (rcx - bw / 2.0) * s, rcy * s, bpx * s, text, 0);
    let mut cx = tx + 16.0;
    let cy = ty + 250.0;
    for m in [5u32, 10, 25] { cx += chip(p, pm, cx, cy, &format!("{m} min"), false, Hit::Preset(m), &mut hits) + 6.0; }
    // any length: − 20 min + Start
    let cy2 = cy + 40.0;
    Painter::pill(pm, (tx + 16.0) * s, cy2 * s, 30.0 * s, 30.0 * s, 15.0 * s, if hover == Some(Hit::Less) { highest } else { high });
    glyph_f(p, pm, "remove", tx + 31.0, cy2 + 15.0, 16.0, text, s, false);
    hits.push((tx + 16.0, cy2, 30.0, 30.0, Hit::Less));
    let lt = format!("{} min", t.custom);
    let lw = p.width(&lt, 12.5 * s) / s;
    p.text_k(pm, &lt, (tx + 16.0 + 30.0 + (60.0 - lw) / 2.0) * s, (cy2 + 15.0) * s, 12.5 * s, text, 0);
    Painter::pill(pm, (tx + 106.0) * s, cy2 * s, 30.0 * s, 30.0 * s, 15.0 * s, if hover == Some(Hit::More) { highest } else { high });
    glyph_f(p, pm, "add", tx + 121.0, cy2 + 15.0, 16.0, text, s, false);
    hits.push((tx + 106.0, cy2, 30.0, 30.0, Hit::More));
    chip(p, pm, tx + 144.0, cy2, "Start", true, Hit::Start, &mut hits);
    if timer.total > 0 {
        let label = if timer.timing { "Pause" } else if timer.remaining > 0 { "Resume" } else { "Reset" };
        let w = p.width(label, 12.0 * s) / s + 22.0;
        chip(p, pm, rcx - w / 2.0, cy2 + 46.0, label, false, Hit::Pause, &mut hits);
    }
    // ── the notes: the list, and the one open ──
    let (nx, ny) = (x0 + cw1 + gap, top);
    Painter::pill(pm, nx * s, ny * s, cw2 * s, ch * s, 16.0 * s, card);
    p.text_k(pm, "Notes", (nx + 16.0 + ce) * s, (ny + 22.0) * s, 13.5 * s, text, 5);
    Painter::pill(pm, (nx + cw2 - 44.0 - ce) * s, (ny + 8.0) * s, 30.0 * s, 30.0 * s, 15.0 * s, if hover == Some(Hit::NewNote) { highest } else { high });
    glyph_f(p, pm, "add", nx + cw2 - 29.0 - ce, ny + 23.0, 18.0, text, s, false);
    hits.push((nx + cw2 - 44.0 - ce, ny + 8.0, 30.0, 30.0, Hit::NewNote));
    let list_w = 128.0;
    let mut ly = ny + 46.0;
    // (on two lines: on one it ran into the open note's box)
    if notes.is_empty() {
        p.text_k(pm, "No notes yet:", (nx + 16.0) * s, (ny + 70.0) * s, 11.5 * s, sub, 0);
        p.text_k(pm, "+ makes one", (nx + 16.0) * s, (ny + 86.0) * s, 11.5 * s, sub, 0);
    }
    // (more than fit: up and down beside +, newer and older)
    let top_i = t.notes_top.min(notes.len().saturating_sub(NOTES_SHOWN));
    if notes.len() > NOTES_SHOWN {
        for (k, (ic, hh, can)) in [("expand_more", Hit::NotesDown, top_i + NOTES_SHOWN < notes.len()), ("expand_less", Hit::NotesUp, top_i > 0)].into_iter().enumerate() {
            let bx = nx + cw2 - 44.0 - ce - 34.0 * (k as f32 + 1.0);
            Painter::pill(pm, bx * s, (ny + 8.0) * s, 30.0 * s, 30.0 * s, 15.0 * s, if hover == Some(hh) && can { highest } else { high });
            glyph_f(p, pm, ic, bx + 15.0, ny + 23.0, 18.0, if can { text } else { alpha(text, 0.3) }, s, false);
            if can { hits.push((bx, ny + 8.0, 30.0, 30.0, hh)); }
        }
    }
    for (i, n) in notes.iter().enumerate().skip(top_i).take(NOTES_SHOWN) {
        let open = t.sel.as_deref() == Some(n.id.as_str());
        let head = if !n.title.trim().is_empty() { n.title.clone() } else { n.content.lines().find(|l| !l.trim().is_empty()).unwrap_or("Empty note").to_string() };
        let mut h2 = head;
        while p.width(&h2, 11.5 * s) / s > list_w - 30.0 && h2.chars().count() > 1 { h2.pop(); }
        Painter::pill(pm, (nx + 10.0) * s, ly * s, list_w * s, 38.0 * s, 10.0 * s, if open { highest } else if hover == Some(Hit::Note(i)) { high } else { tiny_skia::Color::TRANSPARENT });
        if n.pinned { glyph_f(p, pm, "push_pin", nx + 22.0, ly + 19.0, 13.0, accent, s, true); }
        p.text_k(pm, &h2, (nx + if n.pinned { 32.0 } else { 20.0 }) * s, (ly + 19.0) * s, 11.5 * s, text, if open { 5 } else { 0 });
        hits.push((nx + 10.0, ly, list_w, 38.0, Hit::Note(i)));
        ly += 42.0;
    }
    // the open note: its words, wrapped, a cursor while writing
    let (ex, ey, ew, eh) = (nx + list_w + 18.0, ny + 46.0, cw2 - list_w - 28.0, ch - 56.0);
    Painter::pill(pm, ex * s, ey * s, ew * s, eh * s, 12.0 * s, if t.editing { highest } else { high });
    // (its words keep in from its corners as far as Roundness makes them cut in)
    let ep = crate::draw::pad_in(12.0, ew, eh, 12.0);
    if let Some(n) = t.sel.as_ref().and_then(|id| notes.iter().find(|n| &n.id == id)) {
        hits.push((ex, ey, ew, eh, Hit::Editor));
        let ls = lines(p, &n.content, 12.0 * s, (ew - 2.0 * ep) * s);
        let mut yy = ey + ep + 8.0;
        let total = n.content.chars().count();
        let cur = t.cursor.min(total);
        for (k, (start, l)) in ls.iter().enumerate() {
            if yy > ey + eh - 40.0 - (ep - 12.0) { break; }
            p.text_k(pm, l, (ex + ep) * s, yy * s, 12.0 * s, text, 0);
            let end = start + l.chars().count();
            let next_start = ls.get(k + 1).map_or(usize::MAX, |n| n.0);
            if t.editing && cur >= *start && (cur < next_start || k + 1 == ls.len()) && cur <= end.max(*start) + 1 {
                let before: String = l.chars().take(cur - start).collect();
                let cxp = ex + ep + p.width(&before, 12.0 * s) / s;
                Painter::pill(pm, cxp * s, (yy - 8.0) * s, 1.5 * s, 16.0 * s, 0.0, text);
            }
            yy += 18.0;
        }
        if n.content.is_empty() && !t.editing { p.text_k(pm, "Click to write", (ex + ep) * s, (ey + ep + 8.0) * s, 12.0 * s, sub, 0); }
        // pin it, take it away
        let by = ey + eh - 36.0 - (ep - 12.0);
        let mut bx = ex + ew - 36.0 - (ep - 12.0);
        for (ic, h, col) in [("delete", Hit::Delete, danger), ("push_pin", Hit::Pin, if n.pinned { accent } else { text })] {
            Painter::pill(pm, bx * s, by * s, 28.0 * s, 28.0 * s, 14.0 * s, if hover == Some(h) { highest } else { alpha(card, 0.8) });
            glyph_f(p, pm, ic, bx + 14.0, by + 14.0, 16.0, col, s, n.pinned && h == Hit::Pin);
            hits.insert(0, (bx, by, 28.0, 28.0, h));
            bx -= 34.0;
        }
    } else {
        p.text_k(pm, "Pick a note", (ex + ep) * s, (ey + ep + 8.0) * s, 12.0 * s, sub, 0);
    }
    // ── the converter ──
    let (vx, vy) = (nx + cw2 + gap, top);
    Painter::pill(pm, vx * s, vy * s, cw3 * s, ch * s, 16.0 * s, card);
    p.text_k(pm, "Convert", (vx + 16.0 + ce) * s, (vy + 22.0) * s, 13.5 * s, text, 5);
    let mut kx = vx + 16.0;
    let mut ky = vy + 44.0;
    for (i, (name, _)) in KINDS.iter().enumerate() {
        let w = p.width(name, 12.0 * s) / s + 22.0;
        if kx + w > vx + cw3 - 12.0 { kx = vx + 16.0; ky += 36.0; }
        kx += chip(p, pm, kx, ky, name, t.kind == i, Hit::Kind(i), &mut hits) + 6.0;
    }
    let units = KINDS.get(t.kind).map_or(&[][..], |k| k.1);
    // the amount, typed
    let ay = ky + 46.0;
    Painter::pill(pm, (vx + 16.0) * s, ay * s, (cw3 - 32.0) * s, 38.0 * s, 10.0 * s, if t.amount_on { highest } else { high });
    if t.amount_on { Painter::pill(pm, (vx + 20.0) * s, (ay + 35.0) * s, (cw3 - 40.0) * s, 1.5 * s, 0.0, accent); }
    // (being typed in: its digits arrive one by one and the caret glides, typed.rs)
    let aw = if t.amount_on { p.typed(pm, crate::draw::mid("typed-amount", 0), &t.amount, (vx + 28.0) * s, (ay + 19.0) * s, 14.0 * s, text, 0) / s }
             else { p.text_k(pm, &t.amount, (vx + 28.0) * s, (ay + 19.0) * s, 14.0 * s, text, 0) / s };
    if t.amount_on { Painter::pill(pm, (aw + 1.0) * s, (ay + 10.0) * s, 1.5 * s, 18.0 * s, 0.0, text); }
    hits.push((vx + 16.0, ay, cw3 - 32.0, 38.0, Hit::Amount));
    // from, to
    let mut uy = ay + 50.0;
    for (row, (label, sel)) in [("From", t.from), ("To", t.to)].iter().enumerate() {
        p.text_k(pm, label, (vx + 16.0) * s, (uy + 10.0) * s, 11.0 * s, sub, 0);
        let mut ux = vx + 16.0;
        uy += 22.0;
        for (i, (u, _)) in units.iter().enumerate() {
            let w = p.width(u, 12.0 * s) / s + 22.0;
            if ux + w > vx + cw3 - 12.0 { ux = vx + 16.0; uy += 36.0; }
            ux += chip(p, pm, ux, uy, u, *sel == i, if row == 0 { Hit::From(i) } else { Hit::To(i) }, &mut hits) + 6.0;
        }
        uy += 44.0;
    }
    // the answer
    let v = crate::quicktools::amount(&t.amount);
    let r = convert(t.kind, t.from, t.to, v);
    let rt = if r.is_finite() { format!("{} {}", ((r * 10000.0).round() / 10000.0), units.get(t.to).map_or("", |u| u.0)) } else { "Not a number".to_string() };
    p.text_k(pm, &rt, (vx + 16.0) * s, (uy + 14.0) * s, 20.0 * s, accent, 5);
    hits
}

/// a ring `frac` of the way round, clockwise from the top
fn ring(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, frac: f32, col: tiny_skia::Color) {
    let mut pb = tiny_skia::PathBuilder::new();
    let n = ((frac * 120.0).ceil() as usize).max(2);
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac * i as f32 / n as f32;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: w, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
}
