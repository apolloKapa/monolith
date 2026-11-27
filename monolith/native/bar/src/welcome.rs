//! The welcome (the shell's apps/Welcome.qml): shown the first time Monolith starts, with
//! `monolith welcome`, or from Settings. Over your wallpaper, blurred and dimmed, a short tour that
//! makes the desktop yours as you go: hello, your look (a style, dark or light, a wallpaper), your
//! bar's style, the dock, the keys worth knowing (yours, from your keybinds), all set. Every choice
//! applies straight away. Enter / → next, ← back, Esc skips.

use serde_json::Value;
use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const STEPS: usize = 6;
const CW: f32 = 820.0;
const CH: f32 = 560.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Skip, Back, Next, Dot(usize), Mode(&'static str), Style(String), Wallpaper, Bar(&'static str), DockOn, DockShow(&'static str), Settings, Done }

pub const BARS: &[(&str, &str, &str)] = &[("island", "Island", "One pill hanging from the top"), ("fill", "Fill", "A bar along the top edge"),
    ("frame", "Frame", "The bar and a border round the screen"), ("solid", "Solid", "One floating bar"), ("modular", "Modular", "Each section on its own pill")];
pub const DOCK: &[(&str, &str, &str)] = &[("dodge", "Dodge windows", "Up, and steps aside when a window is under it"), ("always", "Always", "Always there"),
    ("empty", "On empty workspaces", "When there's nothing open"), ("edge", "Only at the edge", "Touch the bottom of the screen")];
const SHORTCUTS: &[(&str, &str, &str, &str)] = &[
    ("search", "The launcher", "launcher", "Apps, files (/), commands (>), emoji (:)"),
    ("page_info", "Control center", "system", "Wi-Fi, sound, Bluetooth, night light, power"),
    ("settings", "Settings", "settings", "Everything that can change"),
    ("wallpaper", "Wallpapers", "wallpaper", "Your wallpapers; the colours follow"),
    ("content_paste", "Clipboard", "clipboard", "What you copied"),
    ("screenshot_region", "Screenshot", "screenshot", "Draw a box, or the whole screen"),
    ("deployed_code", "AppImages", "appimages", "Drop one and it's an app"),
    ("lock", "Lock", "lock", "The lock screen"),
    ("keyboard_command_key", "Every keybind", "cheatsheet", "All of them, searchable"),
];

/// the tour: where it is, the styles to pick from, your keys for the shortcuts, the backdrop
pub struct Tour { pub step: usize, pub styles: Vec<(String, String)>, pub keys: Vec<(usize, String)>, pub back: Option<Pixmap>, pub who: String }

impl Tour {
    pub fn new() -> Tour {
        let styles = crate::makepal::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().iter()
            .filter_map(|s| Some((s["id"].as_str()?.to_string(), s["name"].as_str().unwrap_or("").to_string()))).collect();
        // (each shortcut's keys: the simplest bind whose action names it)
        let items: Vec<Value> = crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/keys.py")).arg("list").stderr(std::process::Stdio::null()).output().ok())
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
        let keys = SHORTCUTS.iter().enumerate().filter_map(|(i, (_, _, token, _))| {
            let mut found: Vec<&Value> = items.iter().filter(|it| { let a = it["action"].as_str().unwrap_or(""); a.split(|c: char| !c.is_alphanumeric()).any(|w| w == *token) }).collect();
            found.sort_by_key(|it| it["label"].as_str().unwrap_or("").matches('+').count());
            found.first().and_then(|it| it["label"].as_str()).map(|l| (i, l.to_string()))
        }).collect();
        let who = std::env::var("USER").unwrap_or_default();
        let who = { let mut c = who.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
        Tour { step: 0, styles, keys, back: None, who }
    }
}

/// the wallpaper soft as the backdrop (drawn small, then big)
pub fn backdrop(screen: &str) -> Option<Pixmap> {
    let src = crate::wall::decode(&crate::wall::path_for(screen)?)?;
    let mut px = crate::wall::render_pixmap(&src, 96, 54)?;
    for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
    Some(px)
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the words of `t` that fit in `room` at `px`, as lines
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in t.split_whitespace() {
        let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if p.width(&next, px) > room && !cur.is_empty() { out.push(std::mem::replace(&mut cur, w.to_string())); } else { cur = next; }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, t: &Tour, v: &Value, hover: Option<&Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    pm.fill(tiny_skia::Color::BLACK);
    if let Some(b) = &t.back {
        let k = (w as f32 / b.width() as f32).max(h as f32 / b.height() as f32) * 1.04;
        pm.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, (w as f32 - b.width() as f32 * k) / 2.0, (h as f32 - b.height() as f32 * k) / 2.0), None);
    }
    Painter::pill(&mut pm, 0.0, 0.0, w as f32, h as f32, 0.0, crate::draw::c(0, 0, 0, 110));
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let (frame, card) = (c.frame(), c.card());
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let acc_cont = c.m("primary_container", (60, 60, 60), 1.0);
    let (x0, y0) = (((lw - CW) / 2.0).round(), ((lh - CH) / 2.0).round());
    Painter::pill(&mut pm, x0 * s, y0 * s, CW * s, CH * s, 26.0 * s, frame);
    let hov = |h: &Hit| hover == Some(h);
    let (px0, pw) = (x0 + 40.0, CW - 80.0);
    let head = |p: &mut Painter, pm: &mut PixmapMut, title: &str, line: &str| -> f32 {
        p.text_k(pm, title, px0 * s, (y0 + 62.0) * s, 30.0 * s, text, 3);
        let mut y = y0 + 98.0;
        for l in wrap(p, line, 13.0 * s, pw * s) { p.text_k(pm, &l, px0 * s, y * s, 13.0 * s, sub, 0); y += 19.0; }
        y + 12.0
    };
    // a choice card: its name, a line, picked or not
    let choice = |p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, cw: f32, ch: f32, name: &str, desc: &str, on: bool, hot: bool| {
        Painter::pill(pm, x * s, y * s, cw * s, ch * s, 14.0 * s, if on { accent } else if hot { highest } else { high });
        if !on { } else { Painter::pill(pm, (x + 2.0) * s, (y + 2.0) * s, (cw - 4.0) * s, (ch - 4.0) * s, 12.0 * s, acc_cont); }
        p.text_k(pm, name, (x + 14.0) * s, (y + ch / 2.0 - (if desc.is_empty() { 0.0 } else { 9.0 })) * s, 13.5 * s, text, 5);
        if !desc.is_empty() {
            let mut d = desc.to_string();
            while p.width(&d, 11.0 * s) / s > cw - 40.0 && d.chars().count() > 1 { d.pop(); }
            if d != desc { d.push('…'); }
            p.text_k(pm, &d, (x + 14.0) * s, (y + ch / 2.0 + 10.0) * s, 11.0 * s, sub, 0);
        }
        if on { glyph_f(p, pm, "check_circle", x + cw - 18.0, y + 18.0, 18.0, accent, s, true); }
    };
    let get = |k: &str| { let mut cur = v; for part in k.split('.') { cur = &cur[part]; } cur.clone() };
    match t.step {
        0 => {
            // the mark: a tall slab, glowing
            let (sx, sy) = (lw / 2.0 - 22.0, y0 + 90.0);
            Painter::pill(&mut pm, (sx - 8.0) * s, (sy - 8.0) * s, 60.0 * s, 156.0 * s, 18.0 * s, alpha(accent, 0.18));
            Painter::pill(&mut pm, sx * s, sy * s, 44.0 * s, 140.0 * s, 12.0 * s, text);
            let title = if t.who.is_empty() { "Welcome to Monolith".to_string() } else { format!("Welcome to Monolith, {}", t.who) };
            let tw = p.width_k(&title, 34.0 * s, 3) / s;
            p.text_k(&mut pm, &title, (lw / 2.0 - tw / 2.0) * s, (y0 + 300.0) * s, 34.0 * s, text, 3);
            let mut y = y0 + 344.0;
            for l in wrap(p, "Your desktop, in one piece. A minute to make it yours: a look, a bar, a dock, and the few keys worth knowing. You can change all of it later in Settings.", 14.0 * s, 560.0 * s) {
                let lw2 = p.width(&l, 14.0 * s) / s;
                p.text_k(&mut pm, &l, (lw / 2.0 - lw2 / 2.0) * s, y * s, 14.0 * s, sub, 0);
                y += 22.0;
            }
        }
        1 => {
            let y = head(p, &mut pm, "Your look", "Pick a style: it changes everything at once, right behind this card. The colours come from your wallpaper.");
            let mode = get("theme.mode").as_str().unwrap_or("dark").to_string();
            let mut x = px0;
            for (id, label) in [("dark", "Dark"), ("light", "Light")] {
                let h = Hit::Mode(id);
                Painter::pill(&mut pm, x * s, y * s, 90.0 * s, 34.0 * s, 10.0 * s, if mode == id { accent } else if hov(&h) { highest } else { high });
                let tw = p.width(label, 12.5 * s) / s;
                p.text_k(&mut pm, label, (x + 45.0 - tw / 2.0) * s, (y + 17.0) * s, 12.5 * s, if mode == id { on_accent } else { text }, 5);
                hits.push((x, y, 90.0, 34.0, h));
                x += 96.0;
            }
            let bx = px0 + pw - 190.0;
            let h = Hit::Wallpaper;
            Painter::pill(&mut pm, bx * s, y * s, 190.0 * s, 34.0 * s, 10.0 * s, if hov(&h) { highest } else { high });
            glyph_f(p, &mut pm, "wallpaper", bx + 20.0, y + 17.0, 17.0, text, s, false);
            p.text_k(&mut pm, "Choose a wallpaper", (bx + 36.0) * s, (y + 17.0) * s, 12.5 * s, text, 0);
            hits.push((bx, y, 190.0, 34.0, h));
            // the styles: a grid of cards
            let cur = get("theme.style").as_str().unwrap_or("").to_string();
            let (cols, gw, gh) = (4usize, (pw - 30.0) / 4.0, 46.0);
            let gy = y + 50.0;
            for (k, (id, name)) in t.styles.iter().enumerate().take(24) {
                let (cx, cy) = (px0 + (k % cols) as f32 * (gw + 10.0), gy + (k / cols) as f32 * (gh + 8.0));
                let h = Hit::Style(id.clone());
                choice(p, &mut pm, cx, cy, gw, gh, name, "", cur == *id, hov(&h));
                hits.push((cx, cy, gw, gh, h));
            }
        }
        2 => {
            let y = head(p, &mut pm, "Your bar", "Five ways to wear it. It changes as you pick:");
            let cur = get("bar.style").as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if get("bar.shape").as_str() == Some("full") { "fill".into() } else { "island".into() });
            let (gw, gh) = ((pw - 10.0) / 2.0, 66.0);
            for (k, (id, name, desc)) in BARS.iter().enumerate() {
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + (k / 2) as f32 * (gh + 10.0));
                let h = Hit::Bar(id);
                choice(p, &mut pm, cx, cy, gw, gh, name, desc, cur == *id, hov(&h));
                hits.push((cx, cy, gw, gh, h));
            }
        }
        3 => {
            let y = head(p, &mut pm, "The dock", "Your apps along the bottom. Hold an app for a moment to rearrange them, add or remove apps.");
            let on = get("dock.enabled").as_bool() != Some(false);
            // its switch
            Painter::pill(&mut pm, px0 * s, y * s, pw * s, 52.0 * s, 14.0 * s, high);
            p.text_k(&mut pm, "Use the dock", (px0 + 16.0) * s, (y + 26.0) * s, 13.5 * s, text, 5);
            let tx = px0 + pw - 70.0;
            Painter::pill(&mut pm, tx * s, (y + 11.0) * s, 52.0 * s, 30.0 * s, 15.0 * s, if on { accent } else { highest });
            let kx = if on { tx + 26.0 } else { tx + 6.0 };
            Painter::pill(&mut pm, kx * s, (y + 15.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, if on { on_accent } else { sub });
            hits.push((px0, y, pw, 52.0, Hit::DockOn));
            p.text_k(&mut pm, "When it shows", px0 * s, (y + 76.0) * s, 11.5 * s, sub, 0);
            let cur = get("dock.show").as_str().unwrap_or("empty").to_string();
            let (gw, gh) = ((pw - 10.0) / 2.0, 70.0);
            for (k, (id, name, desc)) in DOCK.iter().enumerate() {
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + 92.0 + (k / 2) as f32 * (gh + 10.0));
                let h = Hit::DockShow(id);
                choice(p, &mut pm, cx, cy, gw, gh, name, desc, cur == *id, hov(&h) && on);
                if on { hits.push((cx, cy, gw, gh, h)); }
            }
            if !on { Painter::pill(&mut pm, px0 * s, (y + 92.0) * s, pw * s, 160.0 * s, 14.0 * s, alpha(frame, 0.6)); }
        }
        4 => {
            let y = head(p, &mut pm, "Getting around", &format!("The keys worth knowing (yours, from {}'s config), and a few things to try.", if crate::hypr::here() { "Hyprland" } else { "niri" }));
            let (gw, gh) = ((pw - 10.0) / 2.0, 46.0);
            for (k, (i, keys)) in t.keys.iter().enumerate().take(10) {
                let (ic, name, _, desc) = SHORTCUTS[*i];
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + (k / 2) as f32 * (gh + 8.0));
                Painter::pill(&mut pm, cx * s, cy * s, gw * s, gh * s, 12.0 * s, high);
                glyph_f(p, &mut pm, ic, cx + 22.0, cy + gh / 2.0, 19.0, accent, s, false);
                p.text_k(&mut pm, name, (cx + 42.0) * s, (cy + 16.0) * s, 12.5 * s, text, 5);
                let mut d = desc.to_string();
                while p.width(&d, 10.5 * s) / s > gw - 190.0 && d.chars().count() > 1 { d.pop(); }
                p.text_k(&mut pm, &d, (cx + 42.0) * s, (cy + 32.0) * s, 10.5 * s, sub, 0);
                // the keys, as keycaps, right
                let mut kx = cx + gw - 10.0;
                for key in keys.split(" + ").collect::<Vec<_>>().iter().rev() {
                    let kw = (p.width(key, 10.5 * s) / s + 14.0).max(26.0);
                    kx -= kw;
                    Painter::pill(&mut pm, kx * s, (cy + 10.0) * s, kw * s, 26.0 * s, 7.0 * s, highest);
                    let tw = p.width(key, 10.5 * s) / s;
                    p.text_k(&mut pm, key, (kx + (kw - tw) / 2.0) * s, (cy + 22.0) * s, 10.5 * s, text, 5);
                    kx -= 4.0;
                }
            }
            if t.keys.is_empty() { p.text_k(&mut pm, "Monolith's keys weren't found in your config: Settings → Keyboard shortcuts lists them all.", px0 * s, (y + 20.0) * s, 12.5 * s, sub, 0); }
        }
        _ => {
            Painter::pill(&mut pm, (lw / 2.0 - 44.0) * s, (y0 + 110.0) * s, 88.0 * s, 88.0 * s, 44.0 * s, accent);
            glyph_f(p, &mut pm, "check", lw / 2.0, y0 + 154.0, 52.0, on_accent, s, true);
            let title = "You're all set";
            let tw = p.width_k(title, 38.0 * s, 3) / s;
            p.text_k(&mut pm, title, (lw / 2.0 - tw / 2.0) * s, (y0 + 262.0) * s, 38.0 * s, text, 3);
            let mut y = y0 + 304.0;
            for l in wrap(p, "Enjoy Monolith. Settings has everything else: themes, fonts, widgets, the lock screen, displays, keyboard and more. This tour is in Settings → About.", 13.5 * s, 560.0 * s) {
                let lw2 = p.width(&l, 13.5 * s) / s;
                p.text_k(&mut pm, &l, (lw / 2.0 - lw2 / 2.0) * s, y * s, 13.5 * s, sub, 0);
                y += 21.0;
            }
            let by = y0 + CH - 120.0;
            for (k, (label, ic, h, prim)) in [("Open Settings", "settings", Hit::Settings, false), ("Start using Monolith", "rocket_launch", Hit::Done, true)].into_iter().enumerate() {
                let bw = p.width(label, 13.0 * s) / s + 56.0;
                let bx = if k == 0 { lw / 2.0 - bw - 6.0 } else { lw / 2.0 + 6.0 };
                Painter::pill(&mut pm, bx * s, by * s, bw * s, 42.0 * s, 12.0 * s, if prim { accent } else if hov(&h) { highest } else { high });
                glyph_f(p, &mut pm, ic, bx + 24.0, by + 21.0, 18.0, if prim { on_accent } else { text }, s, prim);
                p.text_k(&mut pm, label, (bx + 40.0) * s, (by + 21.0) * s, 13.0 * s, if prim { on_accent } else { text }, 5);
                hits.push((bx, by, bw, 42.0, h));
            }
        }
    }
    // the way through: skip · the steps · back / next
    let fy = y0 + CH - 58.0;
    if t.step + 1 < STEPS {
        let h = Hit::Skip;
        p.text_k(&mut pm, "Skip", (px0 + 4.0) * s, (fy + 18.0) * s, 13.0 * s, if hov(&h) { text } else { sub }, 0);
        hits.push((px0 - 6.0, fy, 60.0, 36.0, h));
    }
    let dots_w = STEPS as f32 * 16.0;
    for k in 0..STEPS {
        let dx = lw / 2.0 - dots_w / 2.0 + k as f32 * 16.0;
        let on = k == t.step;
        Painter::pill(&mut pm, (dx + if on { 0.0 } else { 3.0 }) * s, (fy + 15.0) * s, if on { 14.0 } else { 6.0 } * s, 6.0 * s, 3.0 * s, if on { accent } else { alpha(text, 0.3) });
        hits.push((dx - 2.0, fy + 6.0, 16.0, 24.0, Hit::Dot(k)));
    }
    if t.step + 1 < STEPS {
        let nw = if t.step == 0 { 128.0 } else { 110.0 };
        let nx = px0 + pw - nw;
        Painter::pill(&mut pm, nx * s, fy * s, nw * s, 38.0 * s, 12.0 * s, accent);
        p.text_k(&mut pm, if t.step == 0 { "Let's go" } else { "Next" }, (nx + 22.0) * s, (fy + 19.0) * s, 13.0 * s, on_accent, 5);
        glyph_f(p, &mut pm, "arrow_forward", nx + nw - 22.0, fy + 19.0, 17.0, on_accent, s, true);
        hits.push((nx, fy, nw, 38.0, Hit::Next));
        if t.step > 0 {
            let bx = nx - 106.0;
            let h = Hit::Back;
            Painter::pill(&mut pm, bx * s, fy * s, 96.0 * s, 38.0 * s, 12.0 * s, if hov(&h) { highest } else { high });
            glyph_f(p, &mut pm, "arrow_back", bx + 22.0, fy + 19.0, 17.0, text, s, false);
            p.text_k(&mut pm, "Back", (bx + 38.0) * s, (fy + 19.0) * s, 13.0 * s, text, 0);
            hits.push((bx, fy, 96.0, 38.0, h));
        }
    }
    let _ = card;
    hits
}
