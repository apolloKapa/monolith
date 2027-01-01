//! The widget editor's workbench: your own widget (wcustom.rs) big in the middle of the screen, its
//! pieces at the left, what's chosen of it at the right. A piece is dragged, sized by its edges
//! (it catches on the widget's sides and middle and on the other pieces; Ctrl: freely, Shift: in
//! its shape), put over or under the others, hidden, copied. All of it can be undone.
//! Its settings are the editor's own panel: Edit::options, value and set_opt ask here first.
//! widbench.rs draws it.

use super::*;
use crate::wcustom::{self, at, MOST};

pub struct Build {
    pub i: usize,
    /// the piece chosen (none: the widget itself)
    pub sel: Option<usize>,
    pub undo: Vec<Value>,
    pub redo: Vec<Value>,
    /// the widget before a press or a key: what's undone to, once something came of it
    mark: Option<Value>,
    /// lines it's caught on (up and down, where on the bench)
    pub guides: Vec<(bool, f32)>,
    /// the list of pieces, scrolled so far; how far it can be
    pub scroll: f32,
    pub room: f32,
    /// a piece copied
    clip: Option<Value>,
    /// made just now: left with nothing on it, it goes again
    new: bool,
    /// saved without a name: the one it got, until it's given its own
    named: Option<String>,
}

/// the list of pieces' width, and the room the panels at the sides leave
pub const SIDE_W: f32 = 268.0;
const TOP: f32 = 112.0;

impl Edit {
    pub fn building(&self) -> bool { self.build.is_some() }
    /// onto the workbench with a widget of your own
    pub fn build_open(&mut self, i: usize) {
        if self.items.get(i).is_none_or(|it| it["type"] != wcustom::KIND) { return; }
        self.step(false);
        self.presets_open = false;
        self.selected = Some(i); self.drag = None; self.drop = None; self.field = None; self.cpick = None; self.opt_scroll = 0.0;
        self.build = Some(Build { i, sel: None, undo: Vec::new(), redo: Vec::new(), mark: None, guides: Vec::new(), scroll: 0.0, room: 0.0, clip: self.clip.clone(), new: false, named: None });
    }
    /// a new one, straight onto the workbench
    pub fn build_new(&mut self) { let s = self.focused.clone(); self.add(wcustom::KIND, "empty", &s, None); if let Some(i) = self.selected { self.build_open(i); } if let Some(b) = &mut self.build { b.new = true; } }
    pub fn build_close(&mut self) {
        if self.field.is_some() { self.field_accept(); }
        let bare = self.pieces().is_empty();
        if let Some(b) = self.build.take() { self.clip = b.clip; if b.new && bare { self.remove(b.i); } }
        self.drop = None; self.cpick = None; self.drag = None; self.opt_scroll = 0.0; self.settled += 1;
    }
    /// the widget on the bench: its box on the screen and how much bigger than it is
    pub fn bench(&self, sw: f32, sh: f32) -> Option<([f32; 4], f32)> {
        let (w, h) = wspec::size(self.items.get(self.build.as_ref()?.i)?);
        let (x0, x1) = (16.0 + SIDE_W + 40.0, sw - 16.0 - 380.0 - 40.0);
        let (y0, y1) = (TOP + 24.0, sh - 64.0);
        let z = ((x1 - x0) / w).min((y1 - y0) / h).clamp(0.05, 4.0);
        Some(([(x0 + x1 - w * z) / 2.0, (y0 + y1 - h * z) / 2.0, w * z, h * z].map(f32::round), z))
    }
    pub fn pieces(&self) -> Vec<Value> { self.build.as_ref().and_then(|b| self.items.get(b.i)).map(|it| wcustom::pieces(&it["opts"], it["face"].as_str().unwrap_or(""))).unwrap_or_default() }
    /// the piece chosen, when there is one there
    pub fn piece(&self) -> Option<(usize, Value)> { let j = self.build.as_ref()?.sel?; Some((j, self.pieces().get(j)?.clone())) }
    fn put_pieces(&mut self, l: Vec<Value>) {
        let Some(i) = self.build.as_ref().map(|b| b.i) else { return };
        let Some(it) = self.items.get_mut(i) else { return };
        if !it["opts"].is_object() { it["opts"] = json!({}); }
        it["opts"]["pieces"] = Value::Array(l);
        self.touch(i);
    }
    fn with_piece(&mut self, j: usize, f: impl FnOnce(&mut Value)) { let mut l = self.pieces(); if let Some(o) = l.get_mut(j) { f(o); self.put_pieces(l); } }

    // ── undo ──

    fn shot(&self) -> Option<Value> { let it = self.items.get(self.build.as_ref()?.i)?; Some(json!({ "opts": it["opts"], "face": it["face"], "w": it["w"], "h": it["h"] })) }
    /// before anything's done: how it is now
    pub(super) fn mark(&mut self) { let s = self.shot(); if let Some(b) = &mut self.build { if b.mark.is_none() { b.mark = s; } } }
    /// after it: kept to go back to, if something changed
    pub(super) fn mark_done(&mut self) {
        let now = self.shot();
        let Some(b) = &mut self.build else { return };
        if let Some(m) = b.mark.take() { if Some(&m) != now.as_ref() { b.undo.push(m); if b.undo.len() > 100 { b.undo.remove(0); } b.redo.clear(); } }
    }
    pub(super) fn undo(&mut self, back: bool) {
        let Some(now) = self.shot() else { return };
        let Some(b) = &mut self.build else { return };
        b.mark = None;
        let Some(to) = (if back { &mut b.undo } else { &mut b.redo }).pop() else { return };
        (if back { &mut b.redo } else { &mut b.undo }).push(now);
        let i = b.i;
        if let Some(it) = self.items.get_mut(i) { for k in ["opts", "face", "w", "h"] { it[k] = to[k].clone(); } }
        self.field = None; self.drop = None; self.cpick = None;
        let n = self.pieces().len();
        if let Some(b) = &mut self.build { if b.sel.is_some_and(|j| j >= n) { b.sel = None; } }
        self.touch(i);
    }

    // ── its settings, on the editor's panel ──

    pub(super) fn build_options(&self, i: usize) -> Option<Vec<Opt>> {
        if self.build.as_ref()?.i != i { return None; }
        if let Some((_, o)) = self.piece() { return Some(wcustom::options(&o)); }
        let it = self.items.get(i)?;
        let mut v = wspec::options_for(wcustom::KIND, it["face"].as_str().unwrap_or(""), &it["opts"]);
        v.retain(|o| !matches!(o.ctl, Ctl::Go(_)) && o.key != "blurStrength" && !matches!(o.key.as_str(), "rotation" | "tiltX" | "tiltY"));
        let l = wspec::lim_of(wcustom::KIND, "");
        let at = v.iter().position(|o| o.key == "name").map_or(1, |k| k + 1).min(v.len());
        v.splice(at..at, [wspec::sl("@w", "Width", 320.0, l[0] as f64, l[2] as f64, 10.0), wspec::sl("@h", "Height", 150.0, l[1] as f64, l[3] as f64, 10.0)]);
        Some(v)
    }
    pub(super) fn build_value(&self, i: usize, key: &str) -> Option<Value> {
        if self.build.as_ref()?.i != i { return None; }
        if let Some((_, o)) = self.piece() { return Some(if key == "icon" && o["t"] == "icon" && o[key].is_null() { json!("star") } else { o[key].clone() }); }
        let (w, h) = wspec::size(self.items.get(i)?);
        match key { "@w" => Some(json!(w)), "@h" => Some(json!(h)), _ => None }
    }
    /// true: it was a piece's, or the widget's size
    pub(super) fn build_set(&mut self, i: usize, key: &str, v: &Value) -> bool {
        if self.build.as_ref().is_none_or(|b| b.i != i) { return false; }
        if let Some((j, _)) = self.piece() {
            self.with_piece(j, |o| if let Some(m) = o.as_object_mut() { if v.as_str() == Some("") { m.remove(key); } else { m.insert(key.into(), v.clone()); } });
            return true;
        }
        // (saved a moment ago under a name made up for it: this is its name, there too)
        if key == "name" { if let Some(was) = self.build.as_mut().and_then(|b| b.named.take()) { let new = v.as_str().unwrap_or("").trim().to_string(); if !new.is_empty() && new != was { self.items[i]["opts"]["name"] = json!(new); if crate::ownlib::save(&mut self.items[i]).is_ok() { crate::ownlib::remove_named(&was); } self.touch(i); return true; } } }
        if !matches!(key, "@w" | "@h") { return false; }
        let screen = self.screen_of(i);
        let sh = self.size_of(&screen).1;
        let it = &mut self.items[i];
        let (w, h) = wspec::size(it);
        let n = v.as_f64().unwrap_or(0.0) as f32;
        let (w, h) = wspec::clamp(wcustom::KIND, "", if key == "@w" { n } else { w }, if key == "@h" { n } else { h });
        it["w"] = (w as u32).into(); it["h"] = (h as u32).into(); it["dh"] = sh.into();
        self.touch(i);
        true
    }

    // ── pieces ──

    pub(super) fn piece_add(&mut self, t: &str) {
        let Some((w, h)) = self.build.as_ref().and_then(|b| self.items.get(b.i)).map(wspec::size) else { return };
        let mut l = self.pieces();
        if l.len() >= MOST { return; }
        let mut o = wcustom::fresh(t, w, h);
        // (not right on top of one put there before)
        while l.iter().any(|q| (at(q)[0] - at(&o)[0]).abs() < 0.005 && (at(q)[1] - at(&o)[1]).abs() < 0.005) { let a = at(&o); if a[0] + 0.03 > 0.9 || a[1] + 0.03 > 0.9 { break; } o["x"] = json!(a[0] + 0.03); o["y"] = json!(a[1] + 0.03); }
        l.push(o);
        let n = l.len() - 1;
        self.put_pieces(l);
        self.choose(Some(n));
    }
    pub(super) fn choose(&mut self, j: Option<usize>) { if let Some(b) = &mut self.build { if b.sel != j { b.sel = j; self.opt_scroll = 0.0; self.drop = None; self.cpick = None; self.field = None; } } }
    fn piece_drop(&mut self, j: usize) { let mut l = self.pieces(); if j < l.len() { l.remove(j); self.put_pieces(l); } self.choose(None); }
    fn piece_copy(&mut self, o: Value) {
        let mut l = self.pieces();
        if l.len() >= MOST { return; }
        let (mut o, a) = (o.clone(), at(&o));
        o["x"] = json!((a[0] + 0.04).min(1.0 - a[2] / 2.0)); o["y"] = json!((a[1] + 0.04).min(1.0 - a[3] / 2.0));
        l.push(o);
        let n = l.len() - 1;
        self.put_pieces(l);
        self.choose(Some(n));
    }
    /// over the next one, or under the one before
    fn piece_order(&mut self, j: usize, up: bool) {
        let mut l = self.pieces();
        let to = if up { j + 1 } else { j.wrapping_sub(1) };
        if j >= l.len() || to >= l.len() { return; }
        l.swap(j, to);
        self.put_pieces(l);
        if let Some(b) = &mut self.build { b.sel = b.sel.map(|s| if s == j { to } else if s == to { j } else { s }); }
    }

    /// saved, to add again from the wall. Without a name it gets one, to be typed over
    fn own_save(&mut self) {
        if self.field.is_some() { self.field_accept(); }
        let Some(i) = self.build.as_ref().map(|b| b.i) else { return };
        if self.pieces().is_empty() { return; }
        let mut it = self.items[i].clone();
        if !it["opts"].is_object() { it["opts"] = json!({}); }
        let bare = it["opts"]["name"].as_str().unwrap_or("").trim().is_empty();
        if bare { it["opts"]["name"] = json!(crate::ownlib::new_name()); }
        if let Err(e) = crate::ownlib::save(&mut it) { crate::wengine::notify(crate::i18n::tr("Couldn't save the widget"), &e); return; }
        let name = it["opts"]["name"].as_str().unwrap_or("").to_string();
        self.items[i] = it;
        self.touch(i);
        if !bare { return; }
        self.choose(None);
        self.opt_scroll = 0.0;
        if let Some(k) = self.options(i).iter().position(|o| o.key == "name") { crate::typed::select_all(&name); self.field = Some(Field { k, kind: FieldKind::Text, buf: name.clone() }); }
        if let Some(b) = &mut self.build { b.named = Some(name); }
    }
    /// is the widget on the bench saved as it is now?
    pub fn own_saved(&self) -> bool { self.build.as_ref().and_then(|b| self.items.get(b.i)).is_some_and(crate::ownlib::saved) }

    /// what the bench does with a press; false: not its own
    pub(super) fn build_press(&mut self, hit: Option<Hit>, zone: Option<Zone>, screen: &str, x: f32, y: f32, double: bool) -> bool {
        match hit {
            Some(Hit::Go(k)) => { if let Some(i) = self.selected { if self.options(i).get(k).is_some_and(|o| o.key == "flat") { self.flatten(i); } else { self.build_open(i); } } return true; }
            Some(Hit::Import) => { if self.field.is_some() { self.field_accept(); } self.ask = Some(crate::ownlib::Ask::In); return true; }
            Some(Hit::Export(_) | Hit::Give) => {
                if self.field.is_some() { self.field_accept(); }
                let i = if let Some(Hit::Export(i)) = hit { i } else { self.build.as_ref().map_or(usize::MAX, |b| b.i) };
                self.ask = self.items.get(i).filter(|it| !wcustom::pieces(&it["opts"], it["face"].as_str().unwrap_or("")).is_empty()).cloned().map(crate::ownlib::Ask::Out);
                return true;
            }
            _ => {}
        }
        if self.build.is_none() { return false; }
        let l = self.pieces();
        match hit {
            Some(Hit::Piece(j)) => {
                self.choose(Some(j));
                // (twice: its words, to be typed)
                if double { if let Some((k, o)) = wcustom::options(&l[j]).into_iter().enumerate().find(|(_, o)| matches!(o.key.as_str(), "words" | "label" | "before")) { self.field = Some(Field { k, kind: FieldKind::Text, buf: l[j][&o.key].as_str().unwrap_or("").into() }); return true; } }
                self.drag = Some(Drag::Piece { j, x0: x, y0: y, b0: at(&l[j]) });
            }
            Some(Hit::PieceEdge(j, edges)) => self.drag = Some(Drag::PieceSize { j, edges, x0: x, y0: y, b0: at(&l[j]) }),
            Some(Hit::AddPiece(k)) => if let Some(t) = wcustom::TYPES.get(k) { self.piece_add(t.0); },
            Some(Hit::Row(j)) => self.choose(Some(j)),
            Some(Hit::RowEye(j)) => self.with_piece(j, |o| { let off = o["off"].as_bool() == Some(true); if off { if let Some(m) = o.as_object_mut() { m.remove("off"); } } else { o["off"] = json!(true); } }),
            Some(Hit::RowUp(j)) => self.piece_order(j, true),
            Some(Hit::RowDown(j)) => self.piece_order(j, false),
            Some(Hit::DelPiece) => if let Some((j, _)) = self.piece() { self.piece_drop(j); },
            Some(Hit::Dup) => if let Some((_, o)) = self.piece() { self.piece_copy(o); },
            Some(Hit::Undo) => self.undo(true),
            Some(Hit::Redo) => self.undo(false),
            Some(Hit::Start) => if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Start, at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); },
            Some(Hit::BuildDone) => self.build_close(),
            Some(Hit::Save) => self.own_save(),
            Some(Hit::Bench | Hit::Scrim) | None => self.choose(None),
            Some(Hit::Pieces) => {}
            _ => return false,
        }
        true
    }
    /// ready-made pieces in place of these
    pub(super) fn build_start(&mut self, face: &str) {
        let Some(i) = self.build.as_ref().map(|b| b.i) else { return };
        self.items[i]["face"] = json!(face);
        // (nothing on it before: the size that suits these too)
        if self.pieces().is_empty() { let (w, h) = wspec::default_size(wcustom::KIND, face); self.items[i]["w"] = (w as u32).into(); self.items[i]["h"] = (h as u32).into(); }
        self.choose(None);
        self.put_pieces(wcustom::start(face));
    }

    /// a line near one of `mine` (bench px along one way): how far to it, and where it is
    fn catch(mine: &[f32], lines: &[f32]) -> Option<(f32, f32)> {
        let mut best: Option<(f32, f32)> = None;
        for m in mine { for l in lines { let d = l - m; if d.abs() < 6.0 && best.is_none_or(|b| d.abs() < b.0.abs()) { best = Some((d, *l)); } } }
        best
    }
    /// where the other pieces and the widget itself have their sides and middles (bench px)
    fn bench_lines(&self, skip: usize, r: [f32; 4]) -> (Vec<f32>, Vec<f32>) {
        let (mut xs, mut ys) = (vec![0.0, r[2] / 2.0, r[2]], vec![0.0, r[3] / 2.0, r[3]]);
        for (j, o) in self.pieces().iter().enumerate() { if j == skip || o["off"].as_bool() == Some(true) { continue; } let a = at(o); xs.extend([a[0], a[0] + a[2] / 2.0, a[0] + a[2]].map(|v| v * r[2])); ys.extend([a[1], a[1] + a[3] / 2.0, a[1] + a[3]].map(|v| v * r[3])); }
        (xs, ys)
    }
    /// a piece held: moved, or sized; false: something else is
    pub(super) fn build_motion(&mut self, screen: &str, x: f32, y: f32) -> bool {
        let (j, edges, x0, y0, b0) = match self.drag { Some(Drag::Piece { j, x0, y0, b0 }) => (j, 0, x0, y0, b0), Some(Drag::PieceSize { j, edges, x0, y0, b0 }) => (j, edges, x0, y0, b0), _ => return false };
        let (sw, sh) = self.size_of(screen);
        let Some((r, _)) = self.bench(sw, sh) else { return true };
        let Some(o) = self.pieces().get(j).cloned() else { return true };
        let turn = o["turn"].as_f64().unwrap_or(0.0) as f32;
        let (xs, ys) = self.bench_lines(j, r);
        let (dx, dy) = (x - x0, y - y0);
        let b = [b0[0] * r[2], b0[1] * r[3], b0[2] * r[2], b0[3] * r[3]];
        let mut guides = Vec::new();
        let n = if edges == 0 {
            // (a press that hardly moved: still where it was)
            if dx.hypot(dy) < 3.0 && at(&o) == b0 { return true; }
            let (mut nx, mut ny) = (b[0] + dx, b[1] + dy);
            if !self.ctrl {
                if let Some((d, l)) = Self::catch(&[nx, nx + b[2] / 2.0, nx + b[2]], &xs) { nx += d; guides.push((true, l)); }
                if let Some((d, l)) = Self::catch(&[ny, ny + b[3] / 2.0, ny + b[3]], &ys) { ny += d; guides.push((false, l)); }
            }
            // (its middle stays on the widget: never lost outside it)
            [nx.clamp(-b[2] / 2.0, r[2] - b[2] / 2.0), ny.clamp(-b[3] / 2.0, r[3] - b[3] / 2.0), b[2], b[3]]
        } else {
            let a = turn.to_radians();
            let (co, si) = (a.cos(), a.sin());
            let (mut du, mut dv) = (dx * co + dy * si, -dx * si + dy * co);
            if !self.ctrl && turn == 0.0 {
                if edges & 5 != 0 { let e = if edges & 1 != 0 { b[0] } else { b[0] + b[2] }; if let Some((d, l)) = Self::catch(&[e + du], &xs) { du += d; guides.push((true, l)); } }
                if edges & 10 != 0 { let e = if edges & 2 != 0 { b[1] } else { b[1] + b[3] }; if let Some((d, l)) = Self::catch(&[e + dv], &ys) { dv += d; guides.push((false, l)); } }
            }
            let mut nw = (b[2] + if edges & 4 != 0 { du } else if edges & 1 != 0 { -du } else { 0.0 }).clamp(4.0, r[2] * 2.0);
            let mut nh = (b[3] + if edges & 8 != 0 { dv } else if edges & 2 != 0 { -dv } else { 0.0 }).clamp(4.0, r[3] * 2.0);
            // (Shift on a corner: the shape it had)
            if self.shift && edges & 5 != 0 && edges & 10 != 0 { let k = (nw / b[2]).max(nh / b[3]); (nw, nh) = (b[2] * k, b[3] * k); guides.clear(); }
            // (the side across from the one held stays where it is, turned too)
            let mu = if edges & 4 != 0 { nw - b[2] } else if edges & 1 != 0 { b[2] - nw } else { 0.0 } / 2.0;
            let mv = if edges & 8 != 0 { nh - b[3] } else if edges & 2 != 0 { b[3] - nh } else { 0.0 } / 2.0;
            let (cx, cy) = (b[0] + b[2] / 2.0 + mu * co - mv * si, b[1] + b[3] / 2.0 + mu * si + mv * co);
            [cx - nw / 2.0, cy - nh / 2.0, nw, nh]
        };
        let keep = |v: f32| json!(((v as f64) * 100000.0).round() / 100000.0);
        self.with_piece(j, |o| { o["x"] = keep(n[0] / r[2]); o["y"] = keep(n[1] / r[3]); o["w"] = keep(n[2] / r[2]); o["h"] = keep(n[3] / r[3]); });
        if let Some(b) = &mut self.build { b.guides = guides; }
        true
    }
    /// a key on the bench; false: not one of its
    pub(super) fn build_key(&mut self, sym: Key) -> bool {
        if self.build.is_none() { return false; }
        match sym {
            Key::Esc => { if self.piece().is_some() { self.choose(None); } else { self.build_close(); } }
            Key::Undo => self.undo(true),
            Key::Redo => self.undo(false),
            Key::Delete | Key::Back => if let Some((j, _)) = self.piece() { self.piece_drop(j); },
            Key::Dup => if let Some((_, o)) = self.piece() { self.piece_copy(o); },
            Key::Copy => if let Some((_, o)) = self.piece() { if let Some(b) = &mut self.build { b.clip = Some(o); } },
            Key::Paste => if let Some(o) = self.build.as_ref().and_then(|b| b.clip.clone()) { self.piece_copy(o); },
            Key::Left | Key::Right | Key::Up | Key::Down => if let Some((j, o)) = self.piece() {
                let Some((w, h)) = self.build.as_ref().and_then(|b| self.items.get(b.i)).map(wspec::size) else { return true };
                let d = if self.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match sym { Key::Left => (-d, 0.0), Key::Right => (d, 0.0), Key::Up => (0.0, -d), _ => (0.0, d) };
                let a = at(&o);
                self.with_piece(j, |o| { o["x"] = json!((a[0] + dx / w).clamp(-a[2] / 2.0, 1.0 - a[2] / 2.0)); o["y"] = json!((a[1] + dy / h).clamp(-a[3] / 2.0, 1.0 - a[3] / 2.0)); });
            },
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bench() -> (Edit, ([f32; 4], f32)) {
        let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0))], "A".into(), false);
        e.items.clear(); e.cache.clear();
        e.build_new();
        let b = e.bench(1920.0, 1080.0).unwrap();
        (e, b)
    }
    fn zone(hit: Hit) -> Option<Zone> { Some(Zone { r: [0.0; 4], turn: None, hit }) }
    fn click(e: &mut Edit, hit: Hit) { e.press("A", zone(hit), 500.0, 500.0); e.release("A"); }

    #[test]
    fn a_widget_is_put_together() {
        let (mut e, (r, z)) = bench();
        assert!(e.building() && e.pieces().is_empty());
        assert!(r[0] >= 16.0 + SIDE_W && r[0] + r[2] <= 1920.0 - 396.0 && r[1] > 100.0 && r[1] + r[3] < 1080.0 && z > 1.0, "{r:?} {z}");
        for k in 0..wcustom::TYPES.len() { click(&mut e, Hit::AddPiece(k)); }
        assert_eq!(e.pieces().len(), wcustom::TYPES.len());
        assert_eq!(e.piece().unwrap().1["t"], "button", "the newest is chosen");
        // (dragged: it moves by as much of the widget as the pointer went on the bench, and catches on its middle)
        click(&mut e, Hit::Row(0));
        let was = at(&e.pieces()[0]);
        e.press("A", zone(Hit::Piece(0)), 500.0, 500.0);
        e.ctrl = true; e.motion("A", 500.0 + r[2] * 0.1, 500.0); e.release("A"); e.ctrl = false;
        let now = at(&e.pieces()[0]);
        assert!((now[0] - was[0] - 0.1).abs() < 0.001 && (now[1] - was[1]).abs() < 0.001, "{was:?} {now:?}");
        // (undone, done again)
        e.press("A", zone(Hit::Undo), 0.0, 0.0); e.release("A");
        assert_eq!(at(&e.pieces()[0]), was);
        e.press("A", zone(Hit::Redo), 0.0, 0.0); e.release("A");
        assert_eq!(at(&e.pieces()[0]), now);
        // (sized by its right side: the left stays)
        e.ctrl = true;
        e.press("A", zone(Hit::PieceEdge(0, 4)), 500.0, 500.0); e.motion("A", 480.0, 500.0); e.release("A");
        let s = at(&e.pieces()[0]);
        assert!((s[0] - now[0]).abs() < 0.001 && (now[2] - s[2] - 20.0 / r[2]).abs() < 0.001, "{now:?} {s:?}");
    }

    #[test]
    fn a_piece_is_chosen_set_and_ordered() {
        let (mut e, _) = bench();
        click(&mut e, Hit::AddPiece(0)); click(&mut e, Hit::AddPiece(4));
        let i = e.selected.unwrap();
        // (its settings are the panel's; the widget's own with none chosen)
        assert!(e.options(i).iter().any(|o| o.key == "thickPc"));
        e.set_opt(i, "thickPc", json!(30));
        assert_eq!(e.pieces()[1]["thickPc"], 30);
        assert_eq!(e.value(i, &e.options(i).into_iter().find(|o| o.key == "thickPc").unwrap()), 30);
        assert!(e.items[i]["opts"]["thickPc"].is_null());
        click(&mut e, Hit::RowDown(1));
        assert_eq!((e.pieces()[0]["t"].as_str(), e.piece().unwrap().0), (Some("ring"), 0), "under the text, and still the one chosen");
        click(&mut e, Hit::RowEye(0)); assert_eq!(e.pieces()[0]["off"], true);
        click(&mut e, Hit::Dup); assert_eq!(e.pieces().len(), 3);
        e.key(Key::Delete, None); assert_eq!(e.pieces().len(), 2);
        click(&mut e, Hit::Scrim);
        assert!(e.piece().is_none() && e.options(i).iter().any(|o| o.key == "@w"));
        e.set_opt(i, "@w", json!(500.0)); assert_eq!(e.items[i]["w"], 500);
        // (Delete with none chosen takes nothing away; Esc goes back to the widgets)
        e.key(Key::Delete, None); assert_eq!((e.items.len(), e.pieces().len()), (1, 2));
        e.key(Key::Esc, None); assert!(!e.building() && e.items.len() == 1);
        // (all of it is kept with the widget)
        assert_eq!(e.items[0]["opts"]["pieces"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_held_key_goes_on_but_takes_nothing_away() {
        let (mut e, _) = bench();
        for _ in 0..2 { click(&mut e, Hit::AddPiece(0)); }
        let was = at(&e.pieces()[1]);
        e.key(Key::Right, None);
        for _ in 0..20 { assert!(e.held(Key::Right, false)); e.again = true; e.key(Key::Right, None); }
        let now = at(&e.pieces()[1]);
        assert!((now[0] - was[0] - 21.0 / 300.0).abs() < 0.001, "{was:?} {now:?}");
        e.key(Key::Undo, None);
        assert_eq!(at(&e.pieces()[1]), was, "all of it one step");
        assert!(!e.held(Key::Delete, false) && !e.held(Key::Back, false) && !e.held(Key::Dup, false) && !e.held(Key::Paste, false));
        e.field = Some(Field { k: 0, kind: FieldKind::Text, buf: "abc".into() });
        assert!(e.held(Key::Back, false) && e.held(Key::Other, true) && !e.held(Key::Esc, false));
    }

    #[test]
    fn the_last_undo_is_the_empty_one() {
        let (mut e, _) = bench();
        for k in 0..5 { click(&mut e, Hit::AddPiece(k)); }
        for _ in 0..9 { e.key(Key::Undo, None); }
        assert!(e.pieces().is_empty() && e.piece().is_none());
        for _ in 0..9 { e.key(Key::Redo, None); }
        assert_eq!(e.pieces().len(), 5);
        // (Done with nothing on a new one: it goes)
        let (mut n, _) = bench(); n.build_close(); assert!(n.items.is_empty());
        // (a ready-made start is undone too)
        e.build_start("player"); assert_eq!(e.pieces().len(), 8);
    }
}
