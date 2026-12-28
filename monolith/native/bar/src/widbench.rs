//! The workbench as it's drawn (what it does: widbuild.rs): the desktop darkened, your own widget
//! big in the middle with its pieces outlined, the pieces to add and the list of them at the left.

use super::*;
use crate::wcustom::{self, at};
use crate::widedit::SIDE_W;

const ROW: f32 = 34.0;

/// room round the widget on its picture: its handles, the size under it
const EDGE: f32 = 46.0;
/// where the bench's picture goes: round the widget and what hangs over its sides, in large steps,
/// so it seldom has to be another size while a piece is carried
pub(super) fn bench_box(e: &Edit, name: &str, lw: f32, lh: f32) -> Option<[f32; 4]> {
    let i = e.build.as_ref()?.i;
    if e.screen_of(i) != name { return None; }
    let (r, _) = e.bench(lw, lh)?;
    let (mut x0, mut y0, mut x1, mut y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
    for o in e.pieces() {
        let (q, turn) = on_bench(&o, r);
        for (x, y) in [(q[0], q[1]), (q[0] + q[2], q[1]), (q[0], q[1] + q[3]), (q[0] + q[2], q[1] + q[3])] { let k = turn_pt(x, y, turn); x0 = x0.min(k.0); y0 = y0.min(k.1); x1 = x1.max(k.0); y1 = y1.max(k.1); }
    }
    const STEP: f32 = 240.0;
    let out = |v: f32| (v / STEP).ceil() * STEP;
    let (x0, y0) = ((r[0] - EDGE - out(r[0] - x0)).max(1.0), (r[1] - EDGE - out(r[1] - y0)).max(1.0));
    let (x1, y1) = ((r[0] + r[2] + EDGE + out(x1 - r[0] - r[2])).min(lw - 1.0), (r[1] + r[3] + EDGE + out(y1 - r[1] - r[3])).min(lh - 1.0));
    Some([x0, y0, x1 - x0, y1 - y0])
}
pub(super) fn bench_key(e: &Edit, bx: Option<[f32; 4]>) -> u64 {
    let Some(b) = &e.build else { return 0 };
    let it = &e.items[b.i];
    let hov = e.hover.filter(|h| matches!(h, Hit::Piece(_) | Hit::PieceEdge(..) | Hit::Row(_) | Hit::RowEye(_) | Hit::RowUp(_) | Hit::RowDown(_)));
    keyed(&(bx, it["opts"].to_string(), it["face"].as_str(), it["w"].to_string(), it["h"].to_string(), b.sel, &b.guides, hov, crate::widedit::minute()))
}
pub(super) fn scrim(ui: &mut Ui, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    ui.pm.fill(alpha(ui.c.frame, 0.95));
    zones.push(Zone { r: [0.0, 0.0, lw, lh], turn: None, hit: Hit::Scrim });
}
/// a piece's box on the bench, and how it's turned
fn on_bench(o: &Value, r: [f32; 4]) -> ([f32; 4], Option<(f32, f32, f32)>) {
    let a = at(o);
    let b = [r[0] + a[0] * r[2], r[1] + a[1] * r[3], a[2] * r[2], a[3] * r[3]];
    let t = o["turn"].as_f64().unwrap_or(0.0) as f32;
    (b, (t != 0.0).then_some((b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, t)))
}
/// the widget on the bench brought up to date (Stage::layers); what changed of it, in its own pixels
pub(super) fn layers(p: &mut Painter, keep: &mut Option<wcustom::Layers>, e: &Edit, ctx: &crate::widgets::Ctx, r: [f32; 4], z: f32, s: f32, tones: u64) -> Vec<[i32; 4]> {
    let Some(b) = &e.build else { return Vec::new() };
    let it = &e.items[b.i];
    let (w, h) = wspec::size(it);
    let Some(mut spec) = spec_of(it, w, h) else { return Vec::new() };
    let (pw, ph) = ((r[2] * s).round().max(1.0) as u32, (r[3] * s).round().max(1.0) as u32);
    let mut card = spec.opts.clone();
    if let Some(m) = card.as_object_mut() { m.remove("pieces"); m.remove("opacity"); }
    // (its own opacity shows on the desktop: here it's all there)
    if let Some(m) = spec.opts.as_object_mut() { m.remove("opacity"); }
    let from = keyed(&(tones, &spec.face, w.to_bits(), h.to_bits(), z.to_bits()));
    let key = keyed(&(from, card.to_string()));
    crate::widgets::custom_layers(p, keep, pw, ph, s * z, &spec, ctx, key, from)
}

/// one thing drawn over the widget: an outline, a line it's caught on, a handle, the size under it
#[derive(Clone, Debug)]
enum What { Ring([f32; 4], Option<(f32, f32, f32)>, Color, f32, bool), Box([f32; 4], f32, Color), Words(String, f32, f32) }
pub(super) struct Mark { key: u64, what: What, pub at: Vec<[f32; 4]> }
impl Mark {
    fn new(what: What) -> Mark {
        let at = match &what {
            // (upright: its four sides, not all that's in it)
            What::Ring(q, None, _, w, _) => { let m = w + 6.0; vec![[q[0] - m, q[1] - m, q[2] + 2.0 * m, 2.0 * m], [q[0] - m, q[1] + q[3] - m, q[2] + 2.0 * m, 2.0 * m], [q[0] - m, q[1] - m, 2.0 * m, q[3] + 2.0 * m], [q[0] + q[2] - m, q[1] - m, 2.0 * m, q[3] + 2.0 * m]] }
            What::Ring(q, turn, _, w, _) => {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for (x, y) in [(q[0], q[1]), (q[0] + q[2], q[1]), (q[0], q[1] + q[3]), (q[0] + q[2], q[1] + q[3])] { let k = turn_pt(x, y, *turn); x0 = x0.min(k.0); y0 = y0.min(k.1); x1 = x1.max(k.0); y1 = y1.max(k.1); }
                let m = w + 6.0;
                vec![[x0 - m, y0 - m, x1 - x0 + 2.0 * m, y1 - y0 + 2.0 * m]]
            }
            What::Box(q, ..) => vec![[q[0] - 1.0, q[1] - 1.0, q[2] + 2.0, q[3] + 2.0]],
            What::Words(_, x, y) => vec![[x - 90.0, y - 14.0, 180.0, 28.0]],
        };
        Mark { key: keyed(&what), what, at }
    }
    fn draw(&self, ui: &mut Ui) {
        match &self.what {
            What::Ring(q, turn, col, w, keep) => ui.outline_kept(*q, *turn, *col, *w, *keep),
            What::Box(q, r, col) => ui.rect(q[0], q[1], q[2], q[3], *r, *col),
            What::Words(t, x, y) => { let c = ui.c.sub; ui.text_c(t, *x, *y, 12.0, c, 0); }
        }
    }
}
/// what isn't in both: the boxes to draw again
pub(super) fn differ(a: &[Mark], b: &[Mark]) -> Vec<[f32; 4]> {
    let has = |l: &[Mark], k: u64| l.iter().any(|m| m.key == k);
    a.iter().filter(|m| !has(b, m.key)).chain(b.iter().filter(|m| !has(a, m.key))).flat_map(|m| m.at.iter().copied()).collect()
}
/// all of it that falls on `ui`'s picture: the widget, then its marks
pub(super) fn bench(ui: &mut Ui, full: Option<&Pixmap>, r: [f32; 4], marks: &[Mark]) {
    let s = ui.s;
    if let Some(px) = full { crate::draw::blit_over(&mut ui.pm, px, ((r[0] - ui.ox) * s).round() as i32, ((r[1] - ui.oy) * s).round() as i32, None); }
    let on = [ui.ox, ui.oy, ui.pm.width() as f32 / s, ui.pm.height() as f32 / s];
    for m in marks { if m.at.iter().any(|q| q[0] < on[0] + on[2] && on[0] < q[0] + q[2] && q[1] < on[1] + on[3] && on[1] < q[1] + q[3]) { m.draw(ui); } }
}
/// the outlines and handles there are now, and where to press
pub(super) fn marks(e: &Edit, c: &Pal, r: [f32; 4], s: f32, zones: &mut Vec<Zone>) -> Vec<Mark> {
    let mut out = Vec::new();
    let Some(b) = &e.build else { return out };
    zones.push(Zone { r, turn: None, hit: Hit::Bench });
    // (upright ones on whole pixels: their sides are kept as pictures then)
    let snap = |q: [f32; 4], turn: Option<(f32, f32, f32)>| if turn.is_some() { q } else { q.map(|v| (v * s).round() / s) };
    let sized = matches!(e.drag, Some(Drag::PieceSize { .. }));
    // (where the widget ends, its card or not)
    out.push(Mark::new(What::Ring(snap(r, None), None, alpha(c.text, 0.22), 1.0, true)));
    let list = e.pieces();
    let hot = match e.hover { Some(Hit::Piece(j) | Hit::PieceEdge(j, _) | Hit::Row(j) | Hit::RowEye(j) | Hit::RowUp(j) | Hit::RowDown(j)) => Some(j), _ => None };
    for (j, o) in list.iter().enumerate() {
        if o["off"].as_bool() == Some(true) && b.sel != Some(j) { continue; }
        let (q, turn) = on_bench(o, r);
        // (thin ones are taken hold of a little beside them too)
        let grow = |v: f32| ((14.0 - v) / 2.0).max(0.0);
        let (gx, gy) = (grow(q[2]), grow(q[3]));
        zones.push(Zone { r: [q[0] - gx, q[1] - gy, q[2] + 2.0 * gx, q[3] + 2.0 * gy], turn, hit: Hit::Piece(j) });
        if b.sel == Some(j) { continue; }
        let lit = hot == Some(j);
        out.push(Mark::new(What::Ring(snap(q, turn), turn, if lit { alpha(c.accent, 0.9) } else { alpha(c.text, 0.14) }, if lit { 1.5 } else { 1.0 }, true)));
    }
    // (the lines it's caught on)
    for (up, v) in &b.guides { out.push(Mark::new(What::Box(if *up { [r[0] + v - 0.5, r[1] - 14.0, 1.0, r[3] + 28.0] } else { [r[0] - 14.0, r[1] + v - 0.5, r[2] + 28.0, 1.0] }, 0.0, c.accent))); }
    if let Some((j, o)) = e.piece() {
        let (q, turn) = on_bench(&o, r);
        let q = snap(q, turn);
        // (a dark line under it: seen over a piece of its own colour too)
        out.push(Mark::new(What::Ring(q, turn, alpha(c.frame, 0.7), 4.0, !sized)));
        out.push(Mark::new(What::Ring(q, turn, c.accent, 2.0, !sized)));
        const T: f32 = 7.0;
        // (its sides, then its corners over them; inside it's moved, however small it is)
        let m = |v: f32| T.min(v / 4.0);
        let (ix, iy) = (m(q[2]), m(q[3]));
        for (edges, x, y, w, h) in [(1u8, q[0] - T, q[1], T + ix, q[3]), (4, q[0] + q[2] - ix, q[1], T + ix, q[3]), (2, q[0], q[1] - T, q[2], T + iy), (8, q[0], q[1] + q[3] - iy, q[2], T + iy)] { zones.push(Zone { r: [x, y, w, h], turn, hit: Hit::PieceEdge(j, edges) }); }
        for (edges, x, y) in [(3u8, q[0], q[1]), (6, q[0] + q[2], q[1]), (9, q[0], q[1] + q[3]), (12, q[0] + q[2], q[1] + q[3])] {
            zones.push(Zone { r: [x - if edges & 1 != 0 { 11.0 } else { ix }, y - if edges & 2 != 0 { 11.0 } else { iy }, 11.0 + ix, 11.0 + iy], turn, hit: Hit::PieceEdge(j, edges) });
            let k = turn_pt(x, y, turn);
            out.push(Mark::new(What::Box([k.0 - 5.0, k.1 - 5.0, 10.0, 10.0], 5.0, c.accent)));
            out.push(Mark::new(What::Box([k.0 - 3.0, k.1 - 3.0, 6.0, 6.0], 3.0, c.frame)));
        }
        for (x, y) in [(q[0] + q[2] / 2.0, q[1]), (q[0] + q[2] / 2.0, q[1] + q[3]), (q[0], q[1] + q[3] / 2.0), (q[0] + q[2], q[1] + q[3] / 2.0)] { if (x != q[0] && x != q[0] + q[2] && q[2] < 44.0) || (y != q[1] && y != q[1] + q[3] && q[3] < 44.0) { continue; } let k = turn_pt(x, y, turn); out.push(Mark::new(What::Box([k.0 - 3.5, k.1 - 3.5, 7.0, 7.0], 3.5, c.accent))); }
    }
    // (how big it is on the desktop)
    let (w, h) = wspec::size(&e.items[b.i]);
    out.push(Mark::new(What::Words(format!("{w:.0} × {h:.0}"), r[0] + r[2] / 2.0, r[1] + r[3] + 28.0)));
    out
}

/// the pieces' panel at the left
pub(super) fn list_box(e: &Edit, name: &str, lh: f32) -> Option<[f32; 4]> {
    let b = e.build.as_ref()?;
    if e.screen_of(b.i) != name { return None; }
    let want = HEAD + if e.pieces().is_empty() { 60.0 } else { e.pieces().len() as f32 * ROW } + 14.0;
    Some([16.0, 112.0, SIDE_W, want.min(lh - 128.0)])
}
const HEAD: f32 = 14.0 + 26.0 + 2.0 * 58.0 + 6.0 + 14.0 + 26.0;
pub(super) fn list_key(e: &Edit, bx: Option<[f32; 4]>) -> u64 {
    let Some(b) = &e.build else { return 0 };
    let hov = e.hover.filter(|h| matches!(h, Hit::AddPiece(_) | Hit::Piece(_) | Hit::Row(_) | Hit::RowEye(_) | Hit::RowUp(_) | Hit::RowDown(_)));
    keyed(&(bx, e.pieces().iter().map(|o| (wcustom::label(o), o["t"].to_string(), o["off"].as_bool())).collect::<Vec<_>>(), b.sel, b.scroll, hov))
}
pub(super) fn list(ui: &mut Ui, e: &mut Edit, bx: [f32; 4], zones: &mut Vec<Zone>) {
    let c = ui.c;
    let [x0, y0, w, h] = bx;
    ui.panel(x0, y0, w, h, 16.0);
    zones.push(Zone { r: bx, turn: None, hit: Hit::Pieces });
    let hov = e.hover;
    let (x, cw) = (x0 + 12.0, w - 24.0);
    let mut y = y0 + 14.0;
    ui.text("Add a piece", x + 2.0, y + 10.0, 12.5, c.accent, 5);
    y += 26.0;
    let tw = (cw - 3.0 * 6.0) / 4.0;
    for (k, (_, name, ic)) in wcustom::TYPES.iter().enumerate() {
        let (tx, ty) = (x + (k % 4) as f32 * (tw + 6.0), y + (k / 4) as f32 * (58.0 + 6.0));
        let hk = ui.hov(Hit::AddPiece(k), hov == Some(Hit::AddPiece(k)));
        ui.rect(tx, ty, tw, 58.0, 11.0, lerp(c.high, c.control, hk));
        ui.icon(ic, tx + tw / 2.0, ty + 22.0, 21.0, lerp(c.text, c.accent, hk), false);
        let t = ui.fit(crate::i18n::tr(name), 10.5, 0, tw - 6.0);
        ui.text_c(&t, tx + tw / 2.0, ty + 45.0, 10.5, c.text, 0);
        zones.push(Zone { r: [tx, ty, tw, 58.0], turn: None, hit: Hit::AddPiece(k) });
    }
    y += 2.0 * 58.0 + 6.0 + 14.0;
    ui.text("On the widget", x + 2.0, y + 10.0, 12.5, c.accent, 5);
    y += 26.0;
    let l = e.pieces();
    if l.is_empty() {
        for (n, t) in ["Nothing yet: add a piece, or", "pick a ready-made start above"].iter().enumerate() { let t = ui.fit(crate::i18n::tr(t), 11.5, 0, cw); ui.text(&t, x + 2.0, y + 10.0 + n as f32 * 18.0, 11.5, c.sub, 0); }
        return;
    }
    let win = [x, y, cw, (y0 + h - 12.0 - y).max(ROW)];
    let Some(b) = &mut e.build else { return };
    b.room = (l.len() as f32 * ROW - win[3]).max(0.0);
    b.scroll = b.scroll.clamp(0.0, b.room);
    let (scroll, sel) = (b.scroll, b.sel);
    let n = l.len();
    ui.sub(win, zones, |u, zs| for (row, (j, o)) in l.iter().enumerate().rev().enumerate() {
        let ry = win[1] - scroll + row as f32 * ROW;
        if ry + ROW < win[1] || ry > win[1] + win[3] { continue; }
        let mine = |h: Option<Hit>| matches!(h, Some(Hit::Row(k) | Hit::RowEye(k) | Hit::RowUp(k) | Hit::RowDown(k)) if k == j);
        let on = sel == Some(j);
        let hk = u.hov(Hit::Row(j), (mine(hov) || hov == Some(Hit::Piece(j))) && !on);
        if on { u.rect(win[0], ry + 1.0, win[2], ROW - 2.0, 9.0, c.cont); } else if hk > 0.01 { u.rect(win[0], ry + 1.0, win[2], ROW - 2.0, 9.0, alpha(c.high, hk)); }
        let off = o["off"].as_bool() == Some(true);
        let ink = alpha(if on { c.on_cont } else { c.text }, if off { 0.45 } else { 1.0 });
        let mid_y = ry + ROW / 2.0;
        zs.push(Zone { r: [win[0], ry, win[2], ROW], turn: None, hit: Hit::Row(j) });
        u.icon(wcustom::type_of(o["t"].as_str().unwrap_or("")).2, win[0] + 17.0, mid_y, 17.0, ink, false);
        // (its buttons while the pointer's on it, or it's the one chosen; a hidden one's eye always)
        let full = on || mine(hov);
        let mut bx = win[0] + win[2] - 27.0;
        for (ic, hit, show) in [(if off { "visibility_off" } else { "visibility" }, Hit::RowEye(j), full || off), ("arrow_downward", Hit::RowDown(j), full && j > 0), ("arrow_upward", Hit::RowUp(j), full && j + 1 < n)] {
            if !show { if full { bx -= 25.0; } continue; }
            let k = u.hov(hit, hov == Some(hit));
            if k > 0.01 { u.rect(bx, mid_y - 12.0, 24.0, 24.0, 8.0, alpha(c.control, k)); }
            u.icon(ic, bx + 12.0, mid_y, 15.0, ink, false);
            zs.push(Zone { r: [bx, mid_y - 12.0, 24.0, 24.0], turn: None, hit });
            bx -= 25.0;
        }
        let name = wcustom::label(o);
        let t = u.fit(&name, 12.0, if on { 5 } else { 0 }, bx + 22.0 - (win[0] + 32.0));
        crate::i18n::as_it_is(|| u.text(&t, win[0] + 32.0, mid_y, 12.0, ink, if on { 5 } else { 0 }));
    });
    if e.build.as_ref().is_some_and(|b| b.room > 0.0) { let all = n as f32 * ROW; let th = (win[3] * win[3] / all).max(20.0); ui.rect(x0 + w - 7.0, win[1] + (win[3] - th) * scroll / (all - win[3]), 3.0, th, 1.5, alpha(c.text, 0.25)); }
}

/// the head of the settings: the piece chosen (copied, taken away), or the widget itself
pub(super) fn head(ui: &mut Ui, e: &mut Edit, b: [f32; 4], zones: &mut Vec<Zone>) {
    let c = ui.c;
    let [x0, y0, w, h] = b;
    ui.panel(x0, y0, w, h, 16.0);
    zones.push(Zone { r: b, turn: None, hit: Hit::Bar });
    let mid_y = y0 + h / 2.0;
    let hp = crate::draw::pad_in(16.0, w, h, 12.0);
    let one = e.piece();
    let (name, icon, under) = match &one { Some((_, o)) => { let t = wcustom::type_of(o["t"].as_str().unwrap_or("")); (wcustom::label(o), t.2, crate::i18n::tr(t.1)) } None => (crate::i18n::tr("The whole widget").to_string(), "dashboard_customize", crate::i18n::tr("Click a piece to change that one")) };
    ui.rect(x0 + hp, mid_y - 18.0, 36.0, 36.0, 18.0, c.cont);
    ui.icon(icon, x0 + hp + 18.0, mid_y, 20.0, c.on_cont, false);
    let mut bx = x0 + w - hp - 32.0;
    if one.is_some() { for (ic, hit, danger) in [("delete", Hit::DelPiece, true), ("content_copy", Hit::Dup, false)] {
        let k = ui.hov(hit, e.hover == Some(hit));
        if danger { if k > 0.01 { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, alpha(c.danger, 0.2 * k)); } } else { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, lerp(c.high, c.control, k)); }
        ui.icon(ic, bx + 16.0, mid_y, 19.0, if danger { c.danger } else { c.text }, false);
        zones.push(Zone { r: [bx, mid_y - 16.0, 32.0, 32.0], turn: None, hit });
        bx -= 38.0;
    } }
    let tx = x0 + hp + 48.0;
    let room = bx + 24.0 - tx;
    let (t, u) = (ui.fit(&name, 14.0, 5, room), ui.fit(under, 11.5, 0, room));
    crate::i18n::as_it_is(|| { ui.text(&t, tx, mid_y - 8.0, 14.0, c.text, 5); ui.text(&u, tx, mid_y + 10.0, 11.5, c.sub, 0); });
}
