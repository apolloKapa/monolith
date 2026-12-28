//! Typed text that moves. A letter typed rises into its place and grows to its size, one taken
//! out lifts off and fades, several at once (a paste) follow one another, and the caret glides to
//! where the text ends instead of jumping there. Every field asks for its text by name each time
//! it's drawn (as draw::Motion's values are); what's still on its way keeps `moving()` true, and
//! the window with the keyboard is drawn again with each frame until it's settled (main.rs:
//! typing_kick). With animations off the text is simply drawn.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use tiny_skia::{Color, PixmapMut};

use crate::draw::{self, Painter, Tween};

/// a letter arriving, one leaving, the caret's glide, the hint's fade (ms at speed 1)
const IN_MS: f32 = 320.0;
const OUT_MS: f32 = 170.0;
const CARET_MS: f32 = 160.0;
const HINT_MS: f32 = 140.0;
/// letters that came together: each this long after the one before (the whole of it capped)
const STAGGER: f32 = 0.018;

struct Field {
    /// the text, each letter with when it arrives
    chars: Vec<(char, Instant)>,
    /// letters taken out, still fading: which, where it was (from the text's start), since when
    ghosts: Vec<(char, f32, Instant)>,
    /// the caret, from the text's start
    caret: Tween,
    seen: Instant,
    /// empty or not, and since when (the hint fades by it)
    empty: bool, flip: Instant,
}

impl Field {
    /// a field as it's found: its text there already, nothing moving
    fn at(s: &str, width: f32, now: Instant) -> Field {
        let long_ago = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        Field { chars: s.chars().map(|c| (c, long_ago)).collect(), ghosts: Vec::new(), caret: Tween::at(width), seen: now, empty: s.is_empty(), flip: long_ago }
    }
}

thread_local! {
    static FIELDS: RefCell<HashMap<u64, Field>> = RefCell::new(HashMap::new());
    static BUSY: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// the caret and the selection of the field being typed in: the text it's for (as shown: a
/// password's dots), where the caret is and where the selection started (letters from the start;
/// the same: nothing selected). A field whose text is another has its caret at its end
struct Cur { shown: String, caret: usize, anchor: usize }
thread_local! {
    static CUR: RefCell<Option<Cur>> = const { RefCell::new(None) };
    /// where each field's letters end as last drawn (canvas pixels from its start; by its text as
    /// shown, and where it starts): a click is put between the nearest two
    static GEO: RefCell<Vec<(String, f32, f32, f32, Vec<f32>)>> = const { RefCell::new(Vec::new()) };
}
/// a field's caret and the selection's other end (letters), its text `shown`
fn cur_for(shown: &str) -> (usize, usize) {
    let n = shown.chars().count();
    CUR.with(|c| c.borrow().as_ref().filter(|c| c.shown == shown).map_or((n, n), |c| (c.caret.min(n), c.anchor.min(n))))
}
fn set_cur(shown: String, caret: usize, anchor: usize) { CUR.with(|c| *c.borrow_mut() = Some(Cur { shown, caret, anchor })); }
/// where a field's caret is (letters from the start)
pub fn caret(shown: &str) -> usize { cur_for(shown).0 }
/// the selected part of a field's text (letters from, to), if any
pub fn selection(shown: &str) -> Option<(usize, usize)> { let (c, a) = cur_for(shown); (c != a).then(|| (c.min(a), c.max(a))) }
/// a press at `x`, `y` (canvas pixels) on a field drawn there with text in it: its caret put
/// there (Shift: selecting to there); the field's text, to drag the selection on with
pub fn press_at(x: f32, y: f32, extend: bool) -> Option<String> {
    let shown = GEO.with(|g| g.borrow().iter().rev().find(|f| {
        let (x0, mid, px, end) = (f.1, f.2, f.3, f.4.last().copied().unwrap_or(0.0));
        !f.0.is_empty() && (y - mid).abs() < px * 0.9 && x >= x0 - px && x <= x0 + end + px * 3.0
    }).map(|f| f.0.clone()))?;
    click(&shown, x, extend).then_some(shown)
}
/// a click in a field showing `shown` at `x` (canvas pixels): the caret there; with `extend` (Shift
/// held, or dragged) the selection runs from where it was to there. False: no such field drawn
pub fn click(shown: &str, x: f32, extend: bool) -> bool {
    let Some(at) = GEO.with(|g| g.borrow().iter().find(|f| f.0 == shown).map(|f| {
        let (x0, ends) = (f.1, &f.4);
        let mut best = (0usize, (x - x0).abs());
        for (i, e) in ends.iter().enumerate() { let d = (x - (x0 + e)).abs(); if d < best.1 { best = (i + 1, d); } }
        best.0
    })) else { return false };
    let (_, anchor) = cur_for(shown);
    let (c0, _) = cur_for(shown);
    let anchor = if extend { if selection(shown).is_some() { anchor } else { c0 } } else { at };
    set_cur(shown.to_string(), at, anchor);
    true
}

/// what a key did to a field's text (`edit`)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edit {
    /// not a key for the text: the field's own handling goes on (Enter, Escape, arrows…)
    None,
    /// the text is another now (typed, pasted, cut, deleted): search again, check again…
    Changed,
    /// taken (selected, copied), the text as it was: drawn again
    Handled,
}

/// the whole text of a field is selected (what `shown` is: the text, or its dots for a password)
pub fn select_all(shown: &str) {
    if shown.is_empty() { unselect(); } else { set_cur(shown.to_string(), shown.chars().count(), 0); }
}
/// nothing selected, the caret back at the end
pub fn unselect() { CUR.with(|c| *c.borrow_mut() = None); }

/// what's on the clipboard as text (nothing if it isn't text, or wl-paste isn't there)
fn clipboard_text() -> String {
    let out = std::process::Command::new("timeout").args(["1", "wl-paste", "--no-newline", "--type", "text"]).stderr(std::process::Stdio::null()).output();
    let t = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    // Only the line break(s) at the very end go (copied lines end in one); spaces you meant stay:
    // "blue " then "sky" made "bluesky" (#222)
    t.trim_end_matches(['\n', '\r']).to_string()
}
/// a field is one line: line breaks and tabs become spaces, other control characters go
fn one_line(t: &str) -> String { t.chars().map(|c| if c == '\n' || c == '\t' || c == '\r' { ' ' } else { c }).filter(|c| !c.is_control()).collect() }
/// copied: whether the clipboard took it (wl-copy hands it to its own copy that stays, and says
/// so at once)
pub fn copy(t: &str) -> bool {
    if t.is_empty() { return false; }
    let mut c = std::process::Command::new("wl-copy");
    c.arg("--").arg(t).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    c.status().is_ok_and(|s| s.success())
}

/// a paste read on a thread, waiting to go in: the shell isn't held while the clipboard's owner
/// answers (it was, up to a second, the bar and every menu with it (#221)). The shell is woken by
/// PASTE_WAKE and hands the field a Keysym::XF86_Paste, which puts this in
pub static PASTED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
pub static PASTE_WAKE: std::sync::OnceLock<std::sync::Mutex<calloop::channel::Sender<()>>> = std::sync::OnceLock::new();
pub fn paste_ask() {
    std::thread::spawn(|| {
        let t = clipboard_text();
        if t.is_empty() { return; }
        // (two pastes one right after the other: both, the second used to take the first's place)
        if let Ok(mut p) = PASTED.lock() { p.get_or_insert_default().push_str(&t); }
        if let Some(w) = PASTE_WAKE.get() { if let Ok(w) = w.lock() { let _ = w.send(()); } }
    });
}

/// the Latin letter of a key in another alphabet, for Ctrl's shortcuts: Greek (α ψ χ ω) and
/// Russian (ф с ч м) have their letters where A, C, X and V are, and Ctrl+A/C/X/V did nothing
/// with them on (#220)
pub fn latin(sym: smithay_client_toolkit::seat::keyboard::Keysym) -> smithay_client_toolkit::seat::keyboard::Keysym {
    use smithay_client_toolkit::seat::keyboard::Keysym as K;
    match sym {
        K::Greek_alpha | K::Greek_ALPHA | K::Cyrillic_ef | K::Cyrillic_EF => K::a,
        K::Greek_psi | K::Greek_PSI | K::Cyrillic_es | K::Cyrillic_ES => K::c,
        K::Greek_chi | K::Greek_CHI | K::Cyrillic_che | K::Cyrillic_CHE => K::x,
        K::Greek_omega | K::Greek_OMEGA | K::Cyrillic_em | K::Cyrillic_EM => K::v,
        K::Greek_finalsmallsigma | K::Greek_SIGMA | K::Cyrillic_ya | K::Cyrillic_YA => K::z,
        _ => sym,
    }
}

/// the keys every text field has, the same everywhere: Ctrl+A selects all of it, Ctrl+C copies
/// (what's selected, else all of it) and Ctrl+X cuts, Ctrl+V pastes, Ctrl+Backspace takes the
/// last word, Backspace / Delete take what's selected (else a letter), and what's typed takes the
/// place of what's selected. Fields only took letters typed and Backspace: nothing could be
/// selected, copied or pasted. `secret`: a password (shown as `dot`s): never copied or cut.
/// `max`: letters it takes at most. Keys it doesn't handle: Edit::None, for the field's own
#[allow(clippy::too_many_arguments)]
pub fn edit(text: &mut String, sym: smithay_client_toolkit::seat::keyboard::Keysym, utf8: Option<&str>, ctrl: bool, shift: bool, secret: Option<char>, max: usize) -> Edit {
    use smithay_client_toolkit::seat::keyboard::Keysym;
    let shown_of = |t: &[char]| -> String { match secret { Some(d) => d.to_string().repeat(t.len()), None => t.iter().collect() } };
    let mut chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let (mut caret, mut anchor) = cur_for(&shown_of(&chars));
    let (a, b) = (caret.min(anchor), caret.max(anchor));
    let sel = a != b;
    // (a word's start before `i`, its end after it)
    let word_left = |c: &[char], i: usize| { let mut j = i; while j > 0 && c[j - 1].is_whitespace() { j -= 1; } while j > 0 && !c[j - 1].is_whitespace() { j -= 1; } j };
    let word_right = |c: &[char], i: usize| { let mut j = i; while j < c.len() && c[j].is_whitespace() { j += 1; } while j < c.len() && !c[j].is_whitespace() { j += 1; } j };
    let sym = if ctrl { latin(sym) } else { sym };
    let out = match sym {
        // (a paste read (paste_ask) put in now)
        Keysym::XF86_Paste => {
            let Some(t) = PASTED.lock().ok().and_then(|mut p| p.take()).map(|t| one_line(&t)) else { return Edit::Handled };
            chars.drain(a..b); let add: Vec<char> = t.chars().take(max.saturating_sub(chars.len())).collect(); let k = add.len(); chars.splice(a..a, add); caret = a + k; anchor = caret; Edit::Changed
        }
        Keysym::a | Keysym::A if ctrl => { if n == 0 { return Edit::Handled; } caret = n; anchor = 0; Edit::Handled }
        Keysym::c | Keysym::C | Keysym::Insert if ctrl => {
            if secret.is_none() && n > 0 { let (f, t) = if sel { (a, b) } else { (0, n) }; copy(&chars[f..t].iter().collect::<String>()); }
            return Edit::Handled;
        }
        Keysym::x | Keysym::X if ctrl => {
            if secret.is_some() || n == 0 { return Edit::Handled; }
            let (f, t) = if sel { (a, b) } else { (0, n) };
            // (taken out only once it's on the clipboard: a copy that failed lost the text (#219))
            if !copy(&chars[f..t].iter().collect::<String>()) { return Edit::Handled; }
            chars.drain(f..t); caret = f; anchor = f; Edit::Changed
        }
        Keysym::v | Keysym::V if ctrl => { paste_ask(); return Edit::Handled; }
        Keysym::Insert if shift => { paste_ask(); return Edit::Handled; }
        Keysym::BackSpace | Keysym::Delete if sel => { chars.drain(a..b); caret = a; anchor = a; Edit::Changed }
        Keysym::BackSpace => {
            let from = if ctrl { word_left(&chars, caret) } else { caret.saturating_sub(1) };
            if from == caret { return Edit::Handled; }
            chars.drain(from..caret); caret = from; anchor = from; Edit::Changed
        }
        Keysym::Delete => {
            let to = if ctrl { word_right(&chars, caret) } else { (caret + 1).min(n) };
            if to == caret { return Edit::Handled; }
            chars.drain(caret..to); anchor = caret; Edit::Changed
        }
        // (the caret along the text, Ctrl a word at a time, Shift selecting; at its end with nothing
        // selected an arrow is the field's own (the next result, say))
        Keysym::Left | Keysym::KP_Left => {
            if n == 0 || (!sel && !shift && caret == 0) { return Edit::None; }
            if sel && !shift { caret = a; } else { caret = if ctrl { word_left(&chars, caret) } else { caret.saturating_sub(1) }; }
            if !shift { anchor = caret; }
            Edit::Handled
        }
        Keysym::Right | Keysym::KP_Right => {
            if n == 0 || (!sel && !shift && caret == n) { return Edit::None; }
            if sel && !shift { caret = b; } else { caret = if ctrl { word_right(&chars, caret) } else { (caret + 1).min(n) }; }
            if !shift { anchor = caret; }
            Edit::Handled
        }
        Keysym::Home | Keysym::KP_Home => { if n == 0 { return Edit::None; } caret = 0; if !shift { anchor = 0; } Edit::Handled }
        Keysym::End | Keysym::KP_End => { if n == 0 { return Edit::None; } caret = n; if !shift { anchor = n; } Edit::Handled }
        _ if ctrl => Edit::None,
        _ => match utf8.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) {
            Some(t) => {
                chars.drain(a..b);
                let add: Vec<char> = t.chars().take(max.saturating_sub(chars.len())).collect();
                if add.is_empty() && !sel { return Edit::Handled; }
                let k = add.len();
                chars.splice(a..a, add);
                caret = a + k; anchor = caret;
                Edit::Changed
            }
            None => { if sym == Keysym::Escape { unselect(); } return Edit::None }
        },
    };
    *text = chars.iter().collect();
    set_cur(shown_of(&chars), caret, anchor);
    out
}


/// while it's held the fields drawn are strangers to the ones on screen: a picture of a menu made
/// for a preview showed what was last typed in the real one fading out, and moved its letters on
pub struct Aside(HashMap<u64, Field>, Vec<(String, f32, f32, f32, Vec<f32>)>, Option<Instant>);
pub fn aside() -> Aside { Aside(FIELDS.with(|f| f.take()), GEO.with(|g| g.take()), BUSY.with(|b| b.take())) }
impl Drop for Aside {
    fn drop(&mut self) {
        FIELDS.with(|f| f.replace(std::mem::take(&mut self.0)));
        GEO.with(|g| g.replace(std::mem::take(&mut self.1)));
        BUSY.with(|b| b.set(self.2));
    }
}

/// something typed is still on its way: another frame is wanted
pub fn moving() -> bool { BUSY.with(|b| b.get().is_some_and(|t| Instant::now() < t)) }

pub(crate) fn busy_for(secs: f32) {
    let t = Instant::now() + Duration::from_secs_f32(secs.max(0.0));
    BUSY.with(|b| if b.get().is_none_or(|o| o < t) { b.set(Some(t)); });
}

/// a colour, `a` of the way to see-through
pub fn faded(c: Color, a: f32) -> Color { Color::from_rgba(c.red(), c.green(), c.blue(), c.alpha() * a.clamp(0.0, 1.0)).unwrap_or(c) }

/// how much of a field's hint shows (1: all of it): it fades out as the first letter comes and
/// back in when the last one goes
/// what's typed as a field `room` wide (device pixels) shows it: all of it when it fits, else its
/// end after "…", so the last letters and the caret stay in the field (it ran out past the field)
pub fn fit_end<'a>(p: &mut crate::draw::Painter, t: &'a str, px: f32, room: f32) -> std::borrow::Cow<'a, str> {
    if p.width(t, px) <= room { return t.into(); }
    let mut c: Vec<char> = t.chars().collect();
    while c.len() > 1 && p.width(&format!("…{}", c.iter().collect::<String>()), px) > room { c.remove(0); }
    format!("…{}", c.into_iter().collect::<String>()).into()
}

pub fn hint(id: u64, empty: bool) -> f32 {
    let secs = draw::ms(HINT_MS);
    if secs <= 0.0 { return empty as u8 as f32; }
    FIELDS.with(|m| m.borrow().get(&id).map_or(empty as u8 as f32, |f| {
        let t = (f.flip.elapsed().as_secs_f32() / secs).min(1.0);
        if f.empty { t } else { 1.0 - t }
    }))
}

/// what changed between two texts: how many letters at the start stayed
fn kept(old: &[(char, Instant)], new: &[char]) -> usize { old.iter().zip(new).take_while(|(a, b)| a.0 == **b).count() }

impl Painter {
    /// a field its owner draws itself (a colour's code), text `s` from `x` at `mid`: where its
    /// letters end is kept, so a press in it puts the caret there (#981)
    pub fn field_seen(&mut self, s: &str, x: f32, mid: f32, px: f32, k: u8) {
        let width = self.width_k(s, px, k);
        let mut sum = 0.0;
        let mut ends: Vec<f32> = s.chars().map(|c| { sum += self.advance(c, px, k); sum }).collect();
        if sum > 0.0 { let fix = width / sum; for e in &mut ends { *e *= fix; } }
        GEO.with(|g| { let mut g = g.borrow_mut(); g.retain(|f| f.0 != s); if g.len() > 16 { g.remove(0); } g.push((s.to_string(), x, mid, px, ends)); });
    }
    /// the text of the field `id`, its letters arriving and leaving as they're typed; where its
    /// caret is right now (gliding to the text's end)
    #[allow(clippy::too_many_arguments)]
    pub fn typed(&mut self, pm: &mut PixmapMut, id: u64, s: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
        let width = self.width_k(s, px, k);
        // (where each letter ends: the caret's place, a selection's, a click's)
        let all: Vec<char> = s.chars().collect();
        let mut sum = 0.0;
        let mut ends: Vec<f32> = all.iter().map(|&c| { sum += self.advance(c, px, k); sum }).collect();
        if sum > 0.0 { let fix = width / sum; for e in &mut ends { *e *= fix; } }
        let at = |i: usize| if i == 0 { 0.0 } else { ends.get(i - 1).copied().unwrap_or(width) };
        GEO.with(|g| { let mut g = g.borrow_mut(); g.retain(|f| f.0 != s); if g.len() > 16 { g.remove(0); } g.push((s.to_string(), x, mid, px, ends.clone())); });
        let (caret_i, _) = cur_for(s);
        let caret_w = at(caret_i);
        // (what's selected: a highlight behind it)
        if let Some((f, t)) = selection(s) {
            let hl = Color::from_rgba(col.red(), col.green(), col.blue(), 0.22).unwrap_or(col);
            let (x0, x1) = (at(f), at(t));
            Painter::pill_plain(pm, x + x0 - px * 0.1, mid - px * 0.72, x1 - x0 + px * 0.2, px * 1.44, px * 0.2, hl);
        }
        let (t_in, t_out) = (draw::ms(IN_MS), draw::ms(OUT_MS));
        // (animations off, or emoji in their own colours: as it is)
        if t_in <= 0.0 || k == 2 {
            FIELDS.with(|m| m.borrow_mut().remove(&id));
            self.text_k(pm, s, x, mid, px, col, k);
            return x + caret_w;
        }
        let now = Instant::now();
        let mut f = FIELDS.with(|m| m.borrow_mut().remove(&id)).unwrap_or_else(|| Field::at(s, width, now));
        let new: Vec<char> = s.chars().collect();
        if f.chars.len() != new.len() || kept(&f.chars, &new) != new.len() {
            let pre = kept(&f.chars, &new);
            // (a field not drawn in a while whose text is another one altogether, a menu opened
            // again say, or a whole page of text at once: it's simply there)
            let stale = f.seen.elapsed() > Duration::from_millis(1200) && (new.is_empty() || pre == 0);
            if stale || new.len() > pre + 48 {
                f = Field::at(s, width, now);
            } else {
                let mut gx: f32 = f.chars[..pre].iter().map(|c| self.advance(c.0, px, k)).sum();
                for i in pre..f.chars.len() {
                    let ch = f.chars[i].0;
                    if f.ghosts.len() < 48 { f.ghosts.push((ch, gx, now)); }
                    gx += self.advance(ch, px, k);
                }
                f.chars.truncate(pre);
                for (i, &ch) in new[pre..].iter().enumerate() {
                    f.chars.push((ch, now + Duration::from_secs_f32((i as f32 * STAGGER).min(0.25) * t_in / (IN_MS / 1000.0))));
                }
                if f.empty != new.is_empty() { f.empty = new.is_empty(); f.flip = now; }
            }
        }
        f.seen = now;
        f.caret.go(caret_w, draw::ms(CARET_MS), draw::OUT_CUBIC);

        let mut busy = 0f32;
        // the letters taken out: lifting off, shrinking, fading
        f.ghosts.retain(|g| g.2.elapsed().as_secs_f32() < t_out);
        for &(ch, off, at) in &f.ghosts {
            let t = at.elapsed().as_secs_f32() / t_out;
            self.glyph_moved(pm, ch, x + off, mid, px, col, k, 1.0 - 0.4 * t * t, -px * 0.45 * t * t, (1.0 - t) * (1.0 - t));
            busy = busy.max(t_out * (1.0 - t));
        }
        // the text: what has settled drawn as text is, a letter on its way by itself
        let (mut cx, mut run, mut run_x) = (x, String::new(), x);
        for &(ch, born) in &f.chars {
            let adv = self.advance(ch, px, k);
            let age = now.saturating_duration_since(born).as_secs_f32();
            if born <= now && age >= t_in {
                if run.is_empty() { run_x = cx; }
                run.push(ch);
            } else {
                if !run.is_empty() { self.text_k(pm, &run, run_x, mid, px, col, k); run.clear(); }
                if born <= now {
                    // (up from below and out to its size, a little past both and back; seen at once)
                    let e = draw::curve(draw::OUT_BACK, age / t_in);
                    let a = (age / draw::ms(110.0).max(1e-4)).min(1.0);
                    self.glyph_moved(pm, ch, cx, mid, px, col, k, 0.5 + 0.5 * e, px * 0.6 * (1.0 - e), a);
                }
                busy = busy.max(born.saturating_duration_since(now).as_secs_f32() + t_in - age);
            }
            cx += adv;
        }
        if !run.is_empty() { self.text_k(pm, &run, run_x, mid, px, col, k); }
        if f.caret.moving() { busy = busy.max(0.05); }
        let hint_left = draw::ms(HINT_MS) - f.flip.elapsed().as_secs_f32();
        if hint_left > 0.0 { busy = busy.max(hint_left); }
        if busy > 0.0 { busy_for(busy + 0.04); }
        let caret = x + f.caret.now();
        FIELDS.with(|m| {
            let mut m = m.borrow_mut();
            // (fields long gone: forgotten)
            if m.len() > 64 { m.retain(|_, f| f.seen.elapsed() < Duration::from_secs(120)); }
            m.insert(id, f);
        });
        caret
    }

    /// how far a letter moves the pen on
    pub(crate) fn advance(&mut self, ch: char, px: f32, k: u8) -> f32 { self.glyph_k(ch, px, k).map_or(0.0, |(m, _)| m.advance_width) }

    /// one letter of a text at `x`, at `scale` about its own middle, `dy` lower, `alpha` of itself.
    /// At scale 1 with no offset it falls exactly where text_k draws it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn glyph_moved(&mut self, pm: &mut PixmapMut, ch: char, x: f32, mid: f32, px: f32, col: Color, k: u8, scale: f32, dy: f32, alpha: f32) {
        if alpha <= 0.003 || scale <= 0.01 { return; }
        let (asc, desc) = self.metrics(px, k);
        let base = (mid + (asc + desc) / 2.0).round();
        let Some((m, bmp)) = self.glyph_k(ch, px, k).map(|(m, b)| (*m, b.clone())) else { return };
        if m.width == 0 || m.height == 0 { return; }
        // (where it rests, on whole pixels as text_k has it)
        let gx = (x + m.xmin as f32).round();
        let gy = (base - m.height as f32 - m.ymin as f32).round();
        let (gw, gh) = (m.width as f32, m.height as f32);
        // (scaled about the middle of its own picture across, the text's middle line down)
        let x0 = gx + gw / 2.0 - gw * scale / 2.0;
        let y0 = mid + (gy - mid) * scale + dy;
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
        let cov_at = |ix: i32, iy: i32| -> f32 { if ix < 0 || iy < 0 || ix >= m.width as i32 || iy >= m.height as i32 { 0.0 } else { bmp[iy as usize * m.width + ix as usize] as f32 } };
        let data = pm.data_mut();
        for py in (y0.floor() as i32).max(0)..((y0 + gh * scale).ceil() as i32).min(h) {
            let sy = (py as f32 + 0.5 - y0) / scale - 0.5;
            let (iy, fy) = (sy.floor() as i32, sy - sy.floor());
            for pxx in (x0.floor() as i32).max(0)..((x0 + gw * scale).ceil() as i32).min(w) {
                let sx = (pxx as f32 + 0.5 - x0) / scale - 0.5;
                let (ix, fx) = (sx.floor() as i32, sx - sx.floor());
                let cov = (cov_at(ix, iy) * (1.0 - fx) + cov_at(ix + 1, iy) * fx) * (1.0 - fy) + (cov_at(ix, iy + 1) * (1.0 - fx) + cov_at(ix + 1, iy + 1) * fx) * fy;
                // (in whole steps, as text_k blends: at rest it's the same picture to the last bit)
                let c = (cov * alpha).round() as u32;
                if c == 0 { continue; }
                let a = c * src[3] / 255;
                let i = ((py * w + pxx) * 4) as usize;
                for j in 0..4 { data[i + j] = (src[j] * c / 255 + data[i + j] as u32 * (255 - a) / 255) as u8; }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> tiny_skia::Pixmap { tiny_skia::Pixmap::new(w, h).unwrap() }

    #[test]
    fn a_settled_letter_is_drawn_exactly_as_text_is() {
        let mut p = Painter::new();
        let col = Color::from_rgba8(230, 230, 230, 255);
        let (mut a, mut b) = (canvas(120, 40), canvas(120, 40));
        p.text_k(&mut a.as_mut(), "g", 20.3, 20.0, 16.0, col, 0);
        p.glyph_moved(&mut b.as_mut(), 'g', 20.3, 20.0, 16.0, col, 0, 1.0, 0.0, 1.0);
        assert!(a.data().iter().any(|&v| v != 0), "the test font drew nothing");
        assert!(a.data() == b.data(), "a letter at rest differs from the text's own");
    }

    #[test]
    fn text_found_as_it_is_does_not_move_and_typing_does() {
        let mut p = Painter::new();
        let col = Color::from_rgba8(230, 230, 230, 255);
        let id = draw::mid("typed-test", 1);
        let (mut plain, mut first) = (canvas(200, 40), canvas(200, 40));
        let end = p.text_k(&mut plain.as_mut(), "abc", 10.0, 20.0, 16.0, col, 0);
        // (a field seen for the first time: its text is there, the caret at its end)
        let caret = p.typed(&mut first.as_mut(), id, "abc", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() == first.data());
        assert!((caret - end).abs() < 0.01);
        if draw::ms(IN_MS) <= 0.0 { return; }
        // (a letter typed: not all there at once, the caret not at the end yet, more frames wanted)
        let (mut plain, mut next) = (canvas(200, 40), canvas(200, 40));
        let end = p.text_k(&mut plain.as_mut(), "abcd", 10.0, 20.0, 16.0, col, 0);
        let caret = p.typed(&mut next.as_mut(), id, "abcd", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() != next.data());
        assert!(caret < end);
        assert!(moving());
        assert_eq!(hint(id, false), 0.0);
        // (taken out again: it's still seen for a moment, leaving)
        let (mut plain, mut back) = (canvas(200, 40), canvas(200, 40));
        p.text_k(&mut plain.as_mut(), "abc", 10.0, 20.0, 16.0, col, 0);
        p.typed(&mut back.as_mut(), id, "abc", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() != back.data());
    }

    #[test]
    fn what_stayed_is_counted_from_the_start() {
        let now = Instant::now();
        let old: Vec<(char, Instant)> = "fire".chars().map(|c| (c, now)).collect();
        assert_eq!(kept(&old, &"firefox".chars().collect::<Vec<_>>()), 4);
        assert_eq!(kept(&old, &"fir".chars().collect::<Vec<_>>()), 3);
        assert_eq!(kept(&old, &"wire".chars().collect::<Vec<_>>()), 0);
    }
}
