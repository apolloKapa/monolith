//! Notifications: the org.freedesktop.Notifications server (D-Bus, zbus) and the popups' picture.
//! Taken only when no one else has the name (a running notification daemon, Monolith's shell, is
//! left alone).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use calloop::channel::Sender;
use tiny_skia::PixmapMut;
use zbus::zvariant::OwnedValue;

use crate::draw::Painter;

pub const W: u32 = 360;
const PAD: f32 = 14.0;
const GAP: f32 = 8.0;
pub const IN_MS: f32 = 200.0;

#[derive(Clone, Debug)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
    /// (key, label); "default" is a click on the card
    pub actions: Vec<(String, String)>,
    pub critical: bool,
    /// when it goes by itself (None: stays until closed)
    pub expires: Option<Instant>,
    pub born: Instant,
}

pub enum Msg { New(Note), Close(u32) }

struct Server { tx: Sender<Msg>, next: Arc<AtomicU32> }

/// markup out of a body ("<b>x</b>" → "x"), the common entities back
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for ch in s.chars() {
        match ch { '<' => tag = true, '>' => tag = false, _ if !tag => out.push(ch), _ => {} }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into(), "persistence".into()] }

    #[zbus(out_args("name", "vendor", "version", "spec_version"))]
    fn get_server_information(&self) -> (String, String, String, String) {
        ("Monolith".into(), "Monolith".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: String, replaces_id: u32, _app_icon: String, summary: String, body: String,
              actions: Vec<String>, hints: HashMap<String, OwnedValue>, expire_timeout: i32) -> u32 {
        let id = if replaces_id != 0 { replaces_id } else { self.next.fetch_add(1, Ordering::Relaxed) };
        let critical = hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2);
        let ms = match expire_timeout { t if t < 0 => 5000, 0 => 0, t => t as u64 };
        let expires = (!critical && ms > 0).then(|| Instant::now() + Duration::from_millis(ms));
        let actions = actions.chunks(2).filter(|p| p.len() == 2).map(|p| (p[0].clone(), p[1].clone())).collect();
        let _ = self.tx.send(Msg::New(Note { id, app: app_name, summary: plain(&summary), body: plain(&body), actions, critical, expires, born: Instant::now() }));
        id
    }

    fn close_notification(&self, id: u32) { let _ = self.tx.send(Msg::Close(id)); }
}

pub const PATH: &str = "/org/freedesktop/Notifications";
pub const IFACE: &str = "org.freedesktop.Notifications";

/// the server, on the session bus; None when the name is someone else's
pub fn serve(tx: Sender<Msg>) -> Option<zbus::blocking::Connection> {
    let server = Server { tx, next: Arc::new(AtomicU32::new(1)) };
    zbus::blocking::connection::Builder::session().ok()?
        .name(IFACE).ok()?
        .serve_at(PATH, server).ok()?
        .build().map_err(|e| eprintln!("notifications: not taken ({e})")).ok()
}

/// a closed notification said on the bus (reason: 1 expired, 2 dismissed, 3 closed by the app)
pub fn closed(conn: &zbus::blocking::Connection, id: u32, reason: u32) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason));
}
pub fn invoked(conn: &zbus::blocking::Connection, id: u32, key: &str) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key));
}

/// a body in lines that fit `room` (at most three; the last cut short)
fn wrap(p: &mut Painter, text: &str, px: f32, room: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if p.width(&next, px) <= room || cur.is_empty() { cur = next; } else { lines.push(std::mem::take(&mut cur)); cur = word.to_string(); }
        if lines.len() == 3 { break; }
    }
    if !cur.is_empty() && lines.len() < 3 { lines.push(cur); }
    if lines.len() == 3 {
        // (more than fits: the last line cut short)
        let more = text.len() > lines.iter().map(|x| x.len() + 1).sum::<usize>();
        let l = &mut lines[2];
        if more {
            while p.width(&format!("{l}…"), px) > room && l.chars().count() > 1 { l.pop(); }
            l.push('…');
        }
    }
    lines
}

/// how tall each card is (logical px)
pub fn heights(p: &mut Painter, notes: &[Note]) -> Vec<f32> {
    notes.iter().map(|n| {
        let lines = if n.body.is_empty() { 0 } else { wrap(p, &n.body, 13.0, W as f32 - 2.0 * PAD).len() };
        PAD + 16.0 + 22.0 + lines as f32 * 18.0 + if n.actions.iter().any(|a| a.0 != "default") { 40.0 } else { 0.0 } + PAD
    }).collect()
}

pub fn total(h: &[f32]) -> u32 { (h.iter().sum::<f32>() + GAP * h.len().saturating_sub(1) as f32).ceil().max(1.0) as u32 }

/// the cards, newest first; returns each card's box (logical) and which action a box is
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, notes: &[Note], hs: &[f32], hover: Option<u32>)
    -> Vec<(f32, f32, f32, f32, u32, Option<String>)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let mut boxes = Vec::new();
    let mut y = 0.0;
    for (n, ch) in notes.iter().zip(hs) {
        // sliding in from the side as it arrives
        let t = (n.born.elapsed().as_secs_f32() * 1000.0 / IN_MS).clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - t).powi(3);
        let dx = (1.0 - k) * 40.0 * s;
        let (x0, y0, cw, chh) = (dx, y * s, w as f32, ch * s);
        let hov = hover == Some(n.id);
        Painter::pill(&mut pm, x0, y0, cw, chh, 18.0 * s, if n.critical { p.colors.accent } else { p.colors.edge });
        Painter::pill(&mut pm, x0 + s, y0 + s, cw - 2.0 * s, chh - 2.0 * s, 17.0 * s, p.colors.panel);
        if hov { Painter::pill(&mut pm, x0 + s, y0 + s, cw - 2.0 * s, chh - 2.0 * s, 17.0 * s, p.colors.soft); }
        let mut ty = y0 + PAD * s;
        let app = if n.app.is_empty() { "Notification" } else { &n.app };
        p.text(&mut pm, app, x0 + PAD * s, ty + 7.0 * s, 11.5 * s, if n.critical { accent } else { dim }, false);
        ty += 16.0 * s;
        let mut sum = n.summary.clone();
        while p.width(&sum, 14.5 * s) > cw - 2.0 * PAD * s && sum.chars().count() > 2 { sum.pop(); sum.pop(); sum.push('…'); }
        p.text(&mut pm, &sum, x0 + PAD * s, ty + 11.0 * s, 14.5 * s, text, false);
        ty += 22.0 * s;
        for line in wrap(p, &n.body, 13.0 * s, cw - 2.0 * PAD * s) {
            p.text(&mut pm, &line, x0 + PAD * s, ty + 9.0 * s, 13.0 * s, dim, false);
            ty += 18.0 * s;
        }
        boxes.push((0.0, y, W as f32, *ch, n.id, None));
        // its buttons
        let buttons: Vec<&(String, String)> = n.actions.iter().filter(|a| a.0 != "default").take(3).collect();
        if !buttons.is_empty() {
            let bw = (cw - 2.0 * PAD * s - 8.0 * s * (buttons.len() - 1) as f32) / buttons.len() as f32;
            let by = ty + 6.0 * s;
            for (i, (key, label)) in buttons.iter().enumerate() {
                let bx = x0 + PAD * s + i as f32 * (bw + 8.0 * s);
                Painter::pill(&mut pm, bx, by, bw, 30.0 * s, 15.0 * s, p.colors.softer);
                let lw = p.width(label, 13.0 * s);
                p.text(&mut pm, label, bx + (bw - lw) / 2.0, by + 15.0 * s, 13.0 * s, text, false);
                boxes.insert(boxes.len() - 1, (bx / s, by / s, bw / s, 30.0, n.id, Some(key.clone())));
            }
        }
        // fading in with the slide (premultiplied)
        if k < 0.999 {
            let (wi, top, bottom) = (w as usize, y0.max(0.0) as usize, ((y0 + chh) as usize).min(h as usize));
            let data = pm.data_mut();
            let a = (k * 255.0) as u32;
            for b in &mut data[top * wi * 4..bottom * wi * 4] { *b = (*b as u32 * a / 255) as u8; }
        }
        y += ch + GAP;
    }
    boxes
}

/// any card still sliding in (the next frame wanted)
pub fn arriving(notes: &[Note]) -> bool { notes.iter().any(|n| n.born.elapsed().as_secs_f32() * 1000.0 < IN_MS) }

/// the cards' frosted area: each card's rounded shape
pub fn blur_rects(hs: &[f32]) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    let mut y = 0.0f32;
    for h in hs {
        for (x, ry, w, rh) in crate::hub::blur_rects(W as i32, *h as i32, 18) { out.push((x, ry + y as i32, w, rh)); }
        y += h + GAP;
    }
    out
}
