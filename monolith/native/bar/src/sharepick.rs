//! Screen sharing: what to share, picked (as niri's dialog, GNOME's portal: a tab of screens and a
//! tab of windows, each a card with its picture). The screen-sharing portal (xdg-desktop-portal-wlr)
//! runs `monolith share-pick`, which writes the choices to a folder (`list`, one per line as the
//! portal gave them, and `N.png` a picture of each screen) and asks the shell to show this; the
//! line picked goes back in `answer` (empty: nothing shared).
//!
//! The same window asks about an app's global shortcuts on Bedrock (#66): its folder has `shortcuts`
//! instead of `list`, written by Bedrock (native/bedrock/src/shortcuts.rs), which also reads the new
//! keys for one: nothing typed here is seen by the app.

use tiny_skia::{Color, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::{mid as id, Motion, Painter, OUT_CUBIC};

pub const W: u32 = 760;
pub const H: u32 = 560;
const COLS: usize = 2;
const CARD_H: f32 = 196.0;
const GRID_Y: f32 = 132.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit { Tab(usize), Item(usize), Share, Cancel }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Screen, Window }

pub struct Item {
    /// the portal's own line: given back as it came
    pub line: String,
    pub kind: Kind,
    pub name: String,
    pub sub: String,
    /// a window's own name for sharing (the portal gives it in brackets), two of one title told apart
    ident: String,
    pub pic: Option<Pixmap>,
    /// a screen's place in the layout (logical x, y, width, height), as the compositor has it
    pub at: Option<(i32, i32, i32, i32)>,
}

pub struct State {
    pub dir: std::path::PathBuf,
    pub items: Vec<Item>,
    pub tab: usize,
    pub chosen: Option<usize>,
    /// the main screen's card: the one picked to begin with
    main: Option<usize>,
    pub hover: Option<Hit>,
    pub last_click: Option<(usize, std::time::Instant)>,
    /// the portal told already (else, gone some other way: told nothing is shared)
    answered: bool,
    mo: Motion,
    /// the cards scrolled (logical px), and how far they go: more than two rows didn't show, and
    /// the arrows could still pick one of them (#745)
    pub scroll: f32,
    max_scroll: f32,
    /// the card last brought into view: at each drawing it undid the wheel
    in_view: Option<usize>,
    pub born: std::time::Instant,
    /// when the asking command stops waiting (`monolith share-pick` waits 2 minutes, then takes its
    /// folder away): a pick after it went nowhere, unsaid (#747)
    until: std::time::Instant,
    /// the windows' pictures and apps, as they come (asked for on a thread)
    coming: Option<std::sync::mpsc::Receiver<(usize, String, Option<Pixmap>)>>,
    /// an app's shortcuts to say yes to, instead of something to share
    keys: Option<Keys>,
}

/// an app's shortcuts being asked about
struct Keys {
    app: String,
    token: String,
    rows: Vec<Key>,
    /// the row whose new keys are waited for
    recording: Option<usize>,
    opened: std::time::Instant,
    /// the file as it was last read, and until when it's looked at again (something was asked)
    text: String,
    read: std::time::Instant,
    look_until: std::time::Instant,
}

#[derive(Clone, Default)]
struct Key { about: String, keys: String, note: String, note_keys: String, note_app: String }

/// (a row's own buttons, told apart by their number: the keys, then taking them away)
const ROW_KEYS: usize = 100;
const ROW_CLEAR: usize = 1100;

impl Keys {
    fn read(&mut self, dir: &std::path::Path) {
        self.read = std::time::Instant::now();
        let Ok(t) = std::fs::read_to_string(dir.join("shortcuts")) else { return };
        if t == self.text { return; }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { return };
        let word = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
        if self.text.is_empty() { self.app = app_name(&word(&v["app"])); }
        self.token = word(&v["token"]);
        self.recording = v["recording"].as_u64().map(|i| i as usize);
        self.rows = v["items"].as_array().into_iter().flatten().map(|i| Key { about: word(&i["about"]), keys: word(&i["keys"]), note: word(&i["note"]), note_keys: word(&i["note_keys"]), note_app: app_name(&word(&i["note_app"])) }).collect();
        self.text = t;
    }
    fn ask(&mut self, what: &'static str, mut fields: serde_json::Value) {
        fields["token"] = self.token.clone().into();
        self.look_until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        crate::umbriel::app_shortcuts(what, fields);
    }
    /// (not at once: a click or Enter meant for what was there before isn't a yes)
    fn ready(&self) -> bool { self.opened.elapsed() >= std::time::Duration::from_millis(600) }
}

/// an app's name as the launcher has it, by the id it goes by (its desktop file's, exactly); else the id
fn app_name(id: &str) -> String {
    let named = || {
        let (stem, f) = crate::launcher::desktop_file(id)?;
        if !stem.eq_ignore_ascii_case(id) { return None; }
        let t = std::fs::read_to_string(f).ok()?;
        t.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix("Name=")).map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
    };
    named().unwrap_or_else(|| id.to_string())
}

/// whether the last window asked about shortcuts (what gone_note says)
static ABOUT_KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// how long the asking command waits (bin/monolith share-pick: 1200 × 0.1 s), a little less
const WAIT: std::time::Duration = std::time::Duration::from_secs(115);

impl Drop for State {
    fn drop(&mut self) {
        if !self.answered { self.answer(false); }
    }
}

/// "Monitor: DP-1 Dell Inc. U2720Q" / "Window: Firefox (firefox)": what it is, a name, a second line
fn parse(line: &str) -> Option<(Kind, String, String)> {
    if let Some(r) = line.strip_prefix("Monitor: ") {
        let mut it = r.splitn(2, ' ');
        let name = it.next()?.to_string();
        return Some((Kind::Screen, name, it.next().unwrap_or("").trim().to_string()));
    }
    if let Some(r) = line.strip_prefix("Window: ") {
        // (the app's id in brackets at the end)
        if let Some(k) = r.rfind(" (").filter(|_| r.ends_with(')')) {
            return Some((Kind::Window, r[..k].to_string(), r[k + 2..r.len() - 1].to_string()));
        }
        return Some((Kind::Window, r.to_string(), String::new()));
    }
    // (an older portal, xdg-desktop-portal-wlr 0.7 (Debian's): a screen's name alone. The picker
    // said there were no screens to share)
    let l = line.trim();
    if !l.is_empty() && !l.contains(char::is_whitespace) { return Some((Kind::Screen, l.to_string(), String::new())); }
    None
}

impl State {
    pub fn load(dir: &std::path::Path) -> State {
        let text = std::fs::read_to_string(dir.join("list")).unwrap_or_default();
        let items = text
            .lines()
            .enumerate()
            .filter_map(|(k, l)| {
                let (kind, name, sub) = parse(l)?;
                // (the shell's pixels are BGRA, as the screen's buffers: a PNG's red and blue
                // change places, as wall::render does, or the previews come out in other colours)
                let pic = Pixmap::load_png(dir.join(format!("{k}.png"))).ok().map(|mut p| {
                    for px in p.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                    p
                });
                let (sub, ident) = if kind == Kind::Window { (String::new(), sub) } else { (sub, String::new()) };
                Some(Item { line: l.to_string(), kind, name, sub, ident, pic, at: None })
            })
            .collect::<Vec<_>>();
        let now = std::time::Instant::now();
        let keys = dir.join("shortcuts").exists().then(|| {
            let mut k = Keys { app: String::new(), token: String::new(), rows: Vec::new(), recording: None, opened: now, text: String::new(), read: now, look_until: now };
            k.read(dir);
            k
        });
        ABOUT_KEYS.store(keys.is_some(), std::sync::atomic::Ordering::Relaxed);
        let mut st = State { dir: dir.to_path_buf(), items, tab: 0, chosen: None, main: None, hover: None, last_click: None, answered: false, mo: Motion::default(), scroll: 0.0, max_scroll: 0.0, in_view: None, born: std::time::Instant::now(), until: now + WAIT, coming: None, keys };
        if st.shown().is_empty() && !st.of(1).is_empty() { st.tab = 1; }
        st.chosen = st.first();
        // (each window's app and picture: they come while the window opens)
        let wins: Vec<(usize, String)> = st.items.iter().enumerate().filter(|(_, i)| !i.ident.is_empty()).map(|(k, i)| (k, i.ident.clone())).collect();
        if !wins.is_empty() && crate::umbriel::bedrock() {
            let (tx, rx) = std::sync::mpsc::channel();
            st.coming = Some(rx);
            std::thread::spawn(move || {
                let here = crate::umbriel::shared_windows();
                for (k, ident) in wins {
                    let Some((id, app)) = here.get(&ident) else { continue };
                    let pic = crate::umbriel::window_shot(id, 640, 300).and_then(|b| crate::capture::ppm(&b)).map(|mut p| {
                        for px in p.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                        p
                    });
                    if tx.send((k, app_name(app), pic)).is_err() { return; }
                }
            });
        }
        st
    }
    /// what came since the last picture of it: a window's app and picture, the shortcuts changed
    fn look(&mut self) {
        while let Some(rx) = &self.coming {
            match rx.try_recv() {
                Ok((k, app, pic)) => if let Some(i) = self.items.get_mut(k) { i.sub = app; i.pic = pic; },
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => self.coming = None,
            }
        }
        if let Some(k) = &mut self.keys {
            if (k.recording.is_some() || std::time::Instant::now() < k.look_until) && k.read.elapsed() > std::time::Duration::from_millis(40) { k.read(&self.dir); }
        }
    }
    /// something still to come or being waited for: drawn again till then
    fn waiting(&self) -> bool {
        self.coming.is_some() || self.keys.as_ref().is_some_and(|k| k.recording.is_some() || !k.ready() || std::time::Instant::now() < k.look_until)
    }
    /// the card picked to begin with: the main screen, else the first one
    fn first(&self) -> Option<usize> {
        let s = self.shown();
        self.main.filter(|m| s.contains(m)).or(s.first().copied())
    }
    /// where the screens are: (name, logical position, logical size) of each the shell knows; the
    /// main one is picked to begin with (`wanted`, else the biggest, as Bedrock has it: the portal
    /// lists them in any order, and the first was picked whichever it was)
    pub fn place(&mut self, screens: &[(String, (i32, i32), (i32, i32))], wanted: Option<&str>) {
        for it in self.items.iter_mut().filter(|i| i.kind == Kind::Screen) {
            it.at = screens.iter().find(|s| s.0 == it.name).map(|s| (s.1 .0, s.1 .1, s.2 .0.max(1), s.2 .1.max(1)));
        }
        let list: Vec<usize> = self.of(0).into_iter().filter(|&i| self.items[i].at.is_some()).collect();
        let area = |i: usize| self.items[i].at.map_or(0, |a| a.2 as i64 * a.3 as i64);
        self.main = list.iter().copied().find(|&i| Some(self.items[i].name.as_str()) == wanted)
            .or_else(|| list.iter().copied().min_by(|&a, &b| area(b).cmp(&area(a)).then_with(|| self.items[a].name.cmp(&self.items[b].name))));
        self.chosen = self.first();
    }
    /// the Screens tab as the screens are set out (two or more, each placed): each screen's box in
    /// an area gw×gh, the whole layout scaled to fit it and in its middle
    pub fn layout(&self, gw: f32, gh: f32) -> Option<Vec<(usize, f32, f32, f32, f32)>> {
        if self.tab != 0 { return None; }
        let list = self.shown();
        if list.len() < 2 || list.iter().any(|&i| self.items[i].at.is_none()) { return None; }
        let rects: Vec<(usize, (i32, i32, i32, i32))> = list.iter().map(|&i| (i, self.items[i].at.unwrap())).collect();
        let x0 = rects.iter().map(|r| r.1 .0).min()?;
        let y0 = rects.iter().map(|r| r.1 .1).min()?;
        let x1 = rects.iter().map(|r| r.1 .0 + r.1 .2).max()?;
        let y1 = rects.iter().map(|r| r.1 .1 + r.1 .3).max()?;
        let (bw, bh) = ((x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32);
        let k = (gw / bw).min(gh / bh);
        let (ox, oy) = ((gw - bw * k) / 2.0, (gh - bh * k) / 2.0);
        // (a little room between screens that touch)
        let g = 5.0;
        Some(rects.into_iter().map(|(i, (x, y, w, h))| {
            (i, ox + (x - x0) as f32 * k + g, oy + (y - y0) as f32 * k + g, (w as f32 * k - 2.0 * g).max(8.0), (h as f32 * k - 2.0 * g).max(8.0))
        }).collect())
    }
    /// the arrow keys with the screens set out: the nearest screen that way (dx, dy each -1, 0, 1)
    pub fn step_dir(&mut self, dx: i32, dy: i32) {
        // (an app's shortcuts: a key pressed on purpose before Enter says yes)
        if let Some(k) = &self.keys { self.chosen = k.ready().then_some(0); return; }
        let Some(l) = self.layout(1000.0, 1000.0) else { self.step(dx + 2 * dy); return };
        let Some(c) = self.chosen.and_then(|c| l.iter().find(|r| r.0 == c)) else { return };
        let mid = |r: &(usize, f32, f32, f32, f32)| (r.1 + r.3 / 2.0, r.2 + r.4 / 2.0);
        let (cx, cy) = mid(c);
        let best = l.iter().filter(|r| r.0 != c.0).filter_map(|r| {
            let (x, y) = mid(r);
            let (ax, ay) = (x - cx, y - cy);
            // (ahead that way, the straight-on ones first)
            let along = ax * dx as f32 + ay * dy as f32;
            if along <= 1.0 { return None; }
            let side = (ax * dy as f32).abs() + (ay * dx as f32).abs();
            Some((along + side * 2.0, r.0))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = best { self.chosen = Some(i); }
    }
    fn of(&self, tab: usize) -> Vec<usize> {
        let k = if tab == 0 { Kind::Screen } else { Kind::Window };
        self.items.iter().enumerate().filter(|(_, i)| i.kind == k).map(|(n, _)| n).collect()
    }
    /// the cards on the tab shown
    pub fn shown(&self) -> Vec<usize> { self.of(self.tab) }
    pub fn set_tab(&mut self, t: usize) {
        if let Some(k) = &mut self.keys {
            match t {
                ROW_CLEAR.. => k.ask("app-shortcuts-clear", serde_json::json!({ "item": t - ROW_CLEAR })),
                ROW_KEYS.. => {
                    let i = t - ROW_KEYS;
                    // (again on the one being waited for: not after all)
                    if k.recording == Some(i) { k.ask("app-shortcuts-record", serde_json::json!({})); } else { k.ask("app-shortcuts-record", serde_json::json!({ "item": i })); }
                }
                _ => self.chosen = k.ready().then_some(0),
            }
            return;
        }
        if t > 1 || t == self.tab { return; }
        self.tab = t;
        self.scroll = 0.0;
        self.in_view = None;
        self.chosen = self.first();
    }
    /// the wheel over the cards; true when they moved
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let to = (self.scroll + dy).clamp(0.0, self.max_scroll);
        let moved = (to - self.scroll).abs() > 0.01;
        self.scroll = to;
        moved
    }
    /// the asking command still waiting for the answer (its folder there, its time not up)
    pub fn alive(&self) -> bool { !self.answered && std::time::Instant::now() < self.until && self.dir.join(if self.keys.is_some() { "shortcuts" } else { "list" }).exists() }
    /// the arrow keys: the next card that way
    pub fn step(&mut self, d: i32) {
        let s = self.shown();
        if s.is_empty() { return; }
        let at = self.chosen.and_then(|c| s.iter().position(|x| *x == c)).unwrap_or(0) as i32;
        self.chosen = Some(s[(at + d).clamp(0, s.len() as i32 - 1) as usize]);
    }
    /// the answer for the portal (nothing: cancelled). False when it didn't get there: the
    /// command stopped waiting, or the answer couldn't be written (#747)
    pub fn answer(&mut self, share: bool) -> bool {
        if self.answered { return false; }
        let alive = self.alive();
        self.answered = true;
        if let Some(k) = &mut self.keys {
            // (gone already: Bedrock isn't asking any more)
            if alive || !share { k.ask("app-shortcuts-answer", serde_json::json!({ "allow": share && alive })); }
            return alive;
        }
        if !alive { return false; }
        let line = if share { self.chosen.and_then(|c| self.items.get(c)).map(|i| i.line.clone()).unwrap_or_default() } else { String::new() };
        let tmp = self.dir.join("answer.tmp");
        std::fs::write(&tmp, line + "\n").is_ok() && std::fs::rename(&tmp, self.dir.join("answer")).is_ok()
    }
    pub fn moving(&self) -> bool { self.mo.moving || self.waiting() }
}

/// the app asking to share stopped waiting before anything was picked: said so (#747)
pub fn gone_note() {
    if ABOUT_KEYS.load(std::sync::atomic::Ordering::Relaxed) {
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", crate::i18n::tr("No shortcuts were given"),
            crate::i18n::tr("The app asking for them stopped waiting. Ask again from the app.")]).spawn());
        return;
    }
    crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Nothing was shared",
        "The app asking to share your screen stopped waiting. Ask again from the app."]).spawn());
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the window; where its buttons are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    st.look();
    st.mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let r = crate::draw::theme_corner(80.0, 14.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, c.frame(), ow.max(1.0), crate::draw::rim(if ow > 0.0 { oc } else { c.hair }, c.frame()), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);
    let e = (crate::draw::pad_in(r, wl, hl, 18.0) - 18.0).max(0.0);

    if st.keys.is_some() { return paint_keys(p, &mut pm, wl, hl, s, st, r, e); }

    // the title
    glyph_f(p, &mut pm, "screen_share", 34.0 + e, 36.0 + e, 24.0, accent, s, false);
    p.text_k(&mut pm, "Share your screen", (56.0 + e) * s, (30.0 + e) * s, 17.0 * s, text, 5);
    p.text_k(&mut pm, "An app wants to see a screen or a window. Pick what it may see", (56.0 + e) * s, (52.0 + e) * s, 12.0 * s, sub, 0);

    // the tabs: Screens, Windows (as niri's dialog)
    let names = ["Screens", "Windows"];
    let (tx, ty, th) = (20.0 + e, 76.0 + e, 36.0);
    let tw = 130.0;
    Painter::pill(&mut pm, tx * s, ty * s, (tw * 2.0 + 8.0) * s, th * s, (th / 2.0).min(r) * s, container);
    let at = st.mo.to(id("sp-tab", 0), st.tab as f32, 220.0, OUT_CUBIC);
    Painter::pill(&mut pm, (tx + 4.0 + at * (tw)) * s, (ty + 4.0) * s, tw * s, (th - 8.0) * s, ((th - 8.0) / 2.0).min(r) * s, accent);
    for (k, n) in names.iter().enumerate() {
        let count = st.of(k).len();
        let label = if count > 0 { format!("{n}  {count}") } else { n.to_string() };
        let nw = p.width(&label, 13.0 * s) / s;
        let on = 1.0 - (at - k as f32).abs().min(1.0);
        p.text_k(&mut pm, &label, (tx + 4.0 + k as f32 * tw + (tw - nw) / 2.0) * s, (ty + th / 2.0) * s, 13.0 * s, crate::draw::lerp(sub, on_accent, on), 5);
        hits.push((tx + 4.0 + k as f32 * tw, ty, tw, th, Hit::Tab(k)));
    }

    // the cards
    let list = st.shown();
    let (gx, gy) = (20.0 + e, GRID_Y + e);
    let gw = wl - 2.0 * gx;
    let gh = hl - gy - 76.0 - e;
    let cw = (gw - 12.0 * (COLS as f32 - 1.0)) / COLS as f32;
    if list.is_empty() {
        let msg = if st.tab == 0 { "No screens to share" } else if crate::umbriel::bedrock() { "No windows to share" } else { "No windows can be shared here yet: share a screen instead" };
        let mw = p.width(msg, 13.0 * s) / s;
        p.text_k(&mut pm, msg, (wl / 2.0 - mw / 2.0) * s, (gy + gh / 2.0) * s, 13.0 * s, sub, 0);
    }
    let laid = st.layout(gw, gh);
    // (the cards past the grid's foot scrolled to, the one picked kept in view (#745))
    if laid.is_none() {
        let rows = list.len().div_ceil(COLS) as f32;
        st.max_scroll = (rows * (CARD_H + 12.0) - 12.0 - gh).max(0.0);
        if let Some(k) = st.chosen.filter(|_| st.in_view != st.chosen).and_then(|c| list.iter().position(|x| *x == c)) {
            let top = (k / COLS) as f32 * (CARD_H + 12.0);
            if top < st.scroll { st.scroll = top; }
            if top + CARD_H > st.scroll + gh { st.scroll = top + CARD_H - gh; }
        }
        st.in_view = st.chosen;
        st.scroll = st.scroll.clamp(0.0, st.max_scroll);
    } else { st.max_scroll = 0.0; st.scroll = 0.0; }
    let sy = st.scroll;
    // (a card's clickable part: only what shows of it in the grid (#746))
    let clip = |x: f32, y: f32, w: f32, h: f32| -> Option<(f32, f32, f32, f32)> {
        let (t, b) = (y.max(gy), (y + h).min(gy + gh));
        (b - t >= 8.0).then_some((x, t, w, b - t))
    };
    if let Some(mut layer) = Pixmap::new((gw * s).ceil() as u32, (gh * s).ceil() as u32) {
        {
            let mut lm = layer.as_mut();
            // (the screens as they're set out: each where it is next to the others)
            for (k, &(ii, x, y, bw, bh)) in laid.iter().flatten().enumerate() {
                let it = &st.items[ii];
                let arrive = st.mo.arrive(id(&format!("sp-a {}", it.line), st.tab), 0.0, 1.0, (k.min(12) * 35) as f32, 260.0, OUT_CUBIC);
                let y = y + 12.0 * (1.0 - arrive);
                let chosen = st.chosen == Some(ii);
                let hot = st.hover == Some(Hit::Item(ii));
                let hk = st.mo.to(id(&format!("sp-h {}", it.line), 0), hot as u8 as f32, 140.0, OUT_CUBIC);
                let ck = st.mo.to(id(&format!("sp-c {}", it.line), 0), chosen as u8 as f32, 180.0, OUT_CUBIC);
                let cr = 10.0_f32.min(r).min(bw / 4.0).min(bh / 4.0);
                Painter::pill(&mut lm, x * s, y * s, bw * s, bh * s, cr * s, alpha(crate::draw::lerp(high, highest, hk * 0.6), arrive));
                // its picture, the whole box (a screen's picture is the screen's shape)
                let (px, py, pw, ph) = (x + 4.0, y + 4.0, bw - 8.0, bh - 8.0);
                match &it.pic {
                    Some(pic) if pw > 4.0 && ph > 4.0 => {
                        let kk = (pw * s / pic.width() as f32).min(ph * s / pic.height() as f32);
                        let (dw, dh) = (pic.width() as f32 * kk, pic.height() as f32 * kk);
                        let paint = PixmapPaint { opacity: arrive * (0.75 + 0.25 * hk.max(ck)), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        lm.draw_pixmap(0, 0, pic.as_ref(), &paint, Transform::from_row(kk, 0.0, 0.0, kk, px * s + (pw * s - dw) / 2.0, py * s + (ph * s - dh) / 2.0), None);
                    }
                    _ => glyph_f(p, &mut lm, "monitor", x + bw / 2.0, y + bh / 2.0 - 8.0, 32.0, alpha(sub, arrive), s, false),
                }
                // its name on a band along its bottom: the connector, then the maker
                let band = 24.0_f32.min(bh / 2.0);
                Painter::pill(&mut lm, (x + 4.0) * s, (y + bh - band - 4.0) * s, (bw - 8.0) * s, band * s, 6.0_f32.min(cr) * s, alpha(container, 0.85 * arrive));
                let label = if it.sub.is_empty() { it.name.clone() } else { format!("{}  ·  {}", it.name, it.sub) };
                let mut n = label.clone();
                while p.width(&n, 12.0 * s) / s > bw - 24.0 && n.chars().count() > 1 { n.pop(); }
                if n != label { n.push('…'); }
                let nw = p.width(&n, 12.0 * s) / s;
                p.text_k(&mut lm, &n, (x + (bw - nw) / 2.0) * s, (y + bh - band / 2.0 - 4.0) * s, 12.0 * s, alpha(text, arrive), 5);
                // (the one picked: ringed in the accent, over its picture)
                if ck > 0.01 {
                    crate::prefs::boxed(&mut lm, x, y, bw, bh, cr, Color::TRANSPARENT, 2.5, alpha(accent, ck * arrive), s);
                }
                if let Some((hx, hy, hw, hh)) = clip(gx + x, gy + y, bw, bh) { hits.push((hx, hy, hw, hh, Hit::Item(ii))); }
            }
            for (k, &ii) in list.iter().enumerate().filter(|_| laid.is_none()) {
                let it = &st.items[ii];
                let (x, y) = ((k % COLS) as f32 * (cw + 12.0), (k / COLS) as f32 * (CARD_H + 12.0) - sy);
                if y > gh { break; }
                if y + CARD_H < 0.0 { continue; }
                let arrive = st.mo.arrive(id(&format!("sp-a {}", it.line), st.tab), 0.0, 1.0, (k.min(12) * 35) as f32, 260.0, OUT_CUBIC);
                let y = y + 12.0 * (1.0 - arrive);
                let chosen = st.chosen == Some(ii);
                let hot = st.hover == Some(Hit::Item(ii));
                let hk = st.mo.to(id(&format!("sp-h {}", it.line), 0), hot as u8 as f32, 140.0, OUT_CUBIC);
                let ck = st.mo.to(id(&format!("sp-c {}", it.line), 0), chosen as u8 as f32, 180.0, OUT_CUBIC);
                let cr = 12.0_f32.min(r);
                Painter::pill(&mut lm, x * s, y * s, cw * s, CARD_H * s, cr * s, alpha(crate::draw::lerp(high, highest, hk * 0.6), arrive));
                // (the one picked: ringed in the accent)
                if ck > 0.01 {
                    crate::prefs::boxed(&mut lm, x, y, cw, CARD_H, cr, Color::TRANSPARENT, 2.5, alpha(accent, ck * arrive), s);
                }
                // its picture, fitted in the card's top
                let (px, py, pw, ph) = (x + 10.0, y + 10.0, cw - 20.0, CARD_H - 58.0);
                Painter::pill(&mut lm, px * s, py * s, pw * s, ph * s, 8.0_f32.min(cr) * s, alpha(container, arrive));
                match &it.pic {
                    Some(pic) => {
                        let k = (pw * s / pic.width() as f32).min(ph * s / pic.height() as f32);
                        let (dw, dh) = (pic.width() as f32 * k, pic.height() as f32 * k);
                        let paint = PixmapPaint { opacity: arrive, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        lm.draw_pixmap(0, 0, pic.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, px * s + (pw * s - dw) / 2.0, py * s + (ph * s - dh) / 2.0), None);
                    }
                    None => {
                        let icon = if it.kind == Kind::Screen { "monitor" } else { "web_asset" };
                        glyph_f(p, &mut lm, icon, px + pw / 2.0, py + ph / 2.0, 40.0, alpha(sub, arrive), s, false);
                    }
                }
                // its name, and what else is known (the screen's maker, the window's app)
                let fit = |p: &mut Painter, t: &str, size: f32| {
                    let mut n = t.to_string();
                    while p.width(&n, size * s) / s > cw - 24.0 && n.chars().count() > 1 { n.pop(); }
                    if n != t { n.push('…'); }
                    n
                };
                let name = fit(p, &it.name, 13.5);
                p.text_k(&mut lm, &name, (x + 12.0) * s, (y + CARD_H - 32.0) * s, 13.5 * s, alpha(text, arrive), 5);
                if !it.sub.is_empty() {
                    let sb = fit(p, &it.sub, 11.5);
                    p.text_k(&mut lm, &sb, (x + 12.0) * s, (y + CARD_H - 14.0) * s, 11.5 * s, alpha(sub, arrive), 0);
                }
                if let Some((hx, hy, hw, hh)) = clip(gx + x, gy + y, cw, CARD_H) { hits.push((hx, hy, hw, hh, Hit::Item(ii))); }
            }
        }
        crate::draw::blit_over(&mut pm, &layer, (gx * s).round() as i32, (gy * s).round() as i32, None);
    }

    // Cancel and Share
    let (bh, by) = (40.0, hl - 58.0 - e);
    let share_w = 120.0;
    let cancel_w = 110.0;
    let sx = wl - 20.0 - e - share_w;
    let cx = sx - 10.0 - cancel_w;
    let ch = st.mo.to(id("sp-cancel", 0), (st.hover == Some(Hit::Cancel)) as u8 as f32, 140.0, OUT_CUBIC);
    Painter::pill(&mut pm, cx * s, by * s, cancel_w * s, bh * s, (bh / 2.0).min(r) * s, crate::draw::lerp(container, highest, ch));
    let cw2 = p.width("Cancel", 13.5 * s) / s;
    p.text_k(&mut pm, "Cancel", (cx + (cancel_w - cw2) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, text, 5);
    hits.push((cx, by, cancel_w, bh, Hit::Cancel));
    let can = st.chosen.is_some();
    let sh = st.mo.to(id("sp-share", 0), (st.hover == Some(Hit::Share)) as u8 as f32, 140.0, OUT_CUBIC);
    Painter::pill(&mut pm, sx * s, by * s, share_w * s, bh * s, (bh / 2.0).min(r) * s, alpha(crate::draw::lerp(accent, text, sh * 0.15), if can { 1.0 } else { 0.4 }));
    let sw2 = p.width("Share", 13.5 * s) / s;
    p.text_k(&mut pm, "Share", (sx + (share_w - sw2) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, on_accent, 5);
    if can { hits.push((sx, by, share_w, bh, Hit::Share)); }
    p.text_k(&mut pm, "Enter shares · Esc cancels · arrows pick", (24.0 + e) * s, (by + bh / 2.0) * s, 11.5 * s, alpha(sub, 0.8), 0);
    hits
}

/// `t` cut to `w` (logical px), with … when it was longer
fn fitted(p: &mut Painter, t: &str, size: f32, w: f32, s: f32) -> String {
    let t = crate::i18n::tr(t);
    let mut n = t.to_string();
    while p.width(&n, size * s) / s > w && n.chars().count() > 1 { n.pop(); }
    if n != t { n.push('…'); }
    n
}

/// an app's name in the title: a long one cut, or what it asks for fell off the end
fn short(name: &str) -> String {
    if name.chars().count() <= 28 { name.to_string() } else { name.chars().take(27).chain(['…']).collect() }
}

/// why a row has no key, or not the one asked for
fn why(k: &Key) -> String {
    use crate::i18n::trf;
    match k.note.as_str() {
        "own" => trf("{} is one of your own shortcuts already", &[&k.note_keys]),
        "app" => trf("{} is used by {} already", &[&k.note_keys, &short(&k.note_app)]),
        "twice" => trf("{} is another shortcut of this app already", &[&k.note_keys]),
        "typing" => trf("{} is a key you type with: add Ctrl, Alt or Super", &[&k.note_keys]),
        _ => String::new(),
    }
}

/// an app's shortcuts: each with its keys (a click: others), and yes or no
#[allow(clippy::too_many_arguments)]
fn paint_keys(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut State, r: f32, e: f32) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let Some(k) = &st.keys else { return hits };
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);

    // the title
    glyph_f(p, pm, "keyboard", 34.0 + e, 36.0 + e, 24.0, accent, s, false);
    let title = if k.app.is_empty() { crate::i18n::tr("An app asks for global shortcuts").to_string() } else { crate::i18n::trf("{} asks for global shortcuts", &[&short(&k.app)]) };
    let room = wl - 80.0 - 2.0 * e;
    let title = fitted(p, &title, 17.0, room, s);
    p.text_k(pm, &title, (56.0 + e) * s, (30.0 + e) * s, 17.0 * s, text, 5);
    let line = fitted(p, "It's told when you press these keys, in any window. It sees no other keys", 12.0, room, s);
    p.text_k(pm, &line, (56.0 + e) * s, (52.0 + e) * s, 12.0 * s, sub, 0);

    // the rows
    let (gx, gy) = (20.0 + e, 76.0 + e);
    let (gw, gh) = (wl - 2.0 * gx, hl - (76.0 + e) - 76.0 - e);
    let (rh, gap) = (56.0, 8.0);
    st.max_scroll = (k.rows.len() as f32 * (rh + gap) - gap - gh).max(0.0);
    // (one waiting for its keys kept in view)
    if let Some(i) = k.recording {
        let top = i as f32 * (rh + gap);
        if top < st.scroll { st.scroll = top; }
        if top + rh > st.scroll + gh { st.scroll = top + rh - gh; }
    }
    st.scroll = st.scroll.clamp(0.0, st.max_scroll);
    let cr = 12.0_f32.min(r).min(rh / 2.0);
    let pad = crate::draw::pad_in(cr, gw, rh, 14.0);
    if let Some(mut layer) = Pixmap::new((gw * s).ceil() as u32, (gh * s).ceil() as u32) {
        let mut lm = layer.as_mut();
        let clip = |x: f32, y: f32, w: f32, h: f32| -> Option<(f32, f32, f32, f32)> {
            let (t, b) = ((gy + y).max(gy), (gy + y + h).min(gy + gh));
            (b - t >= 8.0).then_some((gx + x, t, w, b - t))
        };
        for (i, row) in k.rows.iter().enumerate() {
            let y = i as f32 * (rh + gap) - st.scroll;
            if y > gh { break; }
            if y + rh < 0.0 { continue; }
            let a = st.mo.arrive(id("sp-k", i), 0.0, 1.0, (i.min(12) * 25) as f32, 220.0, OUT_CUBIC);
            let y = y + 8.0 * (1.0 - a);
            Painter::pill(&mut lm, 0.0, y * s, gw * s, rh * s, cr * s, alpha(high, a));
            // the keys, at the right: a click waits for others
            let rec = k.recording == Some(i);
            let label = if rec { crate::i18n::tr("Press the keys…").to_string() } else if row.keys.is_empty() { crate::i18n::tr("No keys").to_string() } else { row.keys.clone() };
            let label = fitted(p, &label, 12.5, 230.0, s);
            let lw = p.width(&label, 12.5 * s) / s;
            let kw = (lw + 28.0).max(96.0);
            let clear = !row.keys.is_empty() && !rec;
            let kx = gw - pad - kw - 34.0;
            let (ky, kh) = (y + (rh - 32.0) / 2.0, 32.0);
            let hk = st.mo.to(id("sp-kh", i), (st.hover == Some(Hit::Tab(ROW_KEYS + i))) as u8 as f32, 140.0, OUT_CUBIC);
            let on = st.mo.to(id("sp-kr", i), rec as u8 as f32, 160.0, OUT_CUBIC);
            let kr = (kh / 2.0_f32).min(r);
            Painter::pill(&mut lm, kx * s, ky * s, kw * s, kh * s, kr * s, alpha(crate::draw::lerp(crate::draw::lerp(container, highest, hk), accent, on), a));
            let ink = if row.keys.is_empty() { sub } else { text };
            p.text_k(&mut lm, &label, (kx + (kw - lw) / 2.0) * s, (ky + kh / 2.0) * s, 12.5 * s, alpha(crate::draw::lerp(ink, on_accent, on), a), 5);
            if let Some((x, y, w, h)) = clip(kx, ky, kw, kh) { hits.push((x, y, w, h, Hit::Tab(ROW_KEYS + i))); }
            if clear {
                let xx = gw - pad - 26.0;
                let hx = st.mo.to(id("sp-kx", i), (st.hover == Some(Hit::Tab(ROW_CLEAR + i))) as u8 as f32, 140.0, OUT_CUBIC);
                Painter::pill(&mut lm, xx * s, (y + rh / 2.0 - 13.0) * s, 26.0 * s, 26.0 * s, 13.0_f32.min(r) * s, alpha(highest, hx * a));
                glyph_f(p, &mut lm, "close", xx + 13.0, y + rh / 2.0, 16.0, alpha(crate::draw::lerp(sub, text, hx), a), s, false);
                if let Some((x, y, w, h)) = clip(xx, y + rh / 2.0 - 13.0, 26.0, 26.0) { hits.push((x, y, w, h, Hit::Tab(ROW_CLEAR + i))); }
            }
            // what it does, as the app says it
            let tw = kx - pad - 12.0;
            let note = why(row);
            let about = fitted(p, &row.about, 13.5, tw, s);
            p.text_k(&mut lm, &about, pad * s, (y + if note.is_empty() { rh / 2.0 } else { 20.0 }) * s, 13.5 * s, alpha(text, a), 5);
            if !note.is_empty() {
                let note = fitted(p, &note, 11.5, tw, s);
                p.text_k(&mut lm, &note, pad * s, (y + 39.0) * s, 11.5 * s, alpha(danger, a), 0);
            }
        }
        crate::draw::blit_over(pm, &layer, (gx * s).round() as i32, (gy * s).round() as i32, None);
    }

    // no and yes
    let (bh, by) = (40.0, hl - 58.0 - e);
    let wide = |p: &mut Painter, t: &str| (p.width(crate::i18n::tr(t), 13.5 * s) / s + 40.0).max(110.0);
    let (nw, yw) = (wide(p, "Don't allow"), wide(p, "Allow"));
    let yx = wl - 20.0 - e - yw;
    let nx = yx - 10.0 - nw;
    let nh = st.mo.to(id("sp-cancel", 0), (st.hover == Some(Hit::Cancel)) as u8 as f32, 140.0, OUT_CUBIC);
    let br = (bh / 2.0_f32).min(r);
    Painter::pill(pm, nx * s, by * s, nw * s, bh * s, br * s, crate::draw::lerp(container, highest, nh));
    let w = p.width(crate::i18n::tr("Don't allow"), 13.5 * s) / s;
    p.text_k(pm, "Don't allow", (nx + (nw - w) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, text, 5);
    hits.push((nx, by, nw, bh, Hit::Cancel));
    let ready = st.keys.as_ref().is_some_and(|k| k.ready());
    let can = st.mo.to(id("sp-can", 0), ready as u8 as f32, 160.0, OUT_CUBIC);
    let yh = st.mo.to(id("sp-share", 0), (st.hover == Some(Hit::Share)) as u8 as f32, 140.0, OUT_CUBIC);
    Painter::pill(pm, yx * s, by * s, yw * s, bh * s, br * s, alpha(crate::draw::lerp(accent, text, yh * 0.15), 0.4 + 0.6 * can));
    let w = p.width(crate::i18n::tr("Allow"), 13.5 * s) / s;
    p.text_k(pm, "Allow", (yx + (yw - w) / 2.0) * s, (by + bh / 2.0) * s, 13.5 * s, on_accent, 5);
    if ready { hits.push((yx, by, yw, bh, Hit::Share)); }
    if st.chosen.is_some() { crate::prefs::boxed(pm, yx - 3.0, by - 3.0, yw + 6.0, bh + 6.0, br + 3.0, Color::TRANSPARENT, 2.0, accent, s); }
    let hint = fitted(p, "Click a row's keys to change them", 11.5, nx - 34.0 - e, s);
    p.text_k(pm, &hint, (24.0 + e) * s, (by + bh / 2.0) * s, 11.5 * s, sub, 0);
    hits
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_read() {
        assert_eq!(super::parse("Monitor: DP-1 Dell Inc. U2720Q").map(|x| (x.1, x.2)), Some(("DP-1".into(), "Dell Inc. U2720Q".into())));
        assert_eq!(super::parse("Window: Firefox (firefox)").map(|x| (x.1, x.2)), Some(("Firefox".into(), "firefox".into())));
        assert_eq!(super::parse("DP-1").map(|x| x.1), Some("DP-1".into()));
        assert!(super::parse("").is_none() && super::parse("no such thing").is_none());
    }

    #[test]
    fn the_main_screen_is_picked_first() {
        let dir = std::env::temp_dir().join(format!("monolith-sharepick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("list"), "Monitor: DP-2 Samsung\nMonitor: DP-1 LG\nWindow: Firefox (firefox)\n").unwrap();
        let mut st = super::State::load(&dir);
        let at = [("DP-2".to_string(), (320, 0), (1920, 1080)), ("DP-1".to_string(), (0, 1080), (2560, 1440))];
        let name = |st: &super::State| st.chosen.map(|c| st.items[c].name.clone()).unwrap_or_default();
        // (none set: the biggest; one set: that one; one set that isn't there: the biggest)
        st.place(&at, None);
        assert_eq!(name(&st), "DP-1");
        st.place(&at, Some("DP-2"));
        assert_eq!(name(&st), "DP-2");
        st.place(&at, Some("HDMI-A-1"));
        assert_eq!(name(&st), "DP-1");
        // (and again after a look at the windows)
        st.set_tab(1);
        assert_eq!(name(&st), "Firefox");
        st.set_tab(0);
        assert_eq!(name(&st), "DP-1");
        // (screens the shell doesn't know: the first, as before)
        st.place(&[], None);
        assert_eq!(name(&st), "DP-2");
        st.answer(false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// an app's shortcuts (#66): read as Bedrock wrote them, and no yes by a key or click that was
    /// under way when the window came
    #[test]
    fn shortcuts_are_asked_about() {
        let dir = std::env::temp_dir().join(format!("monolith-sharepick-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shortcuts"), r#"{"app":"discord","token":"t","recording":null,"items":[{"about":"Mute","keys":"Ctrl+Shift+M","note":"","note_keys":"","note_app":""},{"about":"Deafen","keys":"","note":"own","note_keys":"Super+D","note_app":""}]}"#).unwrap();
        let mut st = super::State::load(&dir);
        assert!(st.alive() && st.moving() && st.chosen.is_none());
        let (w, h) = (super::W, super::H);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        let hits = super::paint(&mut p, &mut buf, w, h, 1.0, &mut st);
        let has = |hits: &[(f32, f32, f32, f32, super::Hit)], x| hits.iter().any(|k| k.4 == x);
        assert!(!has(&hits, super::Hit::Share) && has(&hits, super::Hit::Cancel));
        st.set_tab(1);
        assert!(st.chosen.is_none());
        std::thread::sleep(std::time::Duration::from_millis(650));
        let hits = super::paint(&mut p, &mut buf, w, h, 1.0, &mut st);
        assert!(has(&hits, super::Hit::Share));
        // (each row's keys can be changed; only the one with keys can have them taken away)
        assert!(has(&hits, super::Hit::Tab(super::ROW_KEYS)) && has(&hits, super::Hit::Tab(super::ROW_KEYS + 1)));
        assert!(has(&hits, super::Hit::Tab(super::ROW_CLEAR)) && !has(&hits, super::Hit::Tab(super::ROW_CLEAR + 1)));
        st.set_tab(1);
        assert_eq!(st.chosen, Some(0));
        // (Bedrock stopped asking: gone)
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!st.alive() && !st.answer(true));
    }

    /// (a look at it: drawn to $PICK_PNG from the folder $PICK_DIR)
    #[test]
    #[ignore]
    fn draw_the_picker() {
        let (Ok(out), Ok(dir)) = (std::env::var("PICK_PNG"), std::env::var("PICK_DIR")) else { return };
        let s = 2.0;
        let (w, h) = ((super::W as f32 * s) as u32, (super::H as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        let mut st = super::State::load(std::path::Path::new(&dir));
        // ($PICK_AT "DP-1:0,0,2560,1440;HDMI-A-1:320,-1080,1920,1080": where the screens are)
        let at: Vec<(String, (i32, i32), (i32, i32))> = std::env::var("PICK_AT").unwrap_or_default().split(';').filter_map(|x| {
            let (n, r) = x.split_once(':')?;
            let v: Vec<i32> = r.split(',').filter_map(|k| k.trim().parse().ok()).collect();
            (v.len() == 4).then(|| (n.to_string(), (v[0], v[1]), (v[2], v[3])))
        }).collect();
        st.place(&at, std::env::var("PICK_MAIN").ok().as_deref());
        if let Ok(k) = std::env::var("PICK_STEP") { for c in k.chars() { match c { 'u' => st.step_dir(0, -1), 'd' => st.step_dir(0, 1), 'l' => st.step_dir(-1, 0), 'r' => st.step_dir(1, 0), _ => {} } } }
        for _ in 0..40 { super::paint(&mut p, &mut buf, w, h, s, &mut st); std::thread::sleep(std::time::Duration::from_millis(16)); }
        tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(out).unwrap();
    }
}
