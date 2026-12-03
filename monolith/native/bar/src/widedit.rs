//! Arranging the desktop's widgets (`monolith widgets`, Settings → Desktop → Desktop widgets), as
//! the shell's wall/WidgetEditor.qml: every widget drawn where it sits over the wallpaper; drag one
//! to move it, its corner to resize it, × takes it away; + Add puts a new one in the middle of the
//! screen (the kinds and faces this shell draws); Done keeps it all (widgets.items), Esc leaves it
//! as it was. Each widget keeps its own settings (its id, options) as they were.

use serde_json::{json, Value};
use tiny_skia::{Pixmap, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::Painter;

/// what the lock screen can have
pub const LOCK_KINDS: &[(&str, &str, &str, u32, u32)] = &[
    ("clock", "stretched", "Clock (tall digits)", 364, 398),
    ("clock", "lumen", "Clock (dial)", 512, 512),
    ("greeting", "", "Greeting", 460, 100),
];

/// what can be added: (type, face, name, w, h)
pub const KINDS: &[(&str, &str, &str, u32, u32)] = &[
    ("clock", "stretched", "Clock (tall digits)", 364, 398),
    ("clock", "lumen", "Clock (dial)", 512, 512),
    ("greeting", "", "Greeting", 460, 100),
    ("user", "", "You", 340, 180),
    ("wellbeing", "", "Screen time", 636, 282),
    ("media", "round", "Music (record)", 300, 300),
    ("media", "controls", "Music (controls)", 400, 110),
    ("media", "simpleLyrics", "Lyrics", 600, 400),
    ("github", "", "GitHub contributions", 520, 200),
];

/// a kind of widget: its name and its icon (the shell's WidgetLayout.spec)
pub fn type_name(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "clock" => ("Clock", "schedule"), "date" => ("Date", "today"), "weather" => ("Weather", "partly_cloudy_day"), "media" => ("Music", "music_note"),
        "visualizer" => ("Visualiser", "graphic_eq"), "calendar" => ("Calendar", "calendar_month"), "usage" => ("System usage", "monitoring"),
        "cpu" => ("CPU", "developer_board"), "ram" => ("Memory", "memory_alt"), "temp" => ("Temperature", "device_thermostat"), "disk" => ("Disk", "hard_drive"),
        "battery" => ("Battery", "battery_full"), "fingerprint" => ("Fingerprint", "fingerprint"), "github" => ("GitHub", "commit"), "notes" => ("Notes", "sticky_note_2"),
        "text" => ("Text", "text_fields"), "image" => ("Picture", "image"), "user" => ("You", "account_circle"), "greeting" => ("Greeting", "waving_hand"),
        "notifications" => ("Notifications", "notifications"), "wellbeing" => ("Wellbeing", "self_improvement"), _ => ("Widget", "widgets"),
    }
}
/// a kind's looks drawn here (id, name), and the one it has when none is said
pub fn faces(kind: &str) -> (&'static [(&'static str, &'static str)], &'static str) {
    for o in options(kind, "") { if let (key, OptKind::Pick(list, def)) = (o.key, o.kind) { if key == "face" { return (list, def); } } }
    (&[], "")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Item(usize), Remove(usize), Resize(usize), Add, Kind(usize), Done, Cancel, Password, OptPick(usize, usize), OptLess(usize), OptMore(usize), Panel }

/// one of a widget's options: its key (in its opts; "face": its look), its name, what it takes
pub struct Opt { pub key: &'static str, pub label: &'static str, pub kind: OptKind }
pub enum OptKind { Pick(&'static [(&'static str, &'static str)], &'static str), Num { from: f64, to: f64, step: f64, def: f64 } }

/// the options this shell honours for a widget (its look among the faces drawn here, its opacity,
/// and what each face reads)
pub fn options(kind: &str, face: &str) -> Vec<Opt> {
    let mut o = Vec::new();
    match kind {
        "clock" => o.push(Opt { key: "face", label: "Look", kind: OptKind::Pick(&[("stretched", "Tall digits"), ("lumen", "Dial")], "stretched") }),
        "media" => o.push(Opt { key: "face", label: "Look", kind: OptKind::Pick(&[("round", "Record"), ("controls", "Controls"), ("simpleLyrics", "Lyrics")], "controls") }),
        _ => {}
    }
    o.push(Opt { key: "opacity", label: "Opacity", kind: OptKind::Num { from: 0.15, to: 1.0, step: 0.05, def: 1.0 } });
    if kind == "clock" && face != "lumen" { o.push(Opt { key: "mainColor", label: "Main colour", kind: OptKind::Pick(&[("", "The theme's"), ("accent", "Accent"), ("white", "White"), ("black", "Black"), ("primary", "Primary"), ("tertiary", "Tertiary")], "") }); }
    if kind == "user" { o.push(Opt { key: "radius", label: "Rounding", kind: OptKind::Num { from: 0.0, to: 60.0, step: 2.0, def: 24.0 } }); }
    if kind == "wellbeing" || (kind == "media" && face == "controls") { o.push(Opt { key: "background", label: "Background", kind: OptKind::Pick(&[("blur", "Frosted"), ("normal", "Solid"), ("clear", "None")], "blur") }); }
    if kind == "media" && (face == "simpleLyrics" || face == "lyrics") {
        o.push(Opt { key: "lyricsLines", label: "Lines before and after", kind: OptKind::Num { from: 0.0, to: 4.0, step: 1.0, def: 1.0 } });
        o.push(Opt { key: "lyricsAlignment", label: "Alignment", kind: OptKind::Pick(&[("left", "Left"), ("center", "Centre"), ("right", "Right")], "left") });
    }
    o
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag { Move(usize, f32, f32), Resize(usize), Password(f32, f32) }

/// the lock screen's password box (its size; lock.password is its middle, as shares of the screen)
const PW: (f32, f32) = (420.0, 122.0);

pub struct Edit {
    /// the lock screen's widgets (lock.items), not the desktop's
    pub lock: bool,
    /// the items as kept (all their fields), changed as you go
    pub items: Vec<Value>,
    /// each screen's name and logical size
    pub screens: Vec<(String, (f32, f32))>,
    pub drag: Option<Drag>,
    pub hover: Option<Hit>,
    pub adding: bool,
    /// the screen the toolbar and new widgets go on
    pub focused: String,
    pub selected: Option<usize>,
    /// the lock screen's password box: its screen ("": the first) and its middle (shares)
    pub pw: Option<(String, f32, f32)>,
    /// each item's picture, at the size it was drawn
    cache: Vec<Option<(u32, u32, Pixmap)>>,
}

fn load_items(lock: bool) -> Vec<Value> { crate::prefs::load()[if lock { "lock" } else { "widgets" }]["items"].as_array().cloned().unwrap_or_default() }

/// a widget's place and size on its screen, logical: x, y, w, h (and the scale its size is shown at)
fn rect(it: &Value, sw: f32, sh: f32) -> ([f32; 4], f32) {
    let dh = it["dh"].as_f64().unwrap_or(0.0) as f32;
    let k = if dh > 0.0 { (sh / dh).min(1.0) } else { 1.0 };
    let (w, h) = (it["w"].as_f64().unwrap_or(300.0) as f32 * k, it["h"].as_f64().unwrap_or(120.0) as f32 * k);
    ([it["x"].as_f64().unwrap_or(0.0) as f32 * sw, it["y"].as_f64().unwrap_or(0.0) as f32 * sh, w, h], k)
}

fn spec_of(it: &Value) -> Option<crate::widgets::Spec> {
    Some(crate::widgets::Spec { id: it["id"].as_str().unwrap_or("").into(), kind: it["type"].as_str()?.to_string(), face: it["face"].as_str().unwrap_or("").into(), screen: it["screen"].as_str().unwrap_or("").into(),
        x: 0.0, y: 0.0, w: it["w"].as_u64().unwrap_or(300) as u32, h: it["h"].as_u64().unwrap_or(120) as u32, opts: it["opts"].clone(), dh: 0.0 })
}

impl Edit {
    pub fn kinds(&self) -> &'static [(&'static str, &'static str, &'static str, u32, u32)] { if self.lock { LOCK_KINDS } else { KINDS } }

    pub fn new(screens: Vec<(String, (f32, f32))>, focused: String, lock: bool) -> Edit {
        let items = load_items(lock);
        let n = items.len();
        let v = crate::prefs::load();
        let pw = lock.then(|| (v["lock"]["passwordScreen"].as_str().unwrap_or("").to_string(), v["lock"]["password"]["x"].as_f64().unwrap_or(0.5) as f32, v["lock"]["password"]["y"].as_f64().unwrap_or(0.86) as f32));
        Edit { lock, pw, items, screens, drag: None, hover: None, adding: false, focused, selected: None, cache: (0..n).map(|_| None).collect() }
    }

    fn size_of(&self, screen: &str) -> (f32, f32) { self.screens.iter().find(|s| s.0 == screen).map(|s| s.1).or(self.screens.first().map(|s| s.1)).unwrap_or((1920.0, 1080.0)) }

    /// the widgets of a screen (index, rect)
    fn on(&self, screen: &str) -> Vec<(usize, [f32; 4])> {
        let first = self.screens.first().map(|s| s.0.clone()).unwrap_or_default();
        self.items.iter().enumerate().filter(|(_, it)| { let s = it["screen"].as_str().unwrap_or(""); s == screen || (s.is_empty() && screen == first) || (!self.screens.iter().any(|x| x.0 == s) && screen == first) })
            .map(|(i, it)| { let (w, h) = self.size_of(screen); (i, rect(it, w, h).0) }).collect()
    }

    pub fn press(&mut self, screen: &str, hit: Option<Hit>, x: f32, y: f32) -> bool {
        match hit {
            Some(Hit::Remove(i)) => { if i < self.items.len() { self.items.remove(i); self.cache.remove(i); self.selected = None; } }
            Some(Hit::Resize(i)) => { self.drag = Some(Drag::Resize(i)); self.selected = Some(i); }
            Some(Hit::Item(i)) => {
                let (w, h) = self.size_of(screen);
                let r = rect(&self.items[i], w, h).0;
                self.drag = Some(Drag::Move(i, x - r[0], y - r[1]));
                self.selected = Some(i);
            }
            Some(Hit::Add) => self.adding = !self.adding,
            Some(Hit::Kind(k)) => {
                let Some(&(t, f, _, ww, hh)) = self.kinds().get(k) else { return false };
                let (sw, sh) = self.size_of(&self.focused);
                let id: String = format!("n{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
                self.items.push(json!({ "id": id, "type": t, "face": f, "x": ((sw - ww as f32) / 2.0 / sw).max(0.0), "y": ((sh - hh as f32) / 2.0 / sh).max(0.0), "w": ww, "h": hh, "screen": self.focused, "dh": sh }));
                self.cache.push(None);
                self.selected = Some(self.items.len() - 1);
                self.adding = false;
            }
            Some(Hit::Password) => {
                if let Some((_, fx, fy)) = &self.pw {
                    let (w, h) = self.size_of(screen);
                    self.drag = Some(Drag::Password(x - fx * w, y - fy * h));
                    self.selected = None;
                }
            }
            Some(Hit::Panel) => {}
            Some(Hit::OptPick(k, j)) => self.set_opt(k, Some(j), 0.0),
            Some(Hit::OptLess(k)) => self.set_opt(k, None, -1.0),
            Some(Hit::OptMore(k)) => self.set_opt(k, None, 1.0),
            Some(Hit::Done) | Some(Hit::Cancel) => return true,
            None => { self.selected = None; self.adding = false; }
        }
        false
    }

    pub fn motion(&mut self, screen: &str, x: f32, y: f32) {
        let (sw, sh) = self.size_of(screen);
        match self.drag {
            Some(Drag::Move(i, dx, dy)) => {
                let Some(it) = self.items.get_mut(i) else { return };
                let (r, _) = rect(it, sw, sh);
                // (onto this screen: dragged across, it's this screen's now)
                it["screen"] = screen.into();
                it["x"] = (((x - dx).clamp(0.0, (sw - r[2]).max(0.0))) / sw).into();
                it["y"] = (((y - dy).clamp(0.0, (sh - r[3]).max(0.0))) / sh).into();
            }
            Some(Drag::Resize(i)) => {
                let Some(it) = self.items.get_mut(i) else { return };
                let (r, k) = rect(it, sw, sh);
                let (nw, nh) = ((x - r[0]).max(80.0 * k), (y - r[1]).max(60.0 * k));
                it["w"] = ((nw / k).round().clamp(80.0, 1600.0) as u32).into();
                it["h"] = ((nh / k).round().clamp(60.0, 1200.0) as u32).into();
                if let Some(c) = self.cache.get_mut(i) { *c = None; }
            }
            Some(Drag::Password(dx, dy)) => {
                // (kept on the screen; dragged across, it's on this screen now)
                let (cx, cy) = ((x - dx).clamp(PW.0 / 2.0, sw - PW.0 / 2.0), (y - dy).clamp(PW.1 / 2.0, sh - PW.1 / 2.0));
                self.pw = Some((screen.to_string(), cx / sw, cy / sh));
            }
            None => {}
        }
    }

    /// the chosen widget's option `k`: a pick (its j-th choice), or a number a step up or down
    fn set_opt(&mut self, k: usize, pick: Option<usize>, dir: f64) {
        let Some(i) = self.selected else { return };
        let Some(it) = self.items.get_mut(i) else { return };
        let kind = it["type"].as_str().unwrap_or("").to_string();
        let face = it["face"].as_str().unwrap_or("").to_string();
        let opts = options(&kind, &face);
        let Some(o) = opts.get(k) else { return };
        let v: Value = match (&o.kind, pick) {
            (OptKind::Pick(ch, _), Some(j)) => match ch.get(j) { Some((id, _)) => Value::String(id.to_string()), None => return },
            (OptKind::Num { from, to, step, def }, None) => {
                let cur = it["opts"][o.key].as_f64().unwrap_or(*def);
                json!(((((cur + dir * step) / step).round() * step).clamp(*from, *to) * 1000.0).round() / 1000.0)
            }
            _ => return,
        };
        if o.key == "face" { it["face"] = v; }
        else {
            if !it["opts"].is_object() { it["opts"] = json!({}); }
            // ("" for a pick: the setting taken out, the widget's own)
            if v.as_str() == Some("") { if let Some(m) = it["opts"].as_object_mut() { m.remove(o.key); } } else { it["opts"][o.key] = v; }
        }
        if let Some(c) = self.cache.get_mut(i) { *c = None; }
    }

    /// the screen the password box is on
    fn pw_screen(&self) -> Option<String> {
        let (n, _, _) = self.pw.as_ref()?;
        Some(if self.screens.iter().any(|s| &s.0 == n) { n.clone() } else { self.screens.first().map(|s| s.0.clone()).unwrap_or_default() })
    }

    pub fn release(&mut self) { self.drag = None; }

    /// kept: the items as they are now
    pub fn save(&self) -> bool {
        if let Some((n, x, y)) = &self.pw {
            crate::settings::write("lock.password", json!({ "x": x, "y": y }));
            if !n.is_empty() { crate::settings::write("lock.passwordScreen", n.clone().into()); }
        }
        crate::settings::write(if self.lock { "lock.items" } else { "widgets.items" }, Value::Array(self.items.clone()))
    }

}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a screen's editor: its widgets where they sit, outlined; the bar (and the list to add) on the focused one
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    pm.fill(crate::draw::c(0, 0, 0, 70));
    let c = &p.colors;
    let (accent, text, sub) = (c.accent, c.text, c.m("on_surface_variant", (160, 160, 160), 1.0));
    let (frame, card) = (c.frame(), c.card());
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    // (a faint grid, to line things up by)
    for gx in (0..(lw as i32)).step_by(64) { Painter::pill(&mut pm, gx as f32 * s, 0.0, 1.0, lh * s, 0.0, crate::draw::c(255, 255, 255, 12)); }
    for gy in (0..(lh as i32)).step_by(64) { Painter::pill(&mut pm, 0.0, gy as f32 * s, lw * s, 1.0, 0.0, crate::draw::c(255, 255, 255, 12)); }
    let mine = e.on(name);
    let mut handles: Option<[f32; 4]> = None;
    let mut handle_of = 0usize;
    for (i, r) in mine {
        // its picture (drawn once per size)
        let (pw, ph) = ((r[2] * s).round().max(1.0) as u32, (r[3] * s).round().max(1.0) as u32);
        let need = e.cache.get(i).and_then(|c| c.as_ref()).is_none_or(|c| c.0 != pw || c.1 != ph);
        if need {
            if let (Some(spec), Some(mut px)) = (spec_of(&e.items[i]), Pixmap::new(pw, ph)) {
                crate::widgets::paint(p, px.data_mut(), pw, ph, s, &spec, ctx);
                if let Some(slot) = e.cache.get_mut(i) { *slot = Some((pw, ph, px)); }
            }
        }
        let kind = e.items[i]["type"].as_str().unwrap_or("").to_string();
        if !["clock", "greeting", "user", "media", "wellbeing", "github"].contains(&kind.as_str()) {
            Painter::pill(&mut pm, r[0] * s, r[1] * s, r[2] * s, r[3] * s, 12.0 * s, alpha(card, 0.7));
            let tw = p.width(&kind, 12.0 * s) / s;
            p.text_k(&mut pm, &kind, (r[0] + (r[2] - tw) / 2.0) * s, (r[1] + r[3] / 2.0) * s, 12.0 * s, sub, 0);
        }
        // (laid over with the shell's own blend: tiny-skia's draw_pixmap took most of a frame)
        if let Some(Some((_, _, px))) = e.cache.get(i) { crate::draw::blit_over(&mut pm, px, (r[0] * s).round() as i32, (r[1] * s).round() as i32, None); }
        let sel = e.selected == Some(i) || e.hover == Some(Hit::Item(i)) || matches!(e.drag, Some(Drag::Move(j, ..)) | Some(Drag::Resize(j)) if j == i);
        let edge = if sel { accent } else { alpha(text, 0.35) };
        for (x, y, ww, hh) in [(r[0], r[1], r[2], 2.0), (r[0], r[1] + r[3] - 2.0, r[2], 2.0), (r[0], r[1], 2.0, r[3]), (r[0] + r[2] - 2.0, r[1], 2.0, r[3])] {
            Painter::pill(&mut pm, x * s, y * s, ww * s, hh * s, 0.0, edge);
        }
        // (the one drawn last is on top: it takes the click)
        hits.insert(0, (r[0], r[1], r[2], r[3], Hit::Item(i)));
        if sel && (handles.is_none() || e.selected == Some(i)) { handles = Some(r); handle_of = i; }
    }
    // the chosen one's × and corner, over everything
    if let Some(r) = handles {
        let i = handle_of;
        {
            // × to take it away, the corner to resize
            let (bx, by) = (r[0] + r[2] - 14.0, r[1] - 14.0);
            Painter::pill(&mut pm, bx * s, by * s, 28.0 * s, 28.0 * s, 14.0 * s, danger);
            glyph_f(p, &mut pm, "close", bx + 14.0, by + 14.0, 18.0, card, s, true);
            let (cx, cy) = (r[0] + r[2] - 12.0, r[1] + r[3] - 12.0);
            Painter::pill(&mut pm, cx * s, cy * s, 24.0 * s, 24.0 * s, 12.0 * s, accent);
            glyph_f(p, &mut pm, "open_in_full", cx + 12.0, cy + 12.0, 14.0, on_accent, s, true);
            hits.insert(0, (bx, by, 28.0, 28.0, Hit::Remove(i)));
            hits.insert(0, (cx, cy, 24.0, 24.0, Hit::Resize(i)));
        }
    }
    // the lock screen's password box: drag it where it goes
    if e.pw_screen().as_deref() == Some(name) {
        if let Some((_, fx, fy)) = &e.pw {
            let (bx, by) = (fx * lw - PW.0 / 2.0, fy * lh - PW.1 / 2.0);
            let on = matches!(e.drag, Some(Drag::Password(..))) || e.hover == Some(Hit::Password);
            Painter::pill(&mut pm, bx * s, by * s, PW.0 * s, PW.1 * s, 16.0 * s, alpha(frame, 0.85));
            Painter::pill(&mut pm, (bx + PW.0 / 2.0 - 32.0) * s, (by + 4.0) * s, 64.0 * s, 64.0 * s, 32.0 * s, high);
            glyph_f(p, &mut pm, "person", bx + PW.0 / 2.0, by + 36.0, 30.0, sub, s, true);
            Painter::pill(&mut pm, (bx + 20.0) * s, (by + 78.0) * s, (PW.0 - 40.0) * s, 40.0 * s, 12.0 * s, high);
            glyph_f(p, &mut pm, "lock", bx + 42.0, by + 98.0, 17.0, accent, s, true);
            p.text_k(&mut pm, "Password", (bx + 62.0) * s, (by + 98.0) * s, 12.5 * s, sub, 0);
            let edge = if on { accent } else { alpha(text, 0.35) };
            for (x, y, ww, hh) in [(bx, by, PW.0, 2.0), (bx, by + PW.1 - 2.0, PW.0, 2.0), (bx, by, 2.0, PW.1), (bx + PW.0 - 2.0, by, 2.0, PW.1)] {
                Painter::pill(&mut pm, x * s, y * s, ww * s, hh * s, 0.0, edge);
            }
            hits.insert(0, (bx, by, PW.0, PW.1, Hit::Password));
        }
    }
    // the chosen widget's options, beside it
    if let Some(i) = e.selected.filter(|_| e.drag.is_none()) {
        let mine = e.on(name);
        if let Some((_, r)) = mine.iter().find(|(j, _)| *j == i) {
            let it = &e.items[i];
            let (kind, face) = (it["type"].as_str().unwrap_or("").to_string(), it["face"].as_str().unwrap_or("").to_string());
            let opts = options(&kind, &face);
            let pw = 300.0;
            // (rows: a name, then chips or − value +)
            let rows_h: f32 = opts.iter().map(|o| match &o.kind { OptKind::Pick(ch, _) => { let mut x = 0.0; let mut n = 1; for (_, l) in ch.iter() { let w = p.width(l, 11.5 * s) / s + 22.0; if x + w > pw - 28.0 && x > 0.0 { n += 1; x = 0.0; } x += w + 6.0; } 24.0 + n as f32 * 34.0 } OptKind::Num { .. } => 24.0 + 34.0 }).sum();
            let ph = 16.0 + rows_h + 6.0;
            let px = if r[0] + r[2] + 16.0 + pw < lw { r[0] + r[2] + 16.0 } else { (r[0] - 16.0 - pw).max(8.0) };
            let py = r[1].clamp(96.0, (lh - ph - 8.0).max(96.0));
            Painter::pill(&mut pm, px * s, py * s, pw * s, ph * s, 16.0 * s, frame);
            let mut y = py + 14.0;
            let mut local: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
            for (k, o) in opts.iter().enumerate() {
                p.text_k(&mut pm, o.label, (px + 14.0) * s, (y + 9.0) * s, 11.0 * s, sub, 0);
                y += 22.0;
                match &o.kind {
                    OptKind::Pick(ch, def) => {
                        let cur = if o.key == "face" { it["face"].as_str().filter(|x| !x.is_empty()).unwrap_or(def).to_string() } else { it["opts"][o.key].as_str().unwrap_or(def).to_string() };
                        let mut x = px + 14.0;
                        for (j, (id, l)) in ch.iter().enumerate() {
                            let w = p.width(l, 11.5 * s) / s + 22.0;
                            if x + w > px + pw - 14.0 && x > px + 14.0 { x = px + 14.0; y += 34.0; }
                            let on = cur == *id;
                            Painter::pill(&mut pm, x * s, y * s, w * s, 28.0 * s, 14.0 * s, if on { text } else if e.hover == Some(Hit::OptPick(k, j)) { alpha(high, 1.0) } else { alpha(high, 0.7) });
                            p.text_k(&mut pm, l, (x + 11.0) * s, (y + 14.0) * s, 11.5 * s, if on { card } else { text }, if on { 5 } else { 0 });
                            local.push((x, y, w, 28.0, Hit::OptPick(k, j)));
                            x += w + 6.0;
                        }
                        y += 34.0;
                    }
                    OptKind::Num { def, step, .. } => {
                        let cur = it["opts"][o.key].as_f64().unwrap_or(*def);
                        let t = if *step < 1.0 { format!("{:.0} %", cur * 100.0) } else { format!("{}", cur.round()) };
                        for (dx, ic, h) in [(0.0, "remove", Hit::OptLess(k)), (110.0, "add", Hit::OptMore(k))] {
                            Painter::pill(&mut pm, (px + 14.0 + dx) * s, y * s, 28.0 * s, 28.0 * s, 14.0 * s, if e.hover == Some(h) { high } else { alpha(high, 0.7) });
                            glyph_f(p, &mut pm, ic, px + 28.0 + dx, y + 14.0, 15.0, text, s, false);
                            local.push((px + 14.0 + dx, y, 28.0, 28.0, h));
                        }
                        let tw = p.width(&t, 12.0 * s) / s;
                        p.text_k(&mut pm, &t, (px + 14.0 + 69.0 - tw / 2.0) * s, (y + 14.0) * s, 12.0 * s, text, 0);
                        y += 34.0;
                    }
                }
            }
            // (its chips first, then the panel itself: a click on it reaches no widget behind)
            hits.insert(0, (px, py, pw, ph, Hit::Panel));
            for h in local.into_iter().rev() { hits.insert(0, h); }
        }
    }
    if name != e.focused { return hits; }
    // the bar at the top: what this is, + Add, Cancel, Done
    let title = if e.lock { "Lock screen widgets" } else { "Desktop widgets" };
    let bw = 520.0;
    let (bx, by) = ((lw - bw) / 2.0, 24.0);
    Painter::pill(&mut pm, bx * s, by * s, bw * s, 56.0 * s, 18.0 * s, frame);
    glyph_f(p, &mut pm, "widgets", bx + 28.0, by + 28.0, 20.0, text, s, true);
    p.text_k(&mut pm, title, (bx + 48.0) * s, (by + 21.0) * s, 14.0 * s, text, 5);
    p.text_k(&mut pm, "Drag to move · the corner resizes", (bx + 48.0) * s, (by + 39.0) * s, 10.5 * s, sub, 0);
    let mut x = bx + bw - 12.0;
    for (label, hit, primary) in [("Done", Hit::Done, true), ("Cancel", Hit::Cancel, false), ("+ Add", Hit::Add, false)] {
        let w2 = p.width(label, 12.5 * s) / s + 30.0;
        x -= w2;
        let bg = if primary { accent } else if e.hover == Some(hit) || (hit == Hit::Add && e.adding) { high } else { alpha(high, 0.6) };
        Painter::pill(&mut pm, x * s, (by + 11.0) * s, w2 * s, 34.0 * s, 10.0 * s, bg);
        p.text_k(&mut pm, label, (x + 15.0) * s, (by + 28.0) * s, 12.5 * s, if primary { on_accent } else { text }, if primary { 5 } else { 0 });
        hits.insert(0, (x, by + 11.0, w2, 34.0, hit));
        x -= 8.0;
    }
    if e.adding {
        // the list of what can be added
        let (lx, ly, lw2) = (bx + bw - 260.0, by + 64.0, 260.0);
        let kinds = e.kinds();
        let lh2 = kinds.len() as f32 * 36.0 + 12.0;
        Painter::pill(&mut pm, lx * s, ly * s, lw2 * s, lh2 * s, 14.0 * s, frame);
        for (k, (_, _, label, _, _)) in kinds.iter().enumerate() {
            let ry = ly + 6.0 + k as f32 * 36.0;
            if e.hover == Some(Hit::Kind(k)) { Painter::pill(&mut pm, (lx + 6.0) * s, ry * s, (lw2 - 12.0) * s, 34.0 * s, 9.0 * s, high); }
            p.text_k(&mut pm, label, (lx + 18.0) * s, (ry + 17.0) * s, 12.5 * s, text, 0);
            hits.insert(0, (lx + 6.0, ry, lw2 - 12.0, 34.0, Hit::Kind(k)));
        }
    }
    hits
}
