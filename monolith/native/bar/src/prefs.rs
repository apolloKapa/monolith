//! Settings, native: the Quickshell shell's Settings (hub/settings) drawn here. The sections down
//! the left (a section with several pages unfolds them), the page on the right: a header with
//! where you are, then a card per setting (its icon, name, what it does, and a switch, a number,
//! a choice or a text box). The pages are data (prefs_data.rs, generated from the QML), plus the
//! rows ported by hand below; what a page still has only in the old Settings is one row at its
//! end ("More of this page") until it's ported. A search finds any row on any page.

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: u32 = 1160;
pub const H: u32 = 860;
const SIDE: f32 = 268.0;
const PAD: f32 = 14.0;

// ── the data's types ──

#[derive(Clone, Copy, Debug)]
pub enum Lit { B(bool), N(f64), S(&'static str), Null }

impl Lit {
    pub fn json(&self) -> Value { match self { Lit::B(b) => (*b).into(), Lit::N(n) => num(*n), Lit::S(s) => (*s).into(), Lit::Null => Value::Null } }
}

/// a whole number stays one in the settings file (30, not 30.0)
fn num(n: f64) -> Value { if n.fract() == 0.0 && n.abs() < 1e15 { (n as i64).into() } else { n.into() } }

#[derive(Clone, Copy, Debug)]
pub enum Show { Always, Is(&'static str, Lit, Lit), Not(&'static str, Lit, Lit), All(&'static [Show]) }

#[derive(Clone, Copy, Debug)]
pub enum Ctl {
    Toggle,
    /// a number: stored ÷ `scale` is what's shown; `zero` names 0 ("Never")
    Number { from: f64, to: f64, step: f64, scale: f64, unit: &'static str, zero: &'static str },
    Choice(&'static [(Lit, &'static str)]),
    Field { placeholder: &'static str },
    /// a button: what it does is the shell's (`Act`)
    Button { label: &'static str, act: &'static str },
}

#[derive(Clone, Copy, Debug)]
pub struct Row { pub page: &'static str, pub key: &'static str, pub def: Lit, pub icon: &'static str, pub title: &'static str, pub desc: &'static str, pub ctl: Ctl, pub show: Show }

pub struct Cat { pub id: &'static str, pub title: &'static str, pub icon: &'static str, pub desc: &'static str, pub gap: bool, pub tabs: &'static [(&'static str, &'static str, &'static str)] }

/// rows ported by hand: buttons for what the shell does, and settings the generator couldn't read
pub static CUSTOM: &[Row] = &[
    Row { page: "About", key: "", def: Lit::Null, icon: "system_update_alt", title: "Look for a new version now", desc: "Monolith checks GitHub and says if there's one", ctl: Ctl::Button { label: "Check", act: "updates.check" }, show: Show::Always },
    Row { page: "Wallpaper", key: "", def: Lit::Null, icon: "wallpaper", title: "Choose a wallpaper", desc: "Every picture and video in your wallpapers folder", ctl: Ctl::Button { label: "Open", act: "wallpaper.pick" }, show: Show::Always },
    Row { page: "WallPlaylist", key: "", def: Lit::Null, icon: "skip_next", title: "Next wallpaper now", desc: "The playlist's next one (a random picture when it's off)", ctl: Ctl::Button { label: "Next", act: "wallpaper.next" }, show: Show::Always },
    Row { page: "Idle", key: "lock.now", def: Lit::Null, icon: "lock", title: "Lock now", desc: "", ctl: Ctl::Button { label: "Lock", act: "lock" }, show: Show::Always },
    Row { page: "Notifications", key: "notifications.dnd", def: Lit::B(false), icon: "do_not_disturb_on", title: "Do not disturb", desc: "Pop-ups wait in the bell's list; critical ones still show", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Night", key: "nightlight.enabled", def: Lit::B(false), icon: "nightlight", title: "Night light", desc: "Warmer colours, easier on the eyes in the evening", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Night", key: "nightlight.temp", def: Lit::N(4000.0), icon: "thermostat", title: "Warmth", desc: "Lower is warmer", ctl: Ctl::Number { from: 2500.0, to: 6000.0, step: 100.0, scale: 1.0, unit: "K", zero: "" }, show: Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "Night", key: "nightlight.schedule", def: Lit::S("always"), icon: "schedule", title: "When", desc: "", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("sun"), "Sunset to sunrise"), (Lit::S("custom"), "My hours")]), show: Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "Night", key: "nightlight.from", def: Lit::S("21:00"), icon: "bedtime", title: "From", desc: "HH:MM", ctl: Ctl::Field { placeholder: "21:00" }, show: Show::All(&[Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)), Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom"))]) },
    Row { page: "Night", key: "nightlight.to", def: Lit::S("07:00"), icon: "wb_sunny", title: "To", desc: "HH:MM", ctl: Ctl::Field { placeholder: "07:00" }, show: Show::All(&[Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)), Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom"))]) },
    Row { page: "Search", key: "search.terminal", def: Lit::S(""), icon: "terminal", title: "Terminal", desc: "The command apps that run in a terminal start in (kitty -e when empty)", ctl: Ctl::Field { placeholder: "kitty -e" }, show: Show::Always },
    Row { page: "General", key: "lyrics.online", def: Lit::B(true), icon: "lyrics", title: "Lyrics from the internet", desc: "The song's name goes to lrclib.net to find its lyrics", ctl: Ctl::Toggle, show: Show::Always },
];

/// a setting from the file: its place ("idle.lockAfter")
pub fn get<'a>(v: &'a Value, key: &str) -> &'a Value { key.split('.').fold(v, |at, k| &at[k]) }

fn matches(v: &Value, l: &Lit) -> bool {
    match l { Lit::B(b) => v.as_bool() == Some(*b), Lit::N(n) => v.as_f64().is_some_and(|x| (x - n).abs() < 1e-9), Lit::S(s) => v.as_str() == Some(*s), Lit::Null => v.is_null() }
}

/// a row's value: the file's, or its default
pub fn value(v: &Value, r: &Row) -> Value { let x = get(v, r.key); if x.is_null() { r.def.json() } else { x.clone() } }

fn shown(v: &Value, s: &Show) -> bool {
    let cur = |k: &str, d: &Lit| { let x = get(v, k); if x.is_null() { d.json() } else { x.clone() } };
    match s {
        Show::Always => true,
        Show::Is(k, d, l) => matches(&cur(k, d), l),
        Show::Not(k, d, l) => !matches(&cur(k, d), l),
        Show::All(l) => l.iter().all(|x| shown(v, x)),
    }
}

/// the rows of a page (by its file name), shown ones only
pub fn rows_of(v: &Value, page: &str) -> Vec<&'static Row> {
    let made: Vec<&'static Row> = crate::prefs_data::ROWS.iter().filter(|r| r.page == page).collect();
    let extra: Vec<&'static Row> = CUSTOM.iter().filter(|r| r.page == page && (r.key.is_empty() || !made.iter().any(|g| g.key == r.key))).collect();
    made.into_iter().chain(extra).filter(|r| shown(v, &r.show)).collect()
}

fn rest_of(page: &str) -> usize { crate::prefs_data::REST.iter().find(|(p, _)| *p == page).map_or(0, |x| x.1) }

/// a page's place: (category, its tab: id, title, file)
fn place(tab: &str) -> Option<(&'static Cat, &'static (&'static str, &'static str, &'static str))> {
    crate::prefs_data::CATS.iter().find_map(|c| c.tabs.iter().find(|t| t.0 == tab).map(|t| (c, t)))
}

// ── the window's state ──

#[derive(Clone, Debug, PartialEq)]
pub enum Hit { Close, Cat(usize), Tab(&'static str), Row(usize), Less(usize), More(usize), Opt(usize, usize), Open(usize), Pick(usize), Field(usize), Act(usize), Classic, Search, Result(usize) }

/// what a click or a key asks of the shell
pub enum Do { Nothing, Close, Write(&'static str, Value), Act(&'static str), Classic(String) }

pub struct Prefs {
    pub tab: &'static str,
    pub open_cat: Option<usize>,
    pub scroll: f32,
    pub side_scroll: f32,
    pub max_scroll: f32,
    pub max_side: f32,
    pub v: Value,
    pub hover: Option<Hit>,
    /// a text box being typed in: its row (on this page) and what's typed
    pub editing: Option<(usize, String)>,
    /// a choice's list open: its row
    pub popup: Option<usize>,
    pub query: String,
    pub searching: bool,
    rows: Vec<&'static Row>,
    /// what the search found: (its page's tab, title, where/what)
    results: Vec<(&'static str, &'static str, String)>,
}

pub fn load() -> Value {
    std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

impl Prefs {
    /// open at a page (a tab id: "idle", "nightlight"…, or a category's id); "" the first
    pub fn new(at: &str) -> Prefs {
        let cats = crate::prefs_data::CATS;
        let tab = place(at).map(|(_, t)| t.0).or_else(|| cats.iter().find(|c| c.id == at).map(|c| c.tabs[0].0)).unwrap_or(cats[0].tabs[0].0);
        let open_cat = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == tab));
        let mut p = Prefs { tab, open_cat, scroll: 0.0, side_scroll: 0.0, max_scroll: 0.0, max_side: 0.0, v: load(), hover: None, editing: None, popup: None, query: String::new(), searching: false, rows: Vec::new(), results: Vec::new() };
        p.refresh();
        p
    }

    pub fn file(&self) -> &'static str { place(self.tab).map(|(_, t)| t.2).unwrap_or("") }

    /// the settings read again (after a write, or from elsewhere)
    pub fn refresh(&mut self) {
        self.v = load();
        self.rows = rows_of(&self.v, self.file());
        let q = self.query.trim().to_lowercase();
        self.results = if q.is_empty() { Vec::new() } else {
            let words: Vec<&str> = q.split_whitespace().collect();
            let hit = |t: &str| { let t = t.to_lowercase(); words.iter().all(|w| t.contains(w)) };
            let mut out: Vec<(&'static str, &'static str, String)> = Vec::new();
            // (pages first)
            for c in crate::prefs_data::CATS { for t in c.tabs { if hit(&format!("{} {} {}", c.title, t.1, c.desc)) { out.push((t.0, t.1, c.title.to_string())); } } }
            let rows = crate::prefs_data::INDEX.iter().map(|(p, t, d)| (*p, *t, *d)).chain(CUSTOM.iter().map(|r| (r.page, r.title, r.desc)));
            for (page, title, desc) in rows {
                let Some((c, t)) = crate::prefs_data::CATS.iter().find_map(|c| c.tabs.iter().find(|t| t.2 == page).map(|t| (c, t))) else { continue };
                if hit(&format!("{title} {desc}")) && !out.iter().any(|o| o.1 == title && o.0 == t.0) { out.push((t.0, title, format!("{} › {}", c.title, t.1))); }
            }
            out.truncate(40);
            out
        };
    }

    fn go(&mut self, tab: &'static str) {
        self.tab = tab;
        self.scroll = 0.0;
        self.editing = None;
        self.popup = None;
        self.searching = false;
        self.query.clear();
        self.refresh();
    }

    /// a click on `hit`
    pub fn press(&mut self, hit: Hit) -> Do {
        // (anywhere else than its list: the list closes; a text box loses its focus, kept)
        let commit = self.commit_field(&hit);
        if !matches!(hit, Hit::Pick(_)) { self.popup = None; }
        if !matches!(hit, Hit::Search) && self.searching && !matches!(hit, Hit::Result(_)) { self.searching = false; }
        if let Some(d) = commit { return d; }
        match hit {
            Hit::Close => Do::Close,
            Hit::Cat(i) => {
                let c = &crate::prefs_data::CATS[i];
                if c.tabs.len() == 1 { self.open_cat = Some(i); self.go(c.tabs[0].0); }
                else if self.open_cat == Some(i) { self.open_cat = None; }
                else { self.open_cat = Some(i); self.go(c.tabs[0].0); }
                Do::Nothing
            }
            Hit::Tab(t) => { self.go(t); Do::Nothing }
            Hit::Row(i) | Hit::Open(i) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                match r.ctl {
                    Ctl::Toggle => { let on = value(&self.v, r).as_bool().unwrap_or(false); Do::Write(r.key, (!on).into()) }
                    Ctl::Choice(_) => { self.popup = if self.popup == Some(i) { None } else { Some(i) }; Do::Nothing }
                    Ctl::Field { .. } => { self.editing = Some((i, value(&self.v, r).as_str().unwrap_or("").to_string())); Do::Nothing }
                    Ctl::Button { act, .. } => Do::Act(act),
                    Ctl::Number { .. } => Do::Nothing,
                }
            }
            Hit::Less(i) | Hit::More(i) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                let Ctl::Number { from, to, step, scale, .. } = r.ctl else { return Do::Nothing };
                let cur = value(&self.v, r).as_f64().unwrap_or(from * scale) / scale;
                let next = if matches!(hit, Hit::More(_)) { cur + step } else { cur - step };
                let next = ((next / step).round() * step).clamp(from, to);
                Do::Write(r.key, num((next * scale * 1e6).round() / 1e6))
            }
            Hit::Opt(i, k) => self.choose(i, k),
            Hit::Pick(k) => match self.popup.take() { Some(i) => self.choose(i, k), None => Do::Nothing },
            Hit::Field(i) => { if let Some(r) = self.rows.get(i) { self.editing = Some((i, value(&self.v, r).as_str().unwrap_or("").to_string())); } Do::Nothing }
            Hit::Act(i) => match self.rows.get(i).map(|r| r.ctl) { Some(Ctl::Button { act, .. }) => Do::Act(act), _ => Do::Nothing },
            Hit::Classic => Do::Classic(self.tab.to_string()),
            Hit::Search => { self.searching = true; Do::Nothing }
            Hit::Result(i) => { if let Some((t, _, _)) = self.results.get(i).cloned() { self.open_cat = crate::prefs_data::CATS.iter().position(|c| c.tabs.iter().any(|x| x.0 == t)); self.go(t); } Do::Nothing }
        }
    }

    fn choose(&mut self, i: usize, k: usize) -> Do {
        self.popup = None;
        let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
        let Ctl::Choice(opts) = r.ctl else { return Do::Nothing };
        opts.get(k).map_or(Do::Nothing, |o| Do::Write(r.key, o.0.json()))
    }

    /// a text box's value kept when it loses its focus (Enter, or a click elsewhere)
    fn commit_field(&mut self, hit: &Hit) -> Option<Do> {
        let (i, _) = self.editing.as_ref()?;
        if matches!(hit, Hit::Field(j) | Hit::Row(j) if j == i) { return None; }
        let (i, text) = self.editing.take()?;
        let r = self.rows.get(i)?;
        (value(&self.v, r).as_str() != Some(text.as_str())).then(|| Do::Write(r.key, text.into()))
    }

    /// a key: typing in a text box or the search; Escape closes what's open, then the window
    pub fn key(&mut self, sym: smithay_client_toolkit::seat::keyboard::Keysym, utf8: Option<&str>) -> Do {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        if let Some((_, text)) = &mut self.editing {
            match sym {
                Keysym::Escape => { self.editing = None; }
                Keysym::Return | Keysym::KP_Enter => { return self.commit_field(&Hit::Row(usize::MAX)).unwrap_or(Do::Nothing); }
                Keysym::BackSpace => { text.pop(); }
                _ => if let Some(t) = utf8.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) { if text.chars().count() < 200 { text.push_str(t); } },
            }
            return Do::Nothing;
        }
        match sym {
            Keysym::Escape => {
                if self.popup.is_some() { self.popup = None; return Do::Nothing; }
                if self.searching || !self.query.is_empty() { self.searching = false; self.query.clear(); self.refresh(); return Do::Nothing; }
                Do::Close
            }
            Keysym::BackSpace => { self.query.pop(); self.searching = !self.query.is_empty(); self.refresh(); Do::Nothing }
            _ => {
                // (typing anywhere searches)
                if let Some(t) = utf8.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) { self.query.push_str(t); self.searching = true; self.refresh(); }
                Do::Nothing
            }
        }
    }

    /// the wheel: over the sidebar it, else the page
    pub fn wheel(&mut self, x: f32, dy: f32) {
        if x < SIDE + PAD { self.side_scroll = (self.side_scroll + dy).clamp(0.0, self.max_side); }
        else { self.scroll = (self.scroll + dy).clamp(0.0, self.max_scroll); self.popup = None; }
    }

    /// the wheel over a number: one step
    pub fn wheel_number(&mut self, hit: &Hit, up: bool) -> Do {
        match hit { Hit::Less(i) | Hit::More(i) | Hit::Row(i) if matches!(self.rows.get(*i).map(|r| r.ctl), Some(Ctl::Number { .. })) => self.press(if up { Hit::More(*i) } else { Hit::Less(*i) }), _ => Do::Nothing }
    }
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the shown value of a row's number
fn number_text(v: f64, unit: &str, zero: &str, step: f64, from: f64) -> String {
    if v == 0.0 && !zero.is_empty() { return zero.into(); }
    // (under its range: the shell's own choice, -1 in the settings)
    if v < from { return "Auto".into(); }
    let n = if unit == "%" && step < 1.0 { format!("{}", (v * 100.0).round()) } else if step.fract() != 0.0 { format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string() } else { format!("{}", v.round()) };
    if unit.is_empty() { n } else { format!("{n} {unit}") }
}

/// the words of `t` that fit in `room` at `px`, on up to `max` lines
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in t.split_whitespace() {
        let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if p.width(&next, px) > room && !cur.is_empty() {
            out.push(std::mem::replace(&mut cur, w.to_string()));
            if out.len() == max { break; }
        } else { cur = next; }
    }
    if out.len() < max && !cur.is_empty() { out.push(cur); }
    // (cut short: the last line ends in …)
    let used: usize = out.iter().map(|x| x.len() + 1).sum();
    if out.len() == max && t.len() > used { if let Some(l) = out.last_mut() { while p.width(&format!("{l}…"), px) > room && l.pop().is_some() {} l.push('…'); } }
    out
}

/// the window at `progress`; where its controls are (logical boxes)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut Prefs) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let card = c.card();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let frame = c.frame();
    let hair = if c.roles.contains_key("outline_variant") { c.m("outline_variant", (58, 58, 58), 0.55) } else { crate::draw::c(255, 255, 255, 20) };
    let sel = c.m("secondary_container", (79, 79, 79), 1.0);
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    // the window: the frame's fill with a hairline
    Painter::pill(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, hair);
    crate::notify::clear_inside(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s);
    Painter::pill(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s, frame);
    // the title
    Painter::pill(&mut pm, 18.0 * s, 18.0 * s, 32.0 * s, 32.0 * s, 9.0 * s, text);
    glyph_f(p, &mut pm, "settings", 34.0, 34.0, 20.0, card, s, true);
    p.text_k(&mut pm, "Settings", 60.0 * s, 34.0 * s, 17.0 * s, text, 0);
    glyph_f(p, &mut pm, "close", wl - 36.0, 34.0, 22.0, if st.hover == Some(Hit::Close) { text } else { sub }, s, false);
    hits.push((wl - 54.0, 16.0, 36.0, 36.0, Hit::Close));
    let top = 64.0;

    // ── the sidebar ──
    let (sx, sw) = (PAD, SIDE - PAD);
    Painter::pill(&mut pm, sx * s, top * s, sw * s, (hl - top - PAD) * s, 18.0 * s, alpha(card, 1.0));
    let side_h = hl - top - PAD;
    let mut y = top + 14.0 - st.side_scroll;
    // you: your name and the version
    let me = crate::lock::user();
    Painter::pill(&mut pm, (sx + 14.0) * s, y * s, 40.0 * s, 40.0 * s, 20.0 * s, high);
    glyph_f(p, &mut pm, "person", sx + 34.0, y + 20.0, 22.0, sub, s, true);
    p.text_k(&mut pm, &me, (sx + 64.0) * s, (y + 13.0) * s, 13.5 * s, text, 0);
    let ver = std::fs::read_to_string(crate::helper::shell_qml().and_then(|q| Some(q.parent()?.join("../version.txt"))).unwrap_or_default()).unwrap_or_default();
    p.text_k(&mut pm, &format!("Monolith {}", ver.trim()), (sx + 64.0) * s, (y + 30.0) * s, 11.0 * s, sub, 0);
    y += 54.0;
    // the search box
    Painter::pill(&mut pm, (sx + 10.0) * s, y * s, (sw - 20.0) * s, 38.0 * s, 10.0 * s, if st.searching { highest } else { high });
    if st.searching { Painter::pill(&mut pm, (sx + 10.0) * s, (y + 36.5) * s, (sw - 20.0) * s, 1.5 * s, 0.0, accent); }
    let qt = if st.query.is_empty() { "Search settings".to_string() } else { st.query.clone() };
    let qe = p.text_k(&mut pm, &qt, (sx + 24.0) * s, (y + 19.0) * s, 12.5 * s, if st.query.is_empty() { sub } else { text }, 0) / s;
    if st.searching { Painter::pill(&mut pm, (if st.query.is_empty() { sx + 24.0 } else { qe + 1.0 }) * s, (y + 10.0) * s, 1.5 * s, 18.0 * s, 0.0, text); }
    glyph_f(p, &mut pm, "search", sx + sw - 30.0, y + 19.0, 18.0, sub, s, false);
    hits.push((sx + 10.0, y, sw - 20.0, 38.0, Hit::Search));
    y += 52.0;
    let side_top = y;
    for (ci, cat) in crate::prefs_data::CATS.iter().enumerate() {
        if cat.gap { Painter::pill(&mut pm, (sx + 18.0) * s, (y + 2.0) * s, (sw - 36.0) * s, 1.0 * s, 0.0, hair); y += 10.0; }
        let open = st.open_cat == Some(ci) && cat.tabs.len() > 1;
        let here = cat.tabs.iter().any(|t| t.0 == st.tab);
        if y + 46.0 > side_top && y < top + side_h {
            if here && cat.tabs.len() == 1 { Painter::pill(&mut pm, (sx + 8.0) * s, y * s, (sw - 16.0) * s, 42.0 * s, 12.0 * s, sel); }
            else if st.hover == Some(Hit::Cat(ci)) { Painter::pill(&mut pm, (sx + 8.0) * s, y * s, (sw - 16.0) * s, 42.0 * s, 12.0 * s, high); }
            if here { Painter::pill(&mut pm, (sx + 18.0) * s, (y + 7.0) * s, 28.0 * s, 28.0 * s, 8.0 * s, text); }
            glyph_f(p, &mut pm, cat.icon, sx + 32.0, y + 21.0, 18.0, if here { card } else { text }, s, here);
            p.text_k(&mut pm, cat.title, (sx + 58.0) * s, (y + 21.0) * s, 13.0 * s, text, 0);
            if cat.tabs.len() > 1 { glyph_f(p, &mut pm, if open { "expand_more" } else { "chevron_right" }, sx + sw - 30.0, y + 21.0, 18.0, sub, s, false); }
            hits.push((sx + 8.0, y, sw - 16.0, 42.0, Hit::Cat(ci)));
        }
        y += 46.0;
        if open {
            let y_tabs = y;
            for t in cat.tabs.iter() {
                let cur = t.0 == st.tab;
                if y + 36.0 > side_top && y < top + side_h {
                    if cur { Painter::pill(&mut pm, (sx + 30.0) * s, y * s, (sw - 40.0) * s, 34.0 * s, 10.0 * s, sel); }
                    else if st.hover == Some(Hit::Tab(t.0)) { Painter::pill(&mut pm, (sx + 30.0) * s, y * s, (sw - 40.0) * s, 34.0 * s, 10.0 * s, high); }
                    p.text_k(&mut pm, t.1, (sx + 42.0) * s, (y + 17.0) * s, 12.0 * s, if cur { text } else { sub }, 0);
                    hits.push((sx + 30.0, y, sw - 40.0, 34.0, Hit::Tab(t.0)));
                }
                y += 36.0;
            }
            Painter::pill(&mut pm, (sx + 22.0) * s, (y_tabs + 4.0) * s, 1.5 * s, (y - y_tabs - 8.0) * s, 0.0, hair);
            if let Some(i) = cat.tabs.iter().position(|t| t.0 == st.tab) { Painter::pill(&mut pm, (sx + 21.0) * s, (y_tabs + 36.0 * i as f32 + 8.0) * s, 3.5 * s, 18.0 * s, 1.5 * s, text); }
            y += 4.0;
        }
    }
    st.max_side = (y + st.side_scroll - (top + side_h) + 14.0).max(0.0);

    // ── the page ──
    let (px0, pw) = (SIDE + 8.0, wl - SIDE - 8.0 - PAD);
    let mut y = top - st.scroll;
    let page_bottom = hl - PAD;
    let in_view = |y: f32, h: f32| y + h > top && y < page_bottom;
    if st.searching || !st.query.is_empty() {
        p.text_k(&mut pm, &format!("{} found", st.results.len()), (px0 + 8.0) * s, (y + 16.0) * s, 13.0 * s, sub, 0);
        y += 34.0;
        let results = st.results.clone();
        for (i, (tab, title, wher)) in results.iter().enumerate() {
            if in_view(y, 58.0) {
                Painter::pill(&mut pm, px0 * s, y * s, pw * s, 56.0 * s, 14.0 * s, if st.hover == Some(Hit::Result(i)) { high } else { card });
                let icon = place(tab).map(|(c, _)| c.icon).unwrap_or("settings");
                glyph_f(p, &mut pm, icon, px0 + 30.0, y + 28.0, 20.0, text, s, false);
                p.text_k(&mut pm, title, (px0 + 58.0) * s, (y + 20.0) * s, 13.5 * s, text, 0);
                p.text_k(&mut pm, wher, (px0 + 58.0) * s, (y + 38.0) * s, 11.0 * s, sub, 0);
                hits.push((px0, y, pw, 56.0, Hit::Result(i)));
            }
            y += 62.0;
        }
        st.max_scroll = (y + st.scroll - page_bottom + 10.0).max(0.0);
        finish(&mut pm, progress);
        return hits;
    }
    // the header: the category's icon, "Category › Page", what it's for
    if let Some((cat, tab)) = place(st.tab) {
        if in_view(y, 74.0) {
            Painter::pill(&mut pm, px0 * s, y * s, pw * s, 72.0 * s, 16.0 * s, card);
            Painter::pill(&mut pm, (px0 + 14.0) * s, (y + 14.0) * s, 44.0 * s, 44.0 * s, 12.0 * s, text);
            glyph_f(p, &mut pm, cat.icon, px0 + 36.0, y + 36.0, 24.0, card, s, true);
            let ex = p.text_k(&mut pm, cat.title, (px0 + 72.0) * s, (y + 27.0) * s, 17.0 * s, sub, 0) / s;
            p.text_k(&mut pm, " › ", ex * s, (y + 27.0) * s, 17.0 * s, sub, 0);
            let ex2 = ex + p.width(" › ", 17.0 * s) / s;
            p.text_k(&mut pm, tab.1, ex2 * s, (y + 27.0) * s, 17.0 * s, text, 0);
            p.text_k(&mut pm, cat.desc, (px0 + 72.0) * s, (y + 50.0) * s, 11.5 * s, sub, 0);
        }
        y += 82.0;
    }
    // the rows
    let rows = st.rows.clone();
    let mut popup_at: Option<(usize, f32, f32)> = None;
    for (i, r) in rows.iter().enumerate() {
        let val = value(&st.v, r);
        let ctl_w = match r.ctl { Ctl::Toggle => 56.0, Ctl::Number { .. } => 176.0, Ctl::Choice(o) => choice_w(p, o, s), Ctl::Field { .. } => 260.0, Ctl::Button { label, .. } => p.width(label, 13.0 * s) / s + 40.0 };
        let text_room = pw - 76.0 - ctl_w - 28.0;
        let lines = if r.desc.is_empty() { Vec::new() } else { wrap(p, r.desc, 11.5 * s, text_room * s, 2) };
        let rh = if lines.is_empty() { 58.0 } else { 46.0 + lines.len() as f32 * 15.0 };
        if in_view(y, rh) {
            Painter::pill(&mut pm, px0 * s, y * s, pw * s, rh * s, 14.0 * s, if st.hover == Some(Hit::Row(i)) { alpha(high, 0.9) } else { card });
            Painter::pill(&mut pm, (px0 + 14.0) * s, (y + rh / 2.0 - 17.0) * s, 34.0 * s, 34.0 * s, 17.0 * s, high);
            glyph_f(p, &mut pm, r.icon, px0 + 31.0, y + rh / 2.0, 19.0, text, s, false);
            let ty = if lines.is_empty() { y + rh / 2.0 } else { y + 20.0 };
            p.text_k(&mut pm, r.title, (px0 + 62.0) * s, ty * s, 13.5 * s, text, 0);
            for (k, l) in lines.iter().enumerate() { p.text_k(&mut pm, l, (px0 + 62.0) * s, (y + 38.0 + k as f32 * 15.0) * s, 11.5 * s, sub, 0); }
            let cx = px0 + pw - 16.0 - ctl_w;
            let mid = y + rh / 2.0;
            match r.ctl {
                Ctl::Toggle => {
                    let on = val.as_bool().unwrap_or(false);
                    Painter::pill(&mut pm, cx * s, (mid - 15.0) * s, 52.0 * s, 30.0 * s, 15.0 * s, if on { accent } else { highest });
                    if !on { crate::notify::clear_inside(&mut pm, (cx + 2.0) * s, (mid - 13.0) * s, 48.0 * s, 26.0 * s, 13.0 * s); Painter::pill(&mut pm, (cx + 2.0) * s, (mid - 13.0) * s, 48.0 * s, 26.0 * s, 13.0 * s, card); }
                    let kx = if on { cx + 52.0 - 26.0 } else { cx + 6.0 };
                    let ks = if on { 22.0 } else { 16.0 };
                    Painter::pill(&mut pm, (kx + (if on { 0.0 } else { 0.0 })) * s, (mid - ks / 2.0) * s, ks * s, ks * s, ks / 2.0 * s, if on { on_accent } else { sub });
                    if on { glyph_f(p, &mut pm, "check", kx + 11.0, mid, 15.0, accent, s, true); }
                    hits.push((px0, y, pw, rh, Hit::Row(i)));
                }
                Ctl::Number { from, step, scale, unit, zero, .. } => {
                    let cur = val.as_f64().unwrap_or(from * scale) / scale;
                    Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, high);
                    for (bx, g, hit) in [(cx, "remove", Hit::Less(i)), (cx + ctl_w - 36.0, "add", Hit::More(i))] {
                        if st.hover == Some(hit.clone()) { Painter::pill(&mut pm, (bx + 3.0) * s, (mid - 15.0) * s, 30.0 * s, 30.0 * s, 8.0 * s, highest); }
                        glyph_f(p, &mut pm, g, bx + 18.0, mid, 18.0, text, s, true);
                        hits.push((bx, mid - 18.0, 36.0, 36.0, hit));
                    }
                    let t = number_text(cur, unit, zero, step, from);
                    let tw = p.width(&t, 13.0 * s) / s;
                    p.text_k(&mut pm, &t, (cx + (ctl_w - tw) / 2.0) * s, mid * s, 13.0 * s, text, 0);
                    hits.push((cx + 36.0, mid - 18.0, ctl_w - 72.0, 36.0, Hit::Row(i)));
                }
                Ctl::Choice(opts) => {
                    if segmented(p, opts, s) {
                        Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, high);
                        let mut ox = cx + 4.0;
                        for (k, o) in opts.iter().enumerate() {
                            let ow = p.width(o.1, 12.0 * s) / s + 26.0;
                            let pick = matches(&val, &o.0);
                            if pick { Painter::pill(&mut pm, ox * s, (mid - 14.0) * s, ow * s, 28.0 * s, 8.0 * s, text); }
                            else if st.hover == Some(Hit::Opt(i, k)) { Painter::pill(&mut pm, ox * s, (mid - 14.0) * s, ow * s, 28.0 * s, 8.0 * s, highest); }
                            p.text_k(&mut pm, o.1, (ox + 13.0) * s, mid * s, 12.0 * s, if pick { card } else { text }, 0);
                            hits.push((ox, mid - 14.0, ow, 28.0, Hit::Opt(i, k)));
                            ox += ow + 2.0;
                        }
                    } else {
                        let label = opts.iter().find(|o| matches(&val, &o.0)).map(|o| o.1).unwrap_or("—");
                        Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, if st.popup == Some(i) { highest } else { high });
                        p.text_k(&mut pm, label, (cx + 14.0) * s, mid * s, 12.5 * s, text, 0);
                        glyph_f(p, &mut pm, "expand_more", cx + ctl_w - 20.0, mid, 18.0, sub, s, false);
                        hits.push((cx, mid - 18.0, ctl_w, 36.0, Hit::Open(i)));
                        if st.popup == Some(i) { popup_at = Some((i, cx, mid + 22.0)); }
                    }
                }
                Ctl::Field { placeholder } => {
                    let editing = st.editing.as_ref().filter(|(j, _)| *j == i).map(|(_, t)| t.clone());
                    Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, if editing.is_some() { highest } else { high });
                    if editing.is_some() { Painter::pill(&mut pm, (cx + 4.0) * s, (mid + 16.5) * s, (ctl_w - 8.0) * s, 1.5 * s, 0.0, accent); }
                    let shown_t = editing.clone().unwrap_or_else(|| val.as_str().unwrap_or("").to_string());
                    let (t, col) = if shown_t.is_empty() { (placeholder.to_string(), sub) } else { (shown_t, text) };
                    let end = p.text_k(&mut pm, &t, (cx + 12.0) * s, mid * s, 12.5 * s, col, 0) / s;
                    if editing.is_some() { Painter::pill(&mut pm, (if editing.as_deref() == Some("") { cx + 12.0 } else { end + 1.0 }) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0, text); }
                    hits.push((cx, mid - 18.0, ctl_w, 36.0, Hit::Field(i)));
                }
                Ctl::Button { label, .. } => {
                    Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, if st.hover == Some(Hit::Act(i)) { text } else { highest });
                    p.text_k(&mut pm, label, (cx + 20.0) * s, mid * s, 13.0 * s, if st.hover == Some(Hit::Act(i)) { card } else { text }, 0);
                    hits.push((cx, mid - 18.0, ctl_w, 36.0, Hit::Act(i)));
                }
            }
        }
        y += rh + 6.0;
    }
    // what this page still has only in the old Settings
    let rest = rest_of(st.file());
    if rest > 0 {
        let rh = 58.0;
        if in_view(y, rh) {
            Painter::pill(&mut pm, px0 * s, y * s, pw * s, rh * s, 14.0 * s, if st.hover == Some(Hit::Classic) { high } else { alpha(card, 0.6) });
            glyph_f(p, &mut pm, "more_horiz", px0 + 31.0, y + rh / 2.0, 20.0, sub, s, false);
            p.text_k(&mut pm, &format!("More of this page ({rest} {})", if rest == 1 { "setting" } else { "settings" }), (px0 + 62.0) * s, (y + 21.0) * s, 13.5 * s, text, 0);
            p.text_k(&mut pm, "Not in the native Settings yet: they open in the old one", (px0 + 62.0) * s, (y + 39.0) * s, 11.5 * s, sub, 0);
            hits.push((px0, y, pw, rh, Hit::Classic));
        }
        y += rh + 6.0;
    }
    st.max_scroll = (y + st.scroll - page_bottom + 10.0).max(0.0);
    // a choice's list, over the rows
    if let Some((i, x, py)) = popup_at {
        if let Some(Ctl::Choice(opts)) = st.rows.get(i).map(|r| r.ctl) {
            let val = value(&st.v, st.rows[i]);
            let lw = opts.iter().map(|o| p.width(o.1, 12.5 * s) / s).fold(160.0f32, f32::max) + 40.0;
            let lh = opts.len() as f32 * 34.0 + 10.0;
            let (lx, ly) = ((x + choice_w(p, opts, s) - lw).max(px0), if py + lh > page_bottom { py - lh - 44.0 } else { py });
            Painter::pill(&mut pm, lx * s, ly * s, lw * s, lh * s, 12.0 * s, hair);
            Painter::pill(&mut pm, (lx + 1.0) * s, (ly + 1.0) * s, (lw - 2.0) * s, (lh - 2.0) * s, 11.0 * s, frame);
            // (the list's rows answer first: they're over everything)
            let mut list_hits = Vec::new();
            for (k, o) in opts.iter().enumerate() {
                let oy = ly + 5.0 + k as f32 * 34.0;
                let pick = matches(&val, &o.0);
                if pick || st.hover == Some(Hit::Pick(k)) { Painter::pill(&mut pm, (lx + 5.0) * s, oy * s, (lw - 10.0) * s, 32.0 * s, 8.0 * s, if pick { sel } else { high }); }
                p.text_k(&mut pm, o.1, (lx + 16.0) * s, (oy + 16.0) * s, 12.5 * s, text, 0);
                list_hits.push((lx, oy, lw, 32.0, Hit::Pick(k)));
            }
            list_hits.extend(hits);
            hits = list_hits;
        }
    }
    finish(&mut pm, progress);
    // (the page's controls only where the page is: not under the title or the sidebar)
    hits.retain(|h| matches!(h.4, Hit::Close | Hit::Cat(_) | Hit::Tab(_) | Hit::Search | Hit::Pick(_)) || (h.1 + h.3 > top && h.1 < page_bottom));
    hits
}

fn segmented(p: &mut Painter, opts: &[(Lit, &str)], s: f32) -> bool {
    opts.len() <= 4 && opts.iter().map(|o| p.width(o.1, 12.0 * s) / s + 28.0).sum::<f32>() <= 380.0
}
fn choice_w(p: &mut Painter, opts: &[(Lit, &str)], s: f32) -> f32 {
    if segmented(p, opts, s) { opts.iter().map(|o| p.width(o.1, 12.0 * s) / s + 28.0).sum::<f32>() + 6.0 }
    else { opts.iter().map(|o| p.width(o.1, 12.5 * s) / s).fold(120.0f32, f32::max) + 48.0 }
}

fn finish(pm: &mut PixmapMut, progress: f32) {
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}
