//! Networks that log a person in (WPA-Enterprise, "802.1X": a campus, an office, eduroam): the form
//! with a username, a password and the certificate to trust, and the joining. They were shown as any
//! other network, with one field for "the password", and couldn't be joined at all.
//! Everything goes to NetworkManager over D-Bus: a command line can be read by every user (ps).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tiny_skia::{Color, PixmapMut};
use zbus::zvariant::{OwnedValue, Value};

use crate::draw::Painter;
use crate::netpage::{Hit, Spot};

/// whether this network asks who you are (`security`: as nmcli has it, "WPA2 802.1X")
pub fn asks(security: &str) -> bool { security.contains("802.1X") }

/// which certificate the network has to show
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Trust { #[default] System, File, Not, Kept }
/// what the keyboard is on in the form
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum At { #[default] User, Pw, Trust, Server, More, Way, Outer }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press { Field(At), Trust(Trust), Way(usize), More }

/// the ways of logging in: the words, the outer method, the inner one
pub const WAYS: [(&str, &str, &str); 4] = [("PEAP, MSCHAPv2", "peap", "mschapv2"), ("PEAP, GTC", "peap", "gtc"), ("TTLS, PAP", "ttls", "pap"), ("TTLS, MSCHAPv2", "ttls", "mschapv2")];

/// the form, but for the password (that's the page's own, wiped when it's done with)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Login {
    pub ssid: String, pub user: String, pub outer: String, pub server: String, pub file: String,
    pub trust: Trust, pub way: usize, pub more: bool, pub at: At,
    /// a saved profile being changed (its id): changed where it is, all else in it as it was
    pub uuid: String,
    /// that profile has a certificate of its own
    pub had: bool,
}

/// the saved logins read so far (never a password), by their network's name
static KNOWN: Mutex<Vec<Login>> = Mutex::new(Vec::new());

impl Login {
    /// the form for that network: filled in with what's saved of it
    pub fn new(ssid: &str) -> Login {
        let k = KNOWN.lock().ok().and_then(|k| k.iter().find(|l| l.ssid == ssid).cloned());
        let mut l = k.unwrap_or_else(|| Login { ssid: ssid.into(), ..Default::default() });
        l.at = if l.user.is_empty() { At::User } else { At::Pw };
        l
    }
    pub fn field(&mut self) -> Option<&mut String> {
        match self.at { At::User => Some(&mut self.user), At::Server => Some(&mut self.server), At::Outer => Some(&mut self.outer), _ => None }
    }
    fn stops(&self) -> Vec<At> {
        let mut l = vec![At::User, At::Pw, At::Trust];
        if self.trust != Trust::Not { l.push(At::Server); }
        l.push(At::More);
        if self.more { l.extend([At::Way, At::Outer]); }
        l
    }
    /// the next thing in the form (`by` -1: the one before)
    pub fn step(&mut self, by: i32) {
        let l = self.stops();
        let i = l.iter().position(|a| *a == self.at).unwrap_or(0) as i32;
        self.at = l[(i + by).rem_euclid(l.len() as i32) as usize];
    }
    fn trusts(&self) -> Vec<(Trust, String)> {
        let file = std::path::Path::new(&self.file).file_name().map(|f| f.to_string_lossy().into_owned()).filter(|_| self.trust == Trust::File);
        let mut l = vec![(Trust::System, "System".to_string()), (Trust::File, file.unwrap_or_else(|| "A file…".into())), (Trust::Not, "None".into())];
        if self.had { l.insert(0, (Trust::Kept, "Saved".into())); }
        l
    }
    /// Left and Right on the certificate or the way of logging in: the one beside. None: not on one
    pub fn beside(&self, by: i32) -> Option<Press> {
        match self.at {
            At::Trust => { let l = self.trusts(); let i = l.iter().position(|t| t.0 == self.trust)? as i32; Some(Press::Trust(l[(i + by).clamp(0, l.len() as i32 - 1) as usize].0)) }
            At::Way => Some(Press::Way((self.way as i32 + by).clamp(0, WAYS.len() as i32 - 1) as usize)),
            _ => None,
        }
    }
    pub fn ready(&self, pw: &str) -> bool { !self.user.trim().is_empty() && !pw.is_empty() && (self.trust != Trust::File || !self.file.is_empty()) }
    /// what the certificate picked means, in a line; whether it's a warning
    fn about(&self) -> (&'static str, bool) {
        match self.trust {
            Trust::System if self.server.trim().is_empty() => ("The certificates your system trusts. Add the server's name too if your school gives one: it's safer.", false),
            Trust::System => ("The certificates your system trusts, and only for that server.", false),
            Trust::File if self.file.is_empty() => ("Pick the certificate file from your school's Wi-Fi page (.pem, .crt, .cer or .der).", false),
            Trust::File => ("Only a network with this certificate gets your password.", false),
            Trust::Kept => ("The certificate saved with this network.", false),
            Trust::Not => ("Careful: a fake network with the same name could take your password.", true),
        }
    }
}

/// a text that is somebody's own, or in the language picked already: never looked up
#[allow(clippy::too_many_arguments)]
fn raw(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) { p.text_k(pm, &crate::i18n::theirs(t), x, mid, px, col, k); }

const FIELD: f32 = 44.0;
const LABEL: f32 = 18.0;
const ROW: f32 = LABEL + FIELD + 10.0;
/// two things side by side where there's room for them
fn wide(w: f32) -> bool { w >= 620.0 }
/// room for the two lines about the certificate
const NOTE: f32 = 38.0;
/// how tall the form is
pub fn height(l: &Login, w: f32) -> f32 {
    let rows = if wide(w) { 1.0 } else { 2.0 };
    ROW * rows * 2.0 + if l.more { ROW * 2.0 } else { 0.0 } + NOTE + 36.0 + FIELD
}

/// the form drawn, its presses into `hits`. `busy`: joining now; `trouble`: what went wrong
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, l: &Login, pw: &str, reveal: bool, busy: bool, trouble: Option<&str>, hover: Option<&Hit>, hits: &mut Vec<Spot>) {
    let (text, accent) = (p.colors.text, p.colors.accent);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let two = wide(w);
    let cw = if two { (w - 16.0) / 2.0 } else { w };
    let at = |i: usize, y: f32| if two { (x + (cw + 16.0) * i as f32, y) } else { (x, y + ROW * i as f32) };
    let label = |p: &mut Painter, pm: &mut PixmapMut, (fx, fy): (f32, f32), t: &str| { let t = crate::netpage::cut(p, crate::i18n::tr(t), 11.0 * s, 5, (cw - 8.0) * s); p.text_k(pm, &t, (fx + 4.0) * s, (fy + 7.0) * s, 11.0 * s, sub, 5); };
    let edge = |lit: bool, bad: bool| if bad { danger } else if lit { accent } else { control };
    // a field: its icon, what's typed or a hint, the caret when the keys go there
    let field = |p: &mut Painter, pm: &mut PixmapMut, (fx, fy): (f32, f32), which: At, name: &str, ic: &str, v: &str, hint: &str, bad: bool, hits: &mut Vec<Spot>| {
        label(p, pm, (fx, fy), name);
        let fy = fy + LABEL;
        let on = l.at == which && !busy;
        let b = if on || bad { 2.0 } else { 1.0 };
        Painter::pill(pm, fx * s, fy * s, cw * s, FIELD * s, 10.0 * s, edge(on, bad));
        Painter::pill(pm, (fx + b) * s, (fy + b) * s, (cw - 2.0 * b) * s, (FIELD - 2.0 * b) * s, (10.0 - b) * s, high);
        crate::cc::glyph(p, pm, ic, fx + 23.0, fy + 22.0, 18.0, sub, s);
        let tx = fx + 42.0;
        let secret = which == At::Pw;
        let room = cw - 42.0 - if secret { 44.0 } else { 14.0 };
        let shown = if secret && !reveal { "•".repeat(v.chars().count()) } else { v.to_string() };
        let hint = if hint.is_empty() { String::new() } else { crate::netpage::cut(p, hint, 13.0 * s, 0, room * s) };
        let id = crate::draw::mid("typed-wifi-login", which as usize * 2 + (secret && reveal) as usize);
        if on {
            // (longer than its field: its end is what's seen, where the letters come)
            let wide = p.width_k(&shown, 13.0 * s, 0);
            let off = (wide - room * s).max(0.0);
            let end = if off > 0.0 {
                if let Some(mut c) = crate::draw::scratch(pm.width(), pm.height()) {
                    let e = p.typed(&mut c.as_mut(), id, &shown, tx * s - off, (fy + 22.0) * s, 13.0 * s, text, 0);
                    crate::draw::blit_clip(pm, &c, tx * s, fy * s, (room + 2.0) * s, FIELD * s);
                    e
                } else { tx * s + room * s }
            } else { p.typed(pm, id, &shown, tx * s, (fy + 22.0) * s, 13.0 * s, text, 0) } / s;
            let end = end.clamp(tx, tx + room);
            let ha = crate::typed::hint(id, shown.is_empty());
            if ha > 0.01 && !hint.is_empty() { raw(p, pm, &hint, tx * s, (fy + 22.0) * s, 13.0 * s, crate::typed::faded(sub, 0.7 * ha), 0); }
            Painter::pill(pm, (end + 1.0) * s, (fy + 12.0) * s, 1.5 * s, 20.0 * s, 0.0, text);
        } else if shown.is_empty() {
            if !hint.is_empty() { raw(p, pm, &hint, tx * s, (fy + 22.0) * s, 13.0 * s, crate::typed::faded(sub, 0.7), 0); }
        } else {
            let t = crate::netpage::cut(p, &shown, 13.0 * s, 0, room * s);
            raw(p, pm, &t, tx * s, (fy + 22.0) * s, 13.0 * s, text, 0);
        }
        if secret {
            if hover == Some(&Hit::Eye) { Painter::pill(pm, (fx + cw - 38.0) * s, (fy + 6.0) * s, 32.0 * s, 32.0 * s, 10.0 * s, control); }
            crate::cc::glyph(p, pm, if reveal { "visibility_off" } else { "visibility" }, fx + cw - 22.0, fy + 22.0, 18.0, sub, s);
            hits.push((fx + cw - 38.0, fy + 6.0, 32.0, 32.0, Hit::Eye));
        }
        // (after the eye on it: the first one under the pointer is what's pressed)
        hits.push((fx, fy, cw, FIELD, Hit::Login(Press::Field(which))));
    };
    // a choice: all of them in a row, the picked one lit
    let choice = |p: &mut Painter, pm: &mut PixmapMut, (fx, fy, cw): (f32, f32, f32), which: At, name: &str, l2: &[(String, bool, Press)], bad: bool, hits: &mut Vec<Spot>| {
        label(p, pm, (fx, fy), name);
        let fy = fy + LABEL;
        let on = l.at == which && !busy;
        let b = if on || bad { 2.0 } else { 1.0 };
        Painter::pill(pm, fx * s, fy * s, cw * s, FIELD * s, 10.0 * s, edge(on, bad));
        Painter::pill(pm, (fx + b) * s, (fy + b) * s, (cw - 2.0 * b) * s, (FIELD - 2.0 * b) * s, (10.0 - b) * s, high);
        // (each as wide as its words want, what's over shared out: equal ones cut the long names)
        let ws: Vec<f32> = l2.iter().map(|(t, _, _)| p.width_k(crate::i18n::tr(t), 13.0 * s, 5) / s + 16.0).map(|w| w.min(170.0)).collect();
        let sum: f32 = ws.iter().sum();
        let (more, k0) = ((cw - 8.0 - sum).max(0.0) / l2.len() as f32, ((cw - 8.0) / sum).min(1.0));
        let mut next = fx + 4.0;
        for (i, (t, picked, press)) in l2.iter().enumerate() {
            let (sx, sw) = (next, ws[i] * k0 + more);
            next += sw;
            let hit = Hit::Login(*press);
            if *picked || hover == Some(&hit) { Painter::pill(pm, (sx + 1.0) * s, (fy + 5.0) * s, (sw - 2.0) * s, (FIELD - 10.0) * s, 8.0 * s, if *picked { selected } else { control }); }
            let k = if *picked { 5 } else { 0 };
            let t = crate::netpage::cut(p, crate::i18n::tr(t), 13.0 * s, k, (sw - 12.0) * s);
            let tw = p.width_k(&t, 13.0 * s, k) / s;
            raw(p, pm, &t, (sx + (sw - tw) / 2.0) * s, (fy + 22.0) * s, 13.0 * s, text, k);
            hits.push((sx, fy + 2.0, sw, FIELD - 4.0, hit));
        }
    };
    let step = if two { ROW } else { 2.0 * ROW };
    let mut y = y;
    // (what's to be looked at again is what's red: the certificate, or who you are)
    let bad = trouble.is_some();
    let (who, cert) = trouble.map_or((false, false), |t| { let c = (t.contains("certificate") || t.contains("server")) && !t.contains("Check the username"); (!c && !t.contains("another way") && !t.contains("too long"), c) });
    field(p, pm, at(0, y), At::User, "Username", "person", &l.user, "name@school.edu", who, hits);
    field(p, pm, at(1, y), At::Pw, "Password", "key", pw, "", who, hits);
    y += step;
    let t: Vec<(String, bool, Press)> = l.trusts().into_iter().map(|(t, n)| (n, t == l.trust, Press::Trust(t))).collect();
    let a = at(0, y);
    choice(p, pm, (a.0, a.1, cw), At::Trust, "Certificate to trust", &t, cert, hits);
    if l.trust != Trust::Not { field(p, pm, at(1, y), At::Server, "Server's name (if you have it)", "dns", &l.server, "radius.school.edu", false, hits); }
    y += step;
    let (about, careful) = l.about();
    for (i, t) in crate::faces::wrap_pub(p, crate::i18n::tr(about), 11.0 * s, (w - 8.0) * s, 0).iter().take(2).enumerate() { raw(p, pm, t, (x + 4.0) * s, (y + 2.0 + 15.0 * i as f32) * s, 11.0 * s, if careful { danger } else { sub }, 0); }
    y += NOTE - 8.0;
    // (what few schools need, folded)
    let more = Hit::Login(Press::More);
    let mw = p.width_k("More", 13.0 * s, 5) / s + 44.0;
    if hover == Some(&more) || (l.at == At::More && !busy) { Painter::pill(pm, (x - 4.0) * s, y * s, mw * s, 32.0 * s, 10.0 * s, control); }
    p.text_k(pm, "More", (x + 6.0) * s, (y + 16.0) * s, 13.0 * s, text, 5);
    crate::cc::glyph(p, pm, if l.more { "expand_less" } else { "expand_more" }, x - 4.0 + mw - 18.0, y + 16.0, 18.0, sub, s);
    hits.push((x - 4.0, y, mw, 32.0, more));
    y += 44.0;
    if l.more {
        let t: Vec<(String, bool, Press)> = WAYS.iter().enumerate().map(|(i, v)| (v.0.to_string(), i == l.way, Press::Way(i))).collect();
        choice(p, pm, (x, y, w), At::Way, "Way of logging in", &t, false, hits);
        y += ROW;
        field(p, pm, (x, y), At::Outer, "Outer name (anonymous)", "visibility_off", &l.outer, "anonymous@school.edu", false, hits);
        y += ROW;
    }
    let label = if busy { "Connecting…" } else { "Connect" };
    let lw = p.width_k(label, 13.0 * s, 5) / s;
    let bw = (lw + 32.0).max(96.0);
    let ok = !busy && l.ready(pw);
    let a = if ok || busy { 1.0 } else { 0.45 };
    Painter::pill(pm, (x + w - bw) * s, y * s, bw * s, FIELD * s, 10.0 * s, crate::typed::faded(accent, a));
    p.text_k(pm, label, (x + w - bw + (bw - lw) / 2.0) * s, (y + 22.0) * s, 13.0 * s, crate::typed::faded(on_accent, a), 5);
    if ok { hits.push((x + w - bw, y, bw, FIELD, Hit::Connect(l.ssid.clone()))); }
    // (what went wrong may take two lines)
    let note = crate::i18n::tr(trouble.unwrap_or("Enter connects  ·  Tab goes on  ·  Esc cancels"));
    let ls = crate::faces::wrap_pub(p, note, 11.0 * s, (w - bw - 28.0) * s, 0);
    let n = ls.len().min(2);
    for (i, t) in ls.iter().take(2).enumerate() { raw(p, pm, t, (x + 4.0) * s, (y + 22.0 + 15.0 * (i as f32 - (n as f32 - 1.0) / 2.0)) * s, 11.0 * s, if bad { danger } else { sub }, 0); }
}

// ── joining ──

const NM: &str = "org.freedesktop.NetworkManager";
type Section = HashMap<String, OwnedValue>;
type Settings = HashMap<String, Section>;

fn own(v: Value<'_>) -> Option<OwnedValue> { v.try_to_owned().ok() }
fn words(v: Option<&OwnedValue>) -> Option<String> { v.and_then(|v| String::try_from(v.clone()).ok()) }

/// the certificate's file read: NetworkManager keeps its own copy (the file can go, and a service
/// that may not look into your home doesn't have to)
fn certificate(path: &str) -> Result<Vec<u8>, &'static str> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(1 << 20).read_to_end(&mut b)).map_err(|_| "Couldn't read that certificate file.")?;
    // (text, or its bytes as they are; a bundle a browser exports (.p7b) is neither)
    let pem = b.windows(27).any(|w| w == b"-----BEGIN CERTIFICATE-----");
    let der = b.starts_with(&[0x30, 0x82]) && !b.windows(9).any(|w| w == [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02]) && b.len() == 4 + ((b[2] as usize) << 8 | b[3] as usize);
    if pem || der { Ok(b) } else { Err("That file isn't a certificate. It should be a .pem, .crt, .cer or .der file.") }
}

/// the login as NetworkManager has it. `old`: the saved one's, its certificate kept if it's to be
fn section(l: &Login, pw: &str, old: Option<&Section>) -> Result<Section, &'static str> {
    let way = WAYS.get(l.way).unwrap_or(&WAYS[0]);
    let mut m = Section::new();
    let mut put = |k: &str, v: Value<'_>| { if let Some(v) = own(v) { m.insert(k.into(), v); } };
    put("eap", Value::from(vec![way.1]));
    put("phase2-auth", Value::from(way.2));
    put("identity", Value::from(l.user.trim()));
    put("password", Value::from(pw));
    if !l.outer.trim().is_empty() { put("anonymous-identity", Value::from(l.outer.trim())); }
    if l.trust != Trust::Not && !l.server.trim().is_empty() { put("domain-suffix-match", Value::from(l.server.trim())); }
    match l.trust {
        Trust::System => put("system-ca-certs", Value::from(true)),
        Trust::File => put("ca-cert", Value::from(certificate(&l.file)?)),
        Trust::Kept => for k in ["ca-cert", "ca-path", "ca-cert-password", "system-ca-certs"] { if let Some(v) = old.and_then(|o| o.get(k)) { m.insert(k.into(), v.clone()); } },
        Trust::Not => {}
    }
    Ok(m)
}

/// a saved login as the form has it (no password: it isn't asked for)
fn read_back(ssid: &str, uuid: &str, m: &Section) -> Login {
    let g = |k: &str| words(m.get(k)).unwrap_or_default();
    let eap = m.get("eap").and_then(|v| Vec::<String>::try_from(v.clone()).ok()).and_then(|v| v.first().cloned()).unwrap_or_default();
    let inner = [g("phase2-auth"), g("phase2-autheap")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
    let had = m.contains_key("ca-cert") || m.contains_key("ca-path");
    let system = m.get("system-ca-certs").and_then(|v| bool::try_from(v).ok()).unwrap_or(false);
    let way = WAYS.iter().position(|w| w.1 == eap && w.2 == inner).or_else(|| WAYS.iter().position(|w| w.1 == eap)).unwrap_or(0);
    let (server, outer) = ([g("domain-suffix-match"), g("domain-match")].into_iter().find(|x| !x.is_empty()).unwrap_or_default(), g("anonymous-identity"));
    Login { ssid: ssid.into(), user: g("identity"), more: way != 0 || !outer.is_empty(), outer, server, trust: if had { Trust::Kept } else if system { Trust::System } else { Trust::Not }, way, uuid: uuid.into(), had, ..Default::default() }
}

fn profile(conn: &zbus::blocking::Connection, uuid: &str) -> Option<(String, Settings)> {
    let p = crate::bus::proxy(conn, NM, "/org/freedesktop/NetworkManager/Settings".into(), "org.freedesktop.NetworkManager.Settings")?;
    let path: zbus::zvariant::OwnedObjectPath = p.call("GetConnectionByUuid", &uuid).ok()?;
    let c = crate::bus::proxy(conn, NM, path.to_string(), "org.freedesktop.NetworkManager.Settings.Connection")?;
    Some((path.to_string(), c.call("GetSettings", &()).ok()?))
}

/// a saved profile with its password, and whether it's in use on that card: to be put back. None:
/// its password may not be read
fn as_it_was(conn: &zbus::blocking::Connection, path: &str, all: &Settings, card: &zbus::zvariant::OwnedObjectPath) -> Option<(String, Settings, bool)> {
    let c = crate::bus::proxy(conn, NM, path.into(), "org.freedesktop.NetworkManager.Settings.Connection")?;
    let secrets: Settings = c.call("GetSecrets", &"802-1x").ok()?;
    let mut all = all.clone();
    let s = secrets.get("802-1x").filter(|s| !s.is_empty())?;
    all.get_mut("802-1x")?.extend(s.iter().map(|(k, v)| (k.clone(), v.clone())));
    let on = (|| {
        let a: zbus::zvariant::OwnedObjectPath = crate::bus::proxy(conn, NM, card.to_string(), "org.freedesktop.NetworkManager.Device")?.get_property("ActiveConnection").ok()?;
        let p: zbus::zvariant::OwnedObjectPath = crate::bus::proxy(conn, NM, a.to_string(), "org.freedesktop.NetworkManager.Connection.Active")?.get_property("Connection").ok()?;
        Some(p.as_str() == path)
    })().unwrap_or(false);
    Some((path.into(), all, on))
}

/// the saved profiles of a network that goes by a password, whole, to be put back when a new
/// password doesn't work. Only ones whose password may be read: without it there's nothing to keep
pub fn saved(ssid: &str) -> Vec<Settings> {
    let Some(conn) = crate::bus::system() else { return Vec::new() };
    let Some(p) = crate::bus::proxy(&conn, NM, "/org/freedesktop/NetworkManager/Settings".into(), "org.freedesktop.NetworkManager.Settings") else { return Vec::new() };
    let all: Vec<zbus::zvariant::OwnedObjectPath> = p.call("ListConnections", &()).unwrap_or_default();
    all.iter().filter_map(|path| {
        let c = crate::bus::proxy(&conn, NM, path.to_string(), "org.freedesktop.NetworkManager.Settings.Connection")?;
        let mut s: Settings = c.call("GetSettings", &()).ok()?;
        let about = s.get("connection")?;
        if words(about.get("type")).as_deref() != Some("802-11-wireless") || words(about.get("id")).as_deref() != Some(ssid) { return None; }
        const SEC: &str = "802-11-wireless-security";
        if s.contains_key(SEC) {
            let mut secrets: Settings = c.call("GetSecrets", &SEC).ok()?;
            let one = secrets.remove(SEC).filter(|s| !s.is_empty())?;
            s.get_mut(SEC)?.extend(one);
        }
        Some(s)
    }).collect()
}
pub fn put_back(l: Vec<Settings>) {
    if l.is_empty() { return; }
    let Some(conn) = crate::bus::system() else { return };
    let Some(p) = crate::bus::proxy(&conn, NM, "/org/freedesktop/NetworkManager/Settings".into(), "org.freedesktop.NetworkManager.Settings") else { return };
    for s in l { if let Err(e) = p.call_method("AddConnection", &(s,)) { eprintln!("monolith-bar: a saved Wi-Fi network wasn't put back: {e}"); } }
}

/// what's saved of that network's login read, for the form (on a thread)
pub fn remember(ssid: &str, uuid: &str) {
    if uuid.is_empty() { return; }
    let Some(m) = crate::bus::system().and_then(|c| profile(&c, uuid)).and_then(|p| p.1.get("802-1x").cloned()) else { return };
    let l = read_back(ssid, uuid, &m);
    if let Ok(mut k) = KNOWN.lock() { k.retain(|x| x.ssid != ssid); k.push(l); }
}
/// that network's saved login is gone, or is another now
pub fn forget(ssid: &str) { if let Ok(mut k) = KNOWN.lock() { k.retain(|x| x.ssid != ssid); } }
pub fn known(ssid: &str) -> bool { KNOWN.lock().is_ok_and(|k| k.iter().any(|x| x.ssid == ssid)) }

/// joined with that login (on a thread): 0, or what went wrong as `trouble` reads it: in the
/// shell's own words already, after \u{1} (the form stays) or \u{2} (nothing to type again)
pub fn join(l: &Login, pw: &str, dev: &str) -> (i32, String) {
    match joined(l, Some(pw), dev) { Ok(()) => (0, String::new()), Err(e) => (1, e) }
}

/// joined with what's saved. It didn't work: what's saved of it is read, for the form
pub fn rejoin(ssid: &str, uuid: &str, dev: &str) -> (i32, String) {
    remember(ssid, uuid);
    let mut l = Login::new(ssid);
    l.uuid = uuid.into();
    match joined(&l, None, dev) { Ok(()) => (0, String::new()), Err(e) => (1, e) }
}

const NEW: &str = "\u{1}";
const OUT: &str = "\u{2}";

/// `pw` None: the saved one as it is
fn joined(l: &Login, pw: Option<&str>, dev: &str) -> Result<(), String> {
    let gone = |_| format!("{OUT}NetworkManager didn't answer.");
    let conn = zbus::blocking::connection::Builder::system().and_then(|b| b.method_timeout(Duration::from_secs(20)).build()).map_err(gone)?;
    // (closed on every way out: one that was refused left both listeners below, and the connection,
    // behind it for good)
    struct Closed(zbus::blocking::Connection);
    impl Drop for Closed { fn drop(&mut self) { let _ = self.0.clone().close(); } }
    let _closed = Closed(conn.clone());
    let nm = crate::bus::proxy(&conn, NM, "/org/freedesktop/NetworkManager".into(), NM).ok_or_else(|| gone(zbus::Error::InvalidReply))?;
    let refused = |e: zbus::Error| {
        let t = match &e { zbus::Error::MethodError(_, Some(t), _) => t.clone(), _ => e.to_string() };
        if t.contains("rivileges") || t.contains("authorized") { format!("{OUT}Your account isn't allowed to add networks on this computer.") } else { format!("{NEW}{t}") }
    };
    let card: zbus::zvariant::OwnedObjectPath = nm.call("GetDeviceByIpIface", &dev).map_err(|_| format!("{OUT}Couldn't find the Wi-Fi adapter."))?;
    // (listening before it starts: the card's own reasons, and, where the Wi-Fi service lets you hear
    // them (it's up to the distro), the login's steps. The connection closed: both threads end)
    let (tx, rx) = std::sync::mpsc::channel::<Heard>();
    let listen = |rule: String, make: fn(&zbus::Message) -> Option<Heard>| {
        let tx = tx.clone();
        let Ok(it) = zbus::MatchRule::try_from(rule.as_str()).map(|r| r.to_owned()).and_then(|r| zbus::blocking::MessageIterator::for_match_rule(r, &conn, None)) else { return };
        std::thread::spawn(move || for m in it { let Ok(m) = m else { return }; if let Some(h) = make(&m) { if tx.send(h).is_err() { return; } } });
    };
    listen(format!("type='signal',interface='org.freedesktop.NetworkManager.Device',member='StateChanged',path='{card}'"), |m| m.body().deserialize::<(u32, u32, u32)>().ok().map(|x| Heard::Card(x.0, x.2)));
    listen("type='signal',interface='fi.w1.wpa_supplicant1.Interface',member='EAP'".into(), |m| m.body().deserialize::<(String, String)>().ok().map(|x| Heard::Step(x.0, x.1)));

    // a saved one: changed where it is. Else a new one, gone again if it doesn't work
    let old = if l.uuid.is_empty() { None } else { profile(&conn, &l.uuid) };
    let mut before: Option<(String, Settings, bool)> = None;
    let (added, active) = if let Some((path, mut all)) = old {
        if let Some(pw) = pw {
            before = as_it_was(&conn, &path, &all, &card);
            let login = section(l, pw, all.get("802-1x")).map_err(|e| format!("{NEW}{e}"))?;
            all.insert("802-1x".into(), login);
            let c = crate::bus::proxy(&conn, NM, path.clone(), "org.freedesktop.NetworkManager.Settings.Connection").ok_or_else(|| gone(zbus::Error::InvalidReply))?;
            c.call_method("Update2", &(all, 1u32, HashMap::<&str, Value>::new())).map_err(refused)?;
        }
        let root = zbus::zvariant::ObjectPath::try_from("/").map_err(|e| e.to_string())?;
        let p = zbus::zvariant::ObjectPath::try_from(path).map_err(|e| e.to_string())?;
        let a: zbus::zvariant::OwnedObjectPath = match nm.call("ActivateConnection", &(p, &card, root)) {
            Ok(a) => a,
            // (refused after the new login was saved: the saved one as it was)
            Err(e) => {
                if let Some((path, all, _)) = before {
                    let c = crate::bus::proxy(&conn, NM, path, "org.freedesktop.NetworkManager.Settings.Connection");
                    let _ = c.map(|c| c.call_method("Update2", &(all, 1u32, HashMap::<&str, Value>::new())));
                }
                return Err(refused(e));
            }
        };
        (None, a.to_string())
    } else {
        let login = section(l, pw.unwrap_or(""), None).map_err(|e| format!("{NEW}{e}"))?;
        let sec = |v: Vec<(&str, Value<'_>)>| -> Section { v.into_iter().filter_map(|(k, v)| Some((k.to_string(), own(v)?))).collect() };
        let all: Settings = HashMap::from([
            ("connection".to_string(), sec(vec![("id", Value::from(l.ssid.as_str())), ("type", Value::from("802-11-wireless"))])),
            ("802-11-wireless".to_string(), sec(vec![("ssid", Value::from(l.ssid.as_bytes().to_vec()))])),
            ("802-11-wireless-security".to_string(), sec(vec![("key-mgmt", Value::from("wpa-eap"))])),
            ("802-1x".to_string(), login),
            ("ipv4".to_string(), sec(vec![("method", Value::from("auto"))])),
            ("ipv6".to_string(), sec(vec![("method", Value::from("auto"))])),
        ]);
        let root = zbus::zvariant::ObjectPath::try_from("/").map_err(|e| e.to_string())?;
        let (path, a, _): (zbus::zvariant::OwnedObjectPath, zbus::zvariant::OwnedObjectPath, HashMap<String, OwnedValue>) =
            nm.call("AddAndActivateConnection2", &(all, &card, root, HashMap::<&str, Value>::new())).map_err(refused)?;
        (Some(path.to_string()), a.to_string())
    };
    let running = active.clone();
    let run = crate::bus::proxy(&conn, NM, active, "org.freedesktop.NetworkManager.Connection.Active");
    // (for looking into it: never the password)
    let told = std::env::var_os("MONOLITH_WIFI_LOG").is_some();
    let (start, mut heard, mut ok) = (Instant::now(), Vec::new(), false);
    // (activated 2; going or gone 3 and 4, or no such connection any more)
    while start.elapsed() < Duration::from_secs(45) {
        match run.as_ref().and_then(|r| r.get_property::<u32>("State").ok()) { Some(2) => { ok = true; break; } Some(0 | 1) => {} _ => break }
        if let Ok(h) = rx.recv_timeout(Duration::from_millis(250)) { if told { eprintln!("wifi login: {:.1} s {h:?}", start.elapsed().as_secs_f32()); } let no = refusal(&h); heard.push(h); if no { break; } }
    }
    let late = start.elapsed() >= Duration::from_secs(45);
    if !ok {
        // (the last reasons may come a moment after)
        while let Ok(h) = rx.recv_timeout(Duration::from_millis(200)) { heard.push(h); if heard.len() > 200 { break; } }
        // (a saved login that was changed to one that doesn't work: as it was again, and used again
        // if it was in use; without its old password known, at least not tried on and on)
        if let Some((path, all, on)) = before {
            let c = crate::bus::proxy(&conn, NM, path.clone(), "org.freedesktop.NetworkManager.Settings.Connection");
            let _ = c.map(|c| c.call_method("Update2", &(all, 1u32, HashMap::<&str, Value>::new())));
            if let (true, Ok(p), Ok(root)) = (on, zbus::zvariant::ObjectPath::try_from(path), zbus::zvariant::ObjectPath::try_from("/")) { let _ = nm.call_method("ActivateConnection", &(p, &card, root)); }
            else if let Ok(a) = zbus::zvariant::ObjectPath::try_from(running.clone()) { let _ = nm.call_method("DeactivateConnection", &(a,)); }
        } else if added.is_none() { if let Ok(a) = zbus::zvariant::ObjectPath::try_from(running.clone()) { let _ = nm.call_method("DeactivateConnection", &(a,)); } }
        if let Some(c) = added.and_then(|p| crate::bus::proxy(&conn, NM, p, "org.freedesktop.NetworkManager.Settings.Connection")) { let _ = c.call_method("Delete", &()); }
    }
    if told { eprintln!("wifi login: ok {ok} after {:.1} s: {heard:?}", start.elapsed().as_secs_f32()); }
    if ok { forget(&l.ssid); return Ok(()); }
    let w = why(&heard, l, late);
    Err(if pw.is_none() && w.contains("That username or password") { format!("{NEW}The saved password no longer works. Enter the new one.") } else { w })
}

#[derive(Clone, PartialEq, Debug)]
enum Heard { Card(u32, u32), Step(String, String) }

/// a step that says no: over at once (NetworkManager tries the same login again, 15 seconds more, and
/// some schools lock an account after a few wrong ones)
fn refusal(h: &Heard) -> bool { matches!(h, Heard::Step(a, b) if (a == "completion" && b == "failure") || (a == "remote certificate verification" && b != "success")) }

/// what went wrong, from what was heard on the way
fn why(heard: &[Heard], l: &Login, late: bool) -> String {
    let step = |k: &str| heard.iter().rev().find_map(|h| match h { Heard::Step(a, b) if a == k => Some(b.to_lowercase()), _ => None });
    let card = |r: &[u32]| heard.iter().any(|h| matches!(h, Heard::Card(_, x) if r.contains(x)));
    if let Some(c) = step("remote certificate verification").filter(|c| c != "success") {
        return format!("{NEW}{}", if c.contains("match") || c.contains("domain") || c.contains("subject") { "The network's certificate is for another server than the name you typed. Check the server's name." }
            else if c.contains("expired") || c.contains("not yet valid") { "The network's certificate is out of date (or this computer's clock is wrong)." }
            else if l.trust == Trust::System { "This computer doesn't know the network's certificate. Get the certificate file from your school's Wi-Fi page and pick it with \"A file…\"." }
            else { "The network showed another certificate than the one you picked. It may be the wrong file, or a fake network." });
    }
    let taken = heard.iter().any(|h| matches!(h, Heard::Step(a, _) if a == "accept proposed method"));
    if !taken && step("refuse proposed method").is_some() { return format!("{NEW}This network logs people in another way. Try another one under More, Way of logging in."); }
    if step("completion").is_some_and(|c| c == "failure") { return format!("{NEW}That username or password didn't work. Check them and try again."); }
    if card(&[53]) { return format!("{OUT}This network is out of range now."); }
    // (15 to 17: the login went well, no address came)
    if card(&[5, 15, 16, 17]) { return format!("{OUT}Logged in, but the network gave no address. Try again in a moment."); }
    if late { return format!("{NEW}It took too long to connect. Check the login, or try again closer to the router."); }
    if l.trust == Trust::Not { return format!("{NEW}The network refused the login. Check the username and password; some networks need another way under More."); }
    format!("{NEW}The network refused the login. Check the username and password. If they're right, it's the certificate: pick your school's file.")
}

// ── the form's keys and presses ──

impl super::App {
    /// the network opened on the page asks for a login
    pub fn login_on(&self) -> bool {
        self.hub.as_ref().is_some_and(|h| h.net.asking && h.net.open.as_ref().is_some_and(|o| h.net_data.nets.iter().any(|n| &n.ssid == o && asks(&n.security))))
    }
    pub fn login_key(&mut self, e: &super::KeyEvent) {
        use super::Keysym as K;
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(h) = &mut self.hub else { return };
        let st = &mut h.net;
        let on_field = matches!(st.login.at, At::User | At::Pw | At::Server | At::Outer);
        match e.keysym {
            K::Escape => { st.open = None; st.error = None; st.asking = false; crate::secure::wipe(&mut st.pw); }
            K::ISO_Left_Tab => st.login.step(-1),
            K::Tab => st.login.step(if shift { -1 } else { 1 }),
            K::Up | K::KP_Up => st.login.step(-1),
            K::Down | K::KP_Down => st.login.step(1),
            K::Left | K::KP_Left | K::Right | K::KP_Right if !on_field => {
                let by = if matches!(e.keysym, K::Left | K::KP_Left) { -1 } else { 1 };
                // (the file is asked for with Enter: passing over it opens nothing)
                match st.login.beside(by) { Some(Press::Trust(t)) => st.login.trust = t, Some(p) => { self.login_press(p); return; } None => {} }
            }
            K::Return | K::KP_Enter => {
                match st.login.at {
                    At::More => { self.login_press(Press::More); return; }
                    At::Trust if st.login.trust == Trust::File && st.login.file.is_empty() => { self.login_press(Press::Trust(Trust::File)); return; }
                    At::User if st.pw.is_empty() => st.login.step(1),
                    _ => { if st.login.ready(&st.pw) && st.busy.is_none() { self.login_go(); return; } }
                }
            }
            K::space if !on_field => { let p = match st.login.at { At::Trust => Press::Trust(st.login.trust), At::Way => Press::Way(st.login.way), _ => Press::More }; self.login_press(p); return; }
            _ if on_field && st.busy.is_none() => {
                let dots = st.login.at == At::Pw && !st.reveal;
                let t = if st.login.at == At::Pw { Some(&mut st.pw) } else { st.login.field() };
                if let Some(t) = t { if crate::typed::edit(t, e.keysym, e.utf8.as_deref(), ctrl, shift, dots.then_some('•'), 253) == crate::typed::Edit::Changed { st.error = None; } }
            }
            _ => {}
        }
        self.draw_hub();
    }
    pub fn login_press(&mut self, p: Press) {
        let Some(h) = &mut self.hub else { return };
        let l = &mut h.net.login;
        match p {
            Press::Field(a) => l.at = a,
            Press::Way(i) => { l.way = i; l.at = At::Way; h.net.error = None; }
            Press::More => { l.more = !l.more; l.at = At::More; h.net.open_seen.replace(None); }
            Press::Trust(t) => { l.trust = t; l.at = At::Trust; h.net.error = None; if t == Trust::File { self.login_file(); return; } }
        }
        self.draw_hub();
    }
    pub fn login_go(&mut self) {
        let Some(h) = &mut self.hub else { return };
        let l = h.net.login.clone();
        if h.net.busy.is_some() || !l.ready(&h.net.pw) || !crate::netpage::begin(&l.ssid) { return; }
        h.net.busy = Some(l.ssid.clone());
        h.net.error = None;
        let dev = h.net_data.nets.iter().find(|n| n.ssid == l.ssid).map(|n| n.dev.clone()).filter(|d| !d.is_empty()).or_else(|| h.net_data.wifi_dev().map(|d| d.name.clone())).unwrap_or_default();
        let (pw, saved, tx) = (crate::secure::Secret(h.net.pw.clone()), !l.uuid.is_empty(), self.net_done_tx.clone());
        std::thread::spawn(move || { let (code, said) = join(&l, &pw.0, &dev); let _ = tx.send((l.ssid, true, saved, code, said)); });
        self.draw_hub();
    }
    /// the certificate's file picked: the menu goes away meanwhile (it would be over the file
    /// dialog) and comes back as it was, with what's typed
    fn login_file(&mut self) {
        let Some(h) = &mut self.hub else { return };
        let kept = (h.p.output.clone(), h.net.login.clone(), crate::secure::Secret(std::mem::take(&mut h.net.pw)));
        self.net_login = Some(kept);
        self.close_hub();
        let (tx, title) = (self.net_file_tx.clone(), crate::i18n::tr("Your school's certificate").to_string());
        std::thread::spawn(move || {
            let o = crate::netpage::file_dialog(&title, "*.pem *.crt *.cer *.der *.PEM *.CRT *.CER *.DER");
            let _ = tx.send(o);
        });
    }
    pub fn login_filed(&mut self, path: Option<String>) {
        let Some((out, mut l, mut pw)) = self.net_login.take() else { return };
        if let Some(f) = path { l.file = f; l.trust = Trust::File; }
        else if l.file.is_empty() { l.trust = if l.had { Trust::Kept } else { Trust::System }; }
        self.net_page(&out, 0, None);
        if let Some(h) = &mut self.hub {
            h.net.open = Some(l.ssid.clone());
            h.net.asking = true;
            h.net.error = None;
            // (a file that is no certificate: said at once, not after trying)
            if l.trust == Trust::File { if let Err(e) = certificate(&l.file) { h.net.error = Some((l.ssid.clone(), e.into())); l.file.clear(); } }
            l.at = if l.user.is_empty() { At::User } else if pw.0.is_empty() { At::Pw } else { At::Trust };
            h.net.pw = std::mem::take(&mut pw.0);
            h.net.login = l;
        }
        self.draw_hub();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_network_that_asks_who_you_are() {
        for s in ["WPA2 802.1X", "WPA1 WPA2 802.1X", "WPA3 802.1X"] { assert!(asks(s)); }
        for s in ["", "WPA2", "WPA2 WPA3", "WEP", "OWE"] { assert!(!asks(s)); }
    }
    #[test]
    fn the_login_as_networkmanager_has_it_and_back() {
        let mut l = Login { ssid: "Test Campus".into(), user: " student@test.edu ".into(), server: "radius.test.edu".into(), outer: "anonymous@test.edu".into(), way: 2, ..Default::default() };
        let m = section(&l, "pw", None).unwrap();
        assert_eq!(words(m.get("identity")).unwrap(), "student@test.edu");
        assert_eq!(words(m.get("phase2-auth")).unwrap(), "pap");
        assert!(m.contains_key("system-ca-certs") && !m.contains_key("ca-cert"));
        let b = read_back("Test Campus", "u", &m);
        assert_eq!((b.user.as_str(), b.server.as_str(), b.outer.as_str(), b.way, b.trust, b.more), ("student@test.edu", "radius.test.edu", "anonymous@test.edu", 2, Trust::System, true));
        // (not checked: no server's name either, it would promise what isn't done)
        l.trust = Trust::Not;
        let m = section(&l, "pw", None).unwrap();
        assert!(!m.contains_key("system-ca-certs") && !m.contains_key("domain-suffix-match"));
        assert_eq!(read_back("x", "u", &m).trust, Trust::Not);
        // the saved certificate stays when it's kept, and goes when another is picked
        let mut old = Section::new();
        old.insert("ca-cert".into(), own(Value::from(b"file:///etc/x.pem\0".to_vec())).unwrap());
        l.trust = Trust::Kept;
        assert_eq!(section(&l, "pw", Some(&old)).unwrap().get("ca-cert"), old.get("ca-cert"));
        l.trust = Trust::System;
        assert!(!section(&l, "pw", Some(&old)).unwrap().contains_key("ca-cert"));
    }
    #[test]
    fn a_file_that_is_no_certificate_is_said() {
        let d = std::env::temp_dir().join(format!("wifilogin-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = |n: &str, b: &[u8]| { let p = d.join(n); std::fs::write(&p, b).unwrap(); certificate(p.to_str().unwrap()).is_ok() };
        assert!(f("a.pem", b"# my school\n-----BEGIN CERTIFICATE-----\nMII\n-----END CERTIFICATE-----\n"));
        assert!(f("a.der", &[0x30, 0x82, 0, 3, 1, 2, 3]));
        assert!(!f("a.html", b"<html>Log in first</html>") && !f("key.pem", b"-----BEGIN PRIVATE KEY-----\n") && !f("short.der", &[0x30, 0x82, 9, 9, 1]));
        assert!(certificate("/nowhere/at/all").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn what_went_wrong_in_plain_words() {
        let st = |a: &str, b: &str| Heard::Step(a.into(), b.into());
        let l = Login::default();
        assert!(why(&[st("accept proposed method", "PEAP"), st("remote certificate verification", "unable to get local issuer certificate"), st("completion", "failure")], &l, false).contains("doesn't know the network's certificate"));
        assert!(why(&[st("remote certificate verification", "Domain suffix mismatch")], &l, false).contains("another server"));
        assert!(why(&[st("accept proposed method", "PEAP"), st("remote certificate verification", "success"), st("completion", "failure")], &l, false).contains("username or password"));
        assert!(why(&[st("refuse proposed method", "TTLS"), st("completion", "failure")], &l, false).contains("another way"));
        assert!(why(&[Heard::Card(120, 53)], &l, false).starts_with(OUT));
        assert!(why(&[Heard::Card(120, 7)], &l, false).starts_with(NEW));
    }
    #[test]
    fn tab_goes_about_the_form() {
        let mut l = Login::default();
        let mut seen = vec![l.at];
        for _ in 0..4 { l.step(1); seen.push(l.at); }
        assert_eq!(seen, [At::User, At::Pw, At::Trust, At::Server, At::More]);
        l.step(1); assert_eq!(l.at, At::User);
        l.trust = Trust::Not; l.more = true;
        l.step(-1); assert_eq!(l.at, At::Outer);
        for _ in 0..3 { l.step(-1); } assert_eq!(l.at, At::Trust);
        assert_eq!(l.beside(1), Some(Press::Trust(Trust::Not)));
        assert!(!l.ready("x")); l.user = "me".into(); assert!(l.ready("x") && !l.ready(""));
        l.trust = Trust::File; assert!(!l.ready("x"));
    }
    /// a wrong password for a saved network leaves the saved one as it was (the same test VM's
    /// "Home Net")
    #[test]
    #[ignore]
    fn a_wrong_new_password_keeps_the_old_one() {
        assert!(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").is_ok_and(|a| a.contains("/campus/")), "not on the real network");
        let psk = |s: &[Settings]| s.iter().map(|s| (words(s["connection"].get("uuid")), words(s["802-11-wireless-security"].get("psk")))).collect::<Vec<_>>();
        assert_eq!(crate::netpage::connect("Home Net", "home-pass-1").0, 0);
        let was = psk(&saved("Home Net"));
        assert_eq!((was.len(), was[0].1.as_deref()), (1, Some("home-pass-1")));
        let t = Instant::now();
        let (code, said) = crate::netpage::connect("Home Net", "not-the-password");
        println!("wrong: {code} {:.1} s {}", t.elapsed().as_secs_f32(), said.trim());
        assert_ne!(code, 0);
        assert_eq!(psk(&saved("Home Net")), was, "the saved one is as it was");
        assert_eq!(crate::netpage::connect("Home Net", "").0, 0, "and works");
        assert_eq!(crate::netpage::connect("Home Net", "home-pass-1").0, 0);
        assert_eq!(psk(&saved("Home Net")).len(), 1);
    }

    /// against a pretend campus in a test VM, its bus brought here (never this computer's own
    /// network): h-harness/campus. CAMPUS: the folder with its certificates
    #[test]
    #[ignore]
    fn on_a_pretend_campus() {
        let d = std::env::var("CAMPUS").unwrap();
        assert!(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").is_ok_and(|a| a.contains("/campus/")), "not on the real network");
        let base = Login { ssid: "Test Campus".into(), user: "student@test.edu".into(), trust: Trust::File, file: format!("{d}/ca.pem"), ..Default::default() };
        let go = |name: &str, l: &Login, pw: &str, want: &str| {
            let t = Instant::now();
            let (code, said) = join(l, pw, "wlan0");
            println!("{name}: {code} {:.1} s {}", t.elapsed().as_secs_f32(), said.trim_start_matches(['\u{1}', '\u{2}']));
            assert!(if want.is_empty() { code == 0 } else { code != 0 && said.contains(want) }, "{name}: {said}");
        };
        let only = std::env::var("ONLY").unwrap_or_default();
        let on = |n: &str| only.is_empty() || only.split(',').any(|o| o == n);
        if on("wrong") { go("wrong password", &base, "nope-nope", "password"); }
        if on("other") { go("another certificate", &Login { file: format!("{d}/other.pem"), ..base.clone() }, "campus-pass", "certificate"); }
        if on("system") { go("the system's certificates", &Login { trust: Trust::System, ..base.clone() }, "campus-pass", "certificate"); }
        if on("server") { go("another server's name", &Login { server: "evil.example".into(), ..base.clone() }, "campus-pass", "certificate"); }
        if on("way") { go("another way asked for", &Login { ssid: "Old Campus".into(), ..base.clone() }, "campus-pass", "way"); }
        if on("ttls") { go("TTLS, PAP", &Login { ssid: "Old Campus".into(), way: 2, outer: "anonymous@test.edu".into(), ..base.clone() }, "campus-pass", ""); }
        if on("der") { go("right, as .der, with the server's name", &Login { file: format!("{d}/ca.der"), server: "radius.test.edu".into(), ..base.clone() }, "campus-pass", ""); }
        if on("not") { go("not checked", &Login { trust: Trust::Not, ..base.clone() }, "campus-pass", ""); }
        if on("change") {
            let uuid = crate::netpage::saved_id("Test Campus").expect("joined before");
            remember("Test Campus", &uuid);
            let l = Login::new("Test Campus");
            assert_eq!((l.user.as_str(), l.trust, l.uuid.as_str()), ("student@test.edu", Trust::Kept, uuid.as_str()));
            go("a saved one, wrong", &l, "nope", "password");
            go("a saved one, right", &l, "campus-pass", "");
            assert_eq!(rejoin("Test Campus", &uuid, "wlan0").0, 0);
        }
        if on("right") { go("right", &base, "campus-pass", ""); }
    }
}
