//! Settings → Terminal: how your terminal looks and behaves, for each terminal Monolith knows
//! (scripts/terminal.py writes their files). Only what's picked is written; the rest shows what
//! the terminal's own config says.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::draw::Painter;
use tiny_skia::{Color, Pixmap, PixmapMut};

/// what terminal.py read last (the terminal in use, what it can do, what its own config says),
/// for which terminal, and when
static READ: Mutex<Option<(String, Instant, Value)>> = Mutex::new(None);
/// the compositor blurs behind windows that ask for it (told at the start, from its list)
pub static BLURS: AtomicBool = AtomicBool::new(false);

/// one write after the other, in the order picked
static WRITES: Mutex<()> = Mutex::new(());

fn script(args: &[&str]) -> Option<Value> {
    let d = crate::makepal::shell_dir()?;
    let o = std::process::Command::new("python3").arg(d.join("scripts/terminal.py")).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    serde_json::from_slice(&o.stdout).ok()
}

/// the page is shown: its terminal read. Read before: shown from that at once and read again
/// behind when it's a while ago (python took 40 ms of every look at the page); another terminal
/// picked, or never read: waited for, the page's rows hang on it
pub fn load() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let used = crate::launcher::terminal_argv().first().cloned().unwrap_or_default();
    let have = READ.lock().ok().and_then(|r| r.as_ref().filter(|r| r.0 == used).map(|r| r.1.elapsed() < Duration::from_secs(15)));
    match have {
        Some(true) => return,
        Some(false) => {
            if !BUSY.swap(true, Ordering::SeqCst) {
                let used = used.clone();
                std::thread::spawn(move || {
                    let v = script(&["read", &used]).unwrap_or_default();
                    let new = READ.lock().map(|mut r| { let new = r.as_ref().is_none_or(|r| r.2 != v); *r = Some((used, Instant::now(), v)); new }).unwrap_or(false);
                    BUSY.store(false, Ordering::SeqCst);
                    if new { crate::pages::redraw_listed(); }
                });
            }
        }
        None => {
            let v = script(&["read", &used]).unwrap_or_default();
            if let Ok(mut r) = READ.lock() { *r = Some((used, Instant::now(), v)); }
        }
    }
    // (written for each terminal here again: one installed since, or a config changed by hand)
    let want = wish(&crate::settings::raw());
    if want.as_object().is_some_and(|o| !o.is_empty()) { std::thread::spawn(move || { let _one = WRITES.lock(); script(&["apply", &want.to_string()]) }); }
}
/// Settings opened: the terminal read behind, so its page is there at once (read only)
pub fn warm() {
    let used = crate::launcher::terminal_argv().first().cloned().unwrap_or_default();
    if READ.lock().is_ok_and(|r| r.is_some()) { return; }
    let v = script(&["read", &used]).unwrap_or_default();
    if let Ok(mut r) = READ.lock() { if r.is_none() { *r = Some((used, Instant::now(), v)); } }
}

/// is something picked for it (an empty font is its own)
fn picked(x: &Value) -> bool { !x.is_null() && x.as_str() != Some("") }

/// the settings as the page shows them: what isn't picked is what the terminal's own config says
pub fn fill(v: &mut Value) {
    if let Some(r) = READ.lock().ok().and_then(|r| r.as_ref().map(|r| r.2.clone())) { fill_with(v, &r); }
}
fn fill_with(v: &mut Value, read: &Value) {
    let Some(top) = v.as_object_mut() else { return };
    let mut t = top.get("terminal").and_then(Value::as_object).cloned().unwrap_or_default();
    t.retain(|_, x| picked(x));
    let set: Vec<String> = t.keys().cloned().collect();
    for (k, x) in read["now"].as_object().into_iter().flatten() { t.entry(k.clone()).or_insert_with(|| x.clone()); }
    t.insert("_set".into(), json!(set));
    for k in ["can", "used", "other", "here", "own", "wrong"] { t.insert(format!("_{k}"), read[k].clone()); }
    top.insert("terminal".into(), Value::Object(t));
}

/// a row's value was picked in Settings (its dot, and what puts it back)
pub fn set(v: &Value, key: &str) -> bool {
    let k = key.trim_start_matches("terminal.");
    v["terminal"]["_set"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(k)))
}
pub fn any_set(v: &Value) -> bool { v["terminal"]["_set"].as_array().is_some_and(|a| !a.is_empty()) }
pub fn can(v: &Value, what: &str) -> bool { v["terminal"]["_can"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(what))) }
pub fn some(v: &Value) -> bool { v["terminal"]["_can"].as_array().is_some_and(|a| !a.is_empty()) }
/// its colours can be the theme's (Monolith makes them for these two)
pub fn themed(v: &Value) -> bool { matches!(v["terminal"]["_used"].as_str(), Some("kitty" | "foot")) }
pub fn blurs(v: &Value) -> bool { can(v, "blur") && BLURS.load(Ordering::Relaxed) }
pub fn no_blur(v: &Value) -> bool { can(v, "blur") && !BLURS.load(Ordering::Relaxed) }

fn name(id: &str) -> &str { match id { "ghostty" => "Ghostty", "alacritty" => "Alacritty", x => x } }

/// under the preview: which terminals these settings are for
pub fn says(v: &Value) -> String {
    use crate::i18n::{tr, trf};
    let t = &v["terminal"];
    let here: Vec<&str> = t["_here"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).collect();
    if let Some(o) = t["_other"].as_str().filter(|o| !o.is_empty()) {
        return trf("Monolith can't set {} up. It can for kitty, foot, Ghostty and Alacritty: pick one in Apps & startup → Default apps → Terminal app", &[&o]);
    }
    if here.is_empty() { return tr("There's no terminal here that Monolith can set up: kitty, foot, Ghostty and Alacritty are the ones").to_string(); }
    let mut s = trf("These are for {}. What you don't change stays as its own config has it", &[&here.join(", ")]);
    s = format!("{s}. {}", if t["_used"] == "kitty" { tr("Open windows change with it. Only the first time you make it see-through do they need opening again") } else { tr("The next window you open has them") });
    if let Some(w) = t["_wrong"].as_str() { s = format!("{s}. {w}"); }
    // (Alacritty reads its own file last)
    let own: Vec<&str> = t["_own"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if own.iter().any(|k| set(v, k)) { s = format!("{s}. {}", tr("What alacritty.toml itself sets counts over these: take it out of there to change it here")); }
    s
}

// ── written once it stops changing ──

fn state_file() -> std::path::PathBuf { std::path::PathBuf::from(crate::makepal::state_dir()).join("terminal.json") }

/// what's picked, as terminal.py takes it
fn wish(v: &Value) -> Value {
    let mut t = v["terminal"].as_object().cloned().unwrap_or_default();
    t.retain(|k, x| picked(x) && !k.starts_with('_'));
    Value::Object(t)
}

/// four times a second: the terminals' files written when what's picked changed (here, by
/// `monolith set`, by a profile) and stayed so for one more look, so a slider writes once
#[derive(Default)]
pub struct Sync { seen: Option<std::sync::Arc<Value>>, want: Value, done: Option<Value>, still: bool }
impl Sync {
    /// what to write now, if anything
    fn step(&mut self, now: &std::sync::Arc<Value>) -> Option<Value> {
        if !self.seen.as_ref().is_some_and(|s| std::sync::Arc::ptr_eq(s, now)) {
            self.seen = Some(now.clone());
            let w = wish(now);
            self.still = w == self.want;
            self.want = w;
            if !self.still { return None; }
        }
        self.still = true;
        let done = self.done.get_or_insert_with(|| std::fs::read_to_string(state_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({})));
        if *done == self.want { return None; }
        *done = self.want.clone();
        Some(self.want.clone())
    }
    pub fn tick(&mut self) {
        // (safe mode runs on defaults: what's yours in other programs' files stays)
        if crate::settings::safe() { return; }
        let Some(want) = self.step(&crate::settings::raw()) else { return };
        std::thread::spawn(move || {
            let _one = WRITES.lock().unwrap_or_else(|e| e.into_inner());
            let r = script(&["apply", &want.to_string()]).unwrap_or_default();
            // (one that couldn't be isn't tried, and said, again at every login)
            let f = state_file();
            if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(f, want.to_string());
            if r["ok"] != true {
                let why = r["wrong"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("The terminal's settings couldn't be written"), &why]).spawn());
            }
        });
    }
}

// ── the preview ──

/// the preview's height: always the same, so nothing under it moves
pub const STAGE: f32 = 250.0;

/// your wallpaper with the terminal over it, as it's set
pub fn stage(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, v: &Value, wall: Option<std::sync::Arc<Pixmap>>) {
    let t = &v["terminal"];
    let num = |k: &str, d: f64| t[k].as_f64().unwrap_or(d) as f32;
    let yes = |k: &str, d: bool| t[k].as_bool().unwrap_or(d);
    let (pw, ph) = ((w * s).round(), (STAGE * s).round());
    let (x0, y0) = ((x * s).round(), (y * s).round());
    match &wall {
        Some(pic) => crate::pages::blit_round(pm, pic, x0, y0, 16.0 * s),
        None => Painter::pill(pm, x0, y0, pw, ph, 16.0 * s, p.colors.m("surface_container", (20, 20, 20), 1.0)),
    }
    // (the window: its box in the middle, so the wallpaper shows round it)
    let m = (30.0 * s).round();
    let (bx, by, bw, bh) = (x0 + m, y0 + m, pw - 2.0 * m, ph - 2.0 * m);
    if bw < 40.0 || bh < 20.0 { return; }
    let clear = num("transparency", 0.0).clamp(0.0, 0.95);
    if let (true, Some(pic)) = (clear > 0.0 && yes("blur", false) && blurs(v), &wall) {
        // (soft: drawn small, then big again)
        let far = (16.0 * s).max(1.0);
        if let Some(soft) = crate::wall::render_pixmap(pic, ((pw / far) as u32).max(2), ((ph / far) as u32).max(2)).and_then(|sm| crate::wall::render_pixmap(&sm, pw as u32, ph as u32)) {
            if let Some(part) = tiny_skia::IntRect::from_xywh(m as i32, m as i32, bw as u32, bh as u32).and_then(|r| soft.as_ref().clone_rect(r)) { crate::pages::blit_round(pm, &part, bx, by, 10.0 * s); }
        }
    }
    let theme = themed(v) && v["apps"]["kitty"].as_bool() == Some(true);
    let hex = |h: &str| { let h = h.trim().trim_start_matches('#'); (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(|c| Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)) };
    let mut back = match t["background"].as_str() {
        Some("black") => Color::BLACK,
        Some("own") => t["backgroundHex"].as_str().and_then(hex).unwrap_or(Color::BLACK),
        _ if theme => p.colors.m("surface", (19, 19, 19), 1.0),
        _ => Color::from_rgba8(0, 0, 0, 255),
    };
    // (words that can be read on it)
    let light = back.red() * 0.299 + back.green() * 0.587 + back.blue() * 0.114 > 0.55;
    let text = if light { Color::from_rgba8(30, 30, 32, 255) } else { Color::from_rgba8(226, 226, 226, 255) };
    let (accent, blue) = if theme { (p.colors.accent, text) } else if light { (Color::from_rgba8(30, 110, 40, 255), Color::from_rgba8(30, 80, 170, 255)) } else { (Color::from_rgba8(178, 210, 154, 255), Color::from_rgba8(136, 195, 243, 255)) };
    back.set_alpha(1.0 - clear);
    Painter::pill(pm, bx, by, bw, bh, 10.0 * s, back);
    // (points, as terminals count them: 96 to the inch, times the screen's scale)
    let px = num("size", 11.0).clamp(4.0, 72.0) * 96.0 / 72.0 * s;
    let fam = t["font"].as_str().filter(|f| !f.is_empty()).unwrap_or("monospace").to_string();
    let k = if fam == "monospace" { p.font_k("JetBrains Mono", 0) } else { p.font_k(&fam, 0) };
    let step = p.width_k("0", px, k);
    let line = px * 1.32 * num("line", 1.0).clamp(0.7, 2.5);
    let pad = num("pad", 0.0).clamp(0.0, 200.0) * s;
    // (nothing past the window's edge: a line that doesn't fit isn't drawn, a long one is cut)
    let (left, right) = (bx + pad.min(bw / 2.0) + 4.0 * s, bx + bw - pad.min(bw / 2.0) - 4.0 * s);
    let mut ty = by + pad.min(bh / 2.0) + 4.0 * s + line / 2.0;
    let mut row = |p: &mut Painter, pm: &mut PixmapMut, parts: &[(&str, Color)]| -> Option<(f32, f32)> {
        if ty + line / 2.0 > by + bh { return None; }
        let mut tx = left;
        for (words, c) in parts {
            let words = p.fit(words, px, k, right - tx);
            p.text_k(pm, &words, tx, ty, px, *c, k);
            tx += p.width_k(&words, px, k);
        }
        let at = (tx, ty);
        ty += line;
        Some(at)
    };
    row(p, pm, &[("~ ", blue), ("❯ ", accent), ("ls Pictures", text)]);
    row(p, pm, &[("wallpapers  ", blue), ("sunset.png  notes.txt", text)]);
    row(p, pm, &[("~ ", blue), ("❯ ", accent), ("echo 0O 1lI \"quick brown fox\"", text)]);
    row(p, pm, &[("0O 1lI quick brown fox", text)]);
    if let Some((cx, cy)) = row(p, pm, &[("~ ", blue), ("❯ ", accent)]) {
        let (cy, h) = (cy - line / 2.0, line);
        if cx + step < right {
            let mut c = text;
            if yes("trail", false) { for i in 1..5 { c.set_alpha(0.12 * (5 - i) as f32); Painter::pill(pm, cx + step * 0.6 * i as f32, cy, step * 0.6, h, 1.0, c); } }
            match t["cursor"].as_str() {
                Some("beam") => Painter::pill(pm, cx, cy, (2.0 * s).max(1.0), h, 0.0, text),
                Some("underline") => Painter::pill(pm, cx, cy + h - (2.0 * s).max(1.0), step, (2.0 * s).max(1.0), 0.0, text),
                _ => Painter::pill(pm, cx, cy, step, h, 0.0, text),
            }
        }
    }
}

/// the fonts whose letters are all as wide: what a terminal can use
pub fn fonts() -> Vec<String> {
    let ask = |what: &str| std::process::Command::new("fc-list").args([what, "family"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let first = |l: &str| l.split(',').next().unwrap_or("").trim().to_string();
    let mut names: Vec<String> = ask(":spacing=100").lines().chain(ask(":spacing=90").lines()).map(first).collect();
    // (some say nothing about it, only by their name)
    names.extend(ask(":").lines().map(first).filter(|n| n.split(' ').any(|w| matches!(w, "Mono" | "Code" | "Term" | "Terminal" | "Console" | "Monospace" | "NFM"))));
    names.retain(|n| !n.is_empty() && !n.starts_with('.') && !n.contains("Emoji") && !n.contains("Symbols"));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_isnt_picked_is_the_terminal_s_own() {
        let read = json!({ "used": "kitty", "other": "", "here": [{ "id": "kitty", "name": "kitty" }], "can": ["size", "font", "pad"], "now": { "size": 14.0, "font": "Hack", "pad": 4 }, "own": [] });
        let mut v = json!({ "terminal": { "size": 12.5, "font": "" } });
        fill_with(&mut v, &read);
        assert_eq!((v["terminal"]["size"].as_f64(), v["terminal"]["font"].as_str(), v["terminal"]["pad"].as_i64()), (Some(12.5), Some("Hack"), Some(4)));
        assert!(set(&v, "terminal.size") && !set(&v, "terminal.font") && !set(&v, "terminal.pad") && any_set(&v));
        assert!(can(&v, "pad") && !can(&v, "tabs") && themed(&v) && says(&v).contains("kitty"));
        // (and what's shown is never what's written)
        assert_eq!(wish(&v)["size"], json!(12.5));
        assert!(wish(&json!({ "terminal": { "font": "", "_set": ["x"] } })).as_object().unwrap().is_empty());
        let mut none = json!({});
        fill_with(&mut none, &json!({ "other": "konsole", "can": [] }));
        assert!(!some(&none) && !any_set(&none) && says(&none).contains("konsole"));
    }

    #[test]
    fn a_slider_writes_once_and_only_a_change() {
        let mut s = Sync { done: Some(json!({})), want: json!({}), ..Default::default() };
        let a = |x: Value| std::sync::Arc::new(json!({ "terminal": x }));
        let none = a(json!({}));
        assert_eq!((s.step(&none), s.step(&none)), (None, None));
        for i in 1..5 { assert_eq!(s.step(&a(json!({ "pad": i }))), None, "still moving"); }
        let last = a(json!({ "pad": 5 }));
        assert_eq!(s.step(&last), None);
        assert_eq!(s.step(&last), Some(json!({ "pad": 5 })));
        assert_eq!(s.step(&last), None, "once");
        // (another setting changed: nothing to do with this)
        assert_eq!(s.step(&std::sync::Arc::new(json!({ "terminal": { "pad": 5 }, "bar": {} }))), None);
        // (all put back: written too, so the files go)
        let back = a(Value::Null);
        assert_eq!((s.step(&back), s.step(&back)), (None, Some(json!({}))));
    }

    #[test]
    fn the_preview_shows_what_s_set() {
        let mut p = Painter::new();
        let mut draw = |t: Value| {
            let mut pm = Pixmap::new(600, STAGE as u32).unwrap();
            let mut wall = Pixmap::new(600, STAGE as u32).unwrap();
            wall.fill(Color::from_rgba8(200, 40, 40, 255));
            stage(&mut p, &mut pm.as_mut(), 0.0, 0.0, 600.0, 1.0, &json!({ "terminal": t }), Some(std::sync::Arc::new(wall)));
            pm
        };
        let at = |pm: &Pixmap, x: u32, y: u32| { let c = pm.pixel(x, y).unwrap(); (c.red(), c.green(), c.blue()) };
        // (near the window's bottom right, where nothing's written)
        assert_eq!(at(&draw(json!({})), 550, 200), (0, 0, 0));
        let half = at(&draw(json!({ "transparency": 0.5 })), 550, 200);
        assert!((95..=105).contains(&half.0), "{half:?}");
        assert_eq!(at(&draw(json!({ "background": "own", "backgroundHex": "#102030" })), 550, 200), (16, 32, 48));
        assert_eq!(at(&draw(json!({ "transparency": 0.5 })), 10, 100), (200, 40, 40), "the wallpaper round it");
        // (any size and padding: nothing drawn outside the window)
        for (size, pad) in [(4.0, 0), (72.0, 0), (14.0, 200), (30.0, 60)] {
            let pm = draw(json!({ "size": size, "pad": pad, "trail": true, "line": 2.5 }));
            for y in 0..STAGE as u32 { for x in [5, 25, 575, 595] { let c = at(&pm, x, y); assert!(c == (200, 40, 40) || c.0 < 200 && y < 20 || y > 230 || y < 20, "{size} {pad} {x},{y}: {c:?}"); } }
        }
    }
}
