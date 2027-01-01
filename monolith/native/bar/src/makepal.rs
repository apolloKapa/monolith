//! The colours, made here (what the Quickshell shell's core/Wall.qml, Look.qml, Theme.qml and
//! AppColours.qml do): the wallpaper's (matugen, into next-palette.json) for a new wallpaper or
//! dark/light; then the shell's own palette (shell-palette.json: the roles, and the fills it
//! draws with) from the style, the colour theme picked (themes/<name>.json, or the style's own),
//! its adjustments and your own colours; then the apps' colours (scripts/app_colours.py), the
//! fastfetch logo, dark or light for the apps, and the login screen (scripts/login_sync.py).
//! All on a thread of its own; asked again while it works, it goes again after.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

// ── colours, as Qt's QColor does them ──

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C { pub r: f64, pub g: f64, pub b: f64, pub a: f64 }

impl C {
    pub fn parse(s: &str) -> Option<C> {
        let h = s.trim().strip_prefix('#')?;
        let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|x| x as f64 / 255.0);
        match h.len() {
            // (`get`: three bytes that are one letter, "#€", are no colour: cut by bytes it stopped the shell (#979))
            3 => { let d = |i: usize| u8::from_str_radix(&h.get(i..i + 1)?.repeat(2), 16).ok().map(|x| x as f64 / 255.0); Some(C { r: d(0)?, g: d(1)?, b: d(2)?, a: 1.0 }) }
            6 => Some(C { r: v(0)?, g: v(2)?, b: v(4)?, a: 1.0 }),
            // (Qt's: #aarrggbb)
            8 => Some(C { a: v(0)?, r: v(2)?, g: v(4)?, b: v(6)? }),
            _ => None,
        }
    }
    fn of(v: &Value) -> Option<C> { v.as_str().and_then(C::parse) }
    pub fn hex(&self) -> String {
        let h = |v: f64| format!("{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("#{}{}{}", h(self.r), h(self.g), h(self.b))
    }
    /// as Qt writes a colour: #rrggbb, #aarrggbb when it's see-through
    fn qt_string(&self) -> String {
        if self.a < 0.999 { format!("#{:02x}{}", (self.a.clamp(0.0, 1.0) * 255.0).round() as u8, &self.hex()[1..]) } else { self.hex() }
    }
    fn alpha(self, a: f64) -> C { C { a, ..self } }
    fn lum(&self) -> f64 { 0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b }
    fn mix(self, b: C, t: f64) -> C { C { r: self.r + (b.r - self.r) * t, g: self.g + (b.g - self.g) * t, b: self.b + (b.b - self.b) * t, a: 1.0 } }
    /// Qt.tint: `t` laid over this by its alpha
    fn tint(self, t: C) -> C { let k = t.a; C { r: t.r * k + self.r * (1.0 - k), g: t.g * k + self.g * (1.0 - k), b: t.b * k + self.b * (1.0 - k), a: 1.0 } }
    /// (hue 0..1, or -1 for a grey; saturation; lightness), as QColor's hsl*
    fn hsl(&self) -> (f64, f64, f64) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let l = (mx + mn) / 2.0;
        let d = mx - mn;
        if d < 1e-9 { return (-1.0, 0.0, l); }
        let s = if l < 0.5 { d / (mx + mn) } else { d / (2.0 - mx - mn) };
        let h = if mx == self.r { ((self.g - self.b) / d).rem_euclid(6.0) } else if mx == self.g { (self.b - self.r) / d + 2.0 } else { (self.r - self.g) / d + 4.0 };
        (h / 6.0, s, l)
    }
    fn hsla(h: f64, s: f64, l: f64, a: f64) -> C {
        if s <= 0.0 { return C { r: l, g: l, b: l, a }; }
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let f = |t: f64| { let t = t.rem_euclid(1.0); if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t } else if t < 0.5 { q } else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 } else { p } };
        C { r: f(h + 1.0 / 3.0), g: f(h), b: f(h - 1.0 / 3.0), a }
    }
    /// a see-through colour as it looks over `under`
    fn over(self, under: C) -> C { let a = self.a; C { r: self.r * a + under.r * (1.0 - a), g: self.g * a + under.g * (1.0 - a), b: self.b * a + under.b * (1.0 - a), a: 1.0 } }
}

#[derive(Clone, Copy, Default)]
struct Adjust { hue: f64, sat: f64, light: f64, con: f64 }

impl Adjust {
    fn of(v: &Value) -> Adjust { Adjust { hue: v["hue"].as_f64().unwrap_or(0.0), sat: v["saturation"].as_f64().unwrap_or(0.0), light: v["brightness"].as_f64().unwrap_or(0.0), con: v["contrast"].as_f64().unwrap_or(0.0) } }
    fn any(&self) -> bool { self.hue != 0.0 || self.sat != 0.0 || self.light != 0.0 || self.con != 0.0 }
}

/// Look.tuneColour
fn tune_colour(value: &str, a: Adjust) -> String {
    let Some(c) = C::parse(value) else { return value.to_string() };
    let mut k = c;
    if a.hue != 0.0 || a.sat != 0.0 {
        let (h0, s0, l0) = c.hsl();
        let grey = h0 < 0.0 || s0 < 0.005;
        let h = if grey { 0.0 } else { ((h0 + a.hue / 360.0) % 1.0 + 1.0) % 1.0 };
        let s = if grey { 0.0 } else { (s0 * (1.0 + a.sat / 100.0)).clamp(0.0, 1.0) };
        k = C::hsla(h, s, l0, 1.0);
    }
    let mut ch = [k.r, k.g, k.b];
    if a.con != 0.0 { let f = 1.0 + a.con / 100.0 * if a.con > 0.0 { 0.8 } else { 0.6 }; for v in &mut ch { *v = (*v - 0.5) * f + 0.5; } }
    if a.light != 0.0 { let b = a.light / 100.0 * 0.6; for v in &mut ch { *v = if b > 0.0 { *v + (1.0 - *v) * b } else { *v * (1.0 + b) }; } }
    let h = |v: f64| format!("{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    // (the see-through first, as it's read (Qt's #aarrggbb): it was written last, and a see-through
    // colour of a theme with an adjustment came out another colour (#979))
    format!("#{}{}{}{}", if c.a < 0.999 { h(c.a) } else { String::new() }, h(ch[0]), h(ch[1]), h(ch[2]))
}

fn tune(src: &Map<String, Value>, a: Adjust) -> Map<String, Value> {
    if !a.any() { return src.clone(); }
    src.iter().map(|(k, v)| (k.clone(), v.as_str().map_or(v.clone(), |s| Value::String(tune_colour(s, a))))).collect()
}

/// one colour light for dark and the other way, hue and saturation kept: turned twice it's itself
/// (an edit of yours is kept this way, and shown as you picked it (#570))
fn inverse(c: C) -> C { let (h, s, l) = c.hsl(); C::hsla(h.max(0.0), s, 1.0 - l, c.a) }

/// contrast (WCAG 2) between two colours
fn contrast(a: C, b: C) -> f64 {
    let l = |c: C| crate::finish::rel_lum(c.r as f32, c.g as f32, c.b as f32);
    crate::finish::contrast(l(a), l(b)) as f64
}

/// the least contrast of a theme's small words with its page
const SMALL: f64 = 3.5;

/// `c` made lighter or darker, away from `bg`, until it reads on it (`min`:1)
fn reads(c: C, bg: C, min: f64) -> C {
    let (h, s, l) = c.hsl();
    let up = bg.lum() < 0.5;
    (0..=50).map(|i| C::hsla(h.max(0.0), s, if up { l + (1.0 - l) * i as f64 / 50.0 } else { l * (1.0 - i as f64 / 50.0) }, c.a)).find(|x| contrast(*x, bg) >= min).unwrap_or(if up { C { r: 1.0, g: 1.0, b: 1.0, a: c.a } } else { C { r: 0.0, g: 0.0, b: 0.0, a: c.a } })
}

/// a theme's colours turned round, light for dark and the other way (Look.flip). The backgrounds and
/// greys keep how much colour they have, not their saturation (a page's faint cream was turned into
/// strong olive, a dark theme's hint of red into pink), and are bent so the page comes out properly
/// dark or light instead of half way; the accents keep their colour and are made to read on it.
fn flip(src: &Map<String, Value>) -> Map<String, Value> {
    const GREYS: [&str; 12] = ["base", "mantle", "crust", "surface0", "surface1", "surface2", "overlay0", "overlay1", "overlay2", "text", "subtext0", "subtext1"];
    let get = |k: &str| src.get(k).and_then(C::of);
    let base = get("base");
    // (how the lightness is bent: the page at 0.07 from white, or 0.12 from black at most)
    let (dark, bend) = base.map_or((true, 1.0), |b| {
        let l = b.hsl().2;
        let (dark, l, want) = if b.lum() < 0.5 { (true, l, 0.07f64) } else { (false, 1.0 - l, 0.12) };
        (dark, if l > want && l < 0.95 { want.ln() / l.ln() } else { 1.0 })
    });
    let grey = |c: C| {
        let (h, _, l) = c.hsl();
        let chroma = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
        let l = if dark { 1.0 - l.powf(bend) } else { (1.0 - l).powf(bend) };
        let room = 1.0 - (2.0 * l - 1.0).abs();
        C::hsla(h.max(0.0), if room > 1e-6 { (chroma / room).min(0.75) } else { 0.0 }, l, c.a)
    };
    // (what words and accents are on: the page and the cards; the one harder to read on)
    let page = base.map(grey);
    let card = get("surface1").map(grey).or(page);
    let on = |c: C, min: f64| { let c = page.map_or(c, |b| reads(c, b, min)); card.map_or(c, |b| reads(c, b, min)) };
    src.iter().map(|(k, v)| {
        let Some(c) = C::of(v) else { return (k.clone(), v.clone()) };
        let c = match k.as_str() {
            "text" => on(grey(c), 7.0),
            "subtext0" | "subtext1" => on(grey(c), 4.5),
            k if GREYS.contains(&k) => grey(c),
            // (an accent stays the colour it is, only as much lighter or darker as it takes to read:
            // turned round, a lavender was a harsh navy; a black or a grey one is turned)
            _ => on(if c.hsl().1 > 0.15 { c } else { grey(c) }, 3.2),
        };
        (k.clone(), Value::String(c.qt_string()))
    }).collect()
}

/// a theme's colours with your changes, turned round: the changes as you picked them
fn turned(base: &Map<String, Value>, adjust: &Value, overrides: &Map<String, Value>) -> Map<String, Value> {
    let mut m = flip(&tune(base, Adjust::of(adjust)));
    for (k, x) in overrides { m.insert(k.clone(), x.as_str().map_or(x.clone(), |s| Value::String(flip_one(s)))); }
    m
}

/// the shell's folder (styles.js, themes/, scripts/)
pub fn shell_dir() -> Option<PathBuf> { crate::helper::shell_dir() }
fn home() -> String { std::env::var("HOME").unwrap_or_default() }
/// where the colours are kept (~/.local/state/monolith, or under XDG_STATE_HOME): palette.rs reads
/// shell-palette.json from here too (it read ~/.local/state whatever XDG_STATE_HOME said, and with
/// that set elsewhere no colour change ever reached the shell)
pub fn state_dir() -> String { format!("{}/monolith", std::env::var("XDG_STATE_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{}/.local/state", home()))) }
fn read_json(p: impl AsRef<Path>) -> Value { std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null) }

/// styles.js's list (a JSON array in a JS file)
pub fn styles(dir: &Path) -> Vec<Value> {
    let t = std::fs::read_to_string(dir.join("core/styles.js")).unwrap_or_default();
    // (`var list = [ … ];`: the comments above it have brackets of their own)
    let Some(start) = t.find("var list") else { return Vec::new() };
    let (Some(i), Some(j)) = (t[start..].find('[').map(|i| i + start), t.rfind(']')) else { return Vec::new() };
    // (a file cut short: its last ] can come before the list's [)
    t.get(i..=j).and_then(|l| serde_json::from_str::<Value>(l).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

/// a style that comes in several sets of colours (Cyberpunk: theme.cyber.colours) with the one
/// picked in `theme` as its own
pub fn schemed(mut style: Value, theme: &Value) -> Value {
    let set = theme["cyber"]["colours"].as_str().and_then(|k| style["schemes"].as_array()?.iter().find(|s| s["id"] == k)).map(|s| s["colors"].clone());
    if let Some(c) = set { style["colors"] = c; }
    // (a style with a set of its own for light mode, Dark Aero's charcoal: what's in it takes the place
    // of the style's)
    if theme["mode"].as_str() == Some("light") && let Some(l) = style["light"].as_object().cloned() && let Some(s) = style.as_object_mut() { s.extend(l); }
    style
}

/// whether the colours in use, `name`, are turned round for dark or light. Never a style's that has a
/// set of its own for each
fn turned_round(theme: &Value, style: &Value, name: &str) -> bool { theme["paletteFlip"].as_str() == Some(name) && !(name == "style" && style["light"].is_object()) }

/// what the shell's palette is made from, and what came of it
pub struct Made { pub palette: Value, pub apps_mode: String, pub login: Vec<String>, pub accent: String, pub danger: String, pub corner: i64 }

/// the theme picked by name ("Matugen", as the old shell kept the wallpaper's colours, is the wallpaper's)
fn picked_of(theme: &Value) -> &str { match theme["palette"].as_str().unwrap_or("") { "Matugen" => "wallpaper", p => p } }

/// dark or light, as the wallpaper's colours are made for
fn mode_of(v: &Value) -> &'static str { if v["theme"]["mode"].as_str() == Some("light") { "light" } else { "dark" } }

/// the key the whole-theme adjustments are kept under, for an edited theme's key: the wallpaper's
/// colours keep one for dark and light both ("wallpaper"), their single colours one each
/// ("wallpaper:dark", "wallpaper:light"): a background picked for dark is no background for light
pub fn adjust_key(key: &str) -> &str { if key.starts_with("wallpaper:") { "wallpaper" } else { key } }

/// a colour theme's colours with your changes: the whole set turned (`adjust`), then each colour
/// you set yourself (`overrides`) in its place
pub fn edited(base: &Map<String, Value>, adjust: &Value, overrides: &Map<String, Value>) -> Map<String, Value> {
    let mut m = tune(base, Adjust::of(adjust));
    for (k, x) in overrides { m.insert(k.clone(), x.clone()); }
    m
}

/// the wallpaper's roles (matugen's: role → {dark, light, default} → color) as one colour each, for `mode`
pub fn wall_flat(roles: &Map<String, Value>, mode: &str) -> Map<String, Value> {
    roles.iter().filter_map(|(k, r)| {
        let c = r[mode]["color"].as_str().or_else(|| r["default"]["color"].as_str()).filter(|c| C::parse(c).is_some())?;
        Some((k.clone(), Value::String(c.to_string())))
    }).collect()
}

/// your changes laid over the wallpaper's colours as matugen made them, so they hold for every new
/// wallpaper: the whole set turned (`adjust`: hue, saturation, brightness, contrast), then each
/// colour you picked (`overrides`: role → colour) in place of the made one, for `mode`
pub fn wall_edits(roles: &Map<String, Value>, adjust: &Value, overrides: &Map<String, Value>, mode: &str) -> Map<String, Value> {
    let a = Adjust::of(adjust);
    roles.iter().map(|(k, r)| {
        let mut r = r.clone();
        if let Some(o) = r.as_object_mut() {
            if a.any() {
                for x in o.values_mut() {
                    let Some(c) = x["color"].as_str().map(|c| tune_colour(c, a)) else { continue };
                    x["color"] = Value::String(c);
                }
            }
            // (yours: solid, as the wallpaper's are; the mode's own and the default both, as the apps read either)
            if let Some(c) = overrides.get(k).and_then(C::of) {
                for which in [mode, "default"] { o.insert(which.to_string(), json!({ "color": c.hex() })); }
            }
        }
        (k.clone(), r)
    }).collect()
}

/// the theme being edited (Settings → Edit colours): its key in theme.overrides / theme.adjust,
/// its colours as they come, and as they are with the changes. The wallpaper's too: its roles as
/// matugen made them for this wallpaper (None till it has)
pub fn editing(v: &Value, dir: &Path) -> Option<(String, Map<String, Value>, Map<String, Value>)> {
    let theme = &v["theme"];
    let list = styles(dir);
    let sid = theme["style"].as_str().unwrap_or("material");
    let style = schemed(list.iter().find(|s| s["id"].as_str() == Some(sid)).cloned().unwrap_or(Value::Null), theme);
    let style_id = style["id"].as_str().unwrap_or("material").to_string();
    let picked = picked_of(theme);
    let name = if !picked.is_empty() { picked.to_string() } else if style["colors"].is_object() && style["matugen"].as_bool() != Some(true) { "style".into() } else { "wallpaper".into() };
    if name == "wallpaper" {
        let mode = mode_of(v);
        let roles = read_json(format!("{}/next-palette.json", state_dir()))["colors"].as_object().cloned().unwrap_or_default();
        let base = wall_flat(&roles, mode);
        if base.is_empty() { return None; }
        let key = format!("wallpaper:{mode}");
        let overrides = theme["overrides"][&key].as_object().cloned().unwrap_or_default();
        let raw = wall_flat(&wall_edits(&roles, &theme["adjust"]["wallpaper"], &overrides, mode), mode);
        return Some((key, base, raw));
    }
    let base: Map<String, Value> = match name.as_str() { "style" => style["colors"].as_object().cloned()?, _ => read_json(dir.join(format!("themes/{name}.json")))["colors"].as_object().cloned()? };
    let key = if name == "style" { format!("style:{style_id}") } else { name.clone() };
    let overrides = theme["overrides"][&key].as_object().cloned().unwrap_or_default();
    // (turned round for dark or light: shown as they are on screen, a white picked there is white.
    // The colours from before the turn were shown, and a white came out black (#570))
    if turned_round(theme, &style, &name) { return Some((key.clone(), flip(&base), turned(&base, &theme["adjust"][&key], &overrides))); }
    let raw = edited(&base, &theme["adjust"][&key], &overrides);
    Some((key, base, raw))
}

/// whether the colours being edited are shown turned round (dark or light): an edit's colour is
/// turned back before it's kept (#570)
pub fn editing_flipped(v: &Value) -> bool {
    let picked = picked_of(&v["theme"]);
    if picked == "wallpaper" { return false; }
    let name = if !picked.is_empty() { picked.to_string() } else { match palette_mode(v) { Some((n, _)) => n, None => return false } };
    v["theme"]["paletteFlip"].as_str() == Some(name.as_str())
}
/// one colour turned round as the theme is (#aarrggbb or #rrggbb)
pub fn flip_one(hex: &str) -> String {
    C::parse(hex).map_or_else(|| hex.to_string(), |c| inverse(c).qt_string())
}

/// the shell's palette from the settings (Look + Theme + AppColours.shellPalette)
pub fn compute(v: &Value, dir: &Path) -> Made {
    let theme = &v["theme"];
    let list = styles(dir);
    let sid = theme["style"].as_str().unwrap_or("material");
    let style = schemed(list.iter().find(|s| s["id"].as_str() == Some(sid)).or_else(|| list.iter().find(|s| s["id"] == "material")).or(list.first()).cloned().unwrap_or(Value::Null), theme);
    let style_id = style["id"].as_str().unwrap_or("material").to_string();
    let picked = picked_of(theme);
    let name = if !picked.is_empty() { picked.to_string() } else if style["colors"].is_object() && style["matugen"].as_bool() != Some(true) { "style".into() } else { "wallpaper".into() };
    let file = if name != "style" && name != "wallpaper" { read_json(dir.join(format!("themes/{name}.json"))) } else { Value::Null };
    let base: Option<Map<String, Value>> = match name.as_str() { "style" => style["colors"].as_object().cloned(), "wallpaper" => None, _ => file["colors"].as_object().cloned() };
    let edit_key = if name == "style" { format!("style:{style_id}") } else { name.clone() };
    let overrides = theme["overrides"][&edit_key].as_object().cloned().unwrap_or_default();
    let adjust = Adjust::of(&theme["adjust"][&edit_key]);
    let raw: Option<Map<String, Value>> = base.as_ref().map(|b| edited(b, &theme["adjust"][&edit_key], &overrides));
    let lum_base = |m: &Map<String, Value>| C::of(m.get("base").unwrap_or(&Value::Null)).unwrap_or(C { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }).lum();
    let native_mode = raw.as_ref().map(|m| if lum_base(m) < 0.5 { "dark" } else { "light" }).unwrap_or("");
    let flipped = raw.is_some() && turned_round(theme, &style, &name);
    let colors: Option<Map<String, Value>> = raw.as_ref().map(|m| if flipped { turned(base.as_ref().unwrap_or(m), &theme["adjust"][&edit_key], &overrides) } else { m.clone() });
    let from_file = name != "style" && name != "wallpaper";
    // (the edits on the apps' own set too, where a theme has one: Twilight's apps kept their
    // colours whatever was changed under Other apps (#571))
    let file_apps = file["apps"].as_object().map(|m| { let mut m = tune(m, adjust); for (k, x) in &overrides { if m.contains_key(k) { m.insert(k.clone(), x.clone()); } } m });
    let app_colors = if from_file && !flipped { file_apps } else { None };
    let mode_setting = theme["mode"].as_str().unwrap_or("dark").to_string();
    let apps_mode = match &colors {
        None => mode_setting.clone(),
        Some(c) => {
            let fm = file["appsMode"].as_str().unwrap_or("");
            if from_file && !flipped && (fm == "dark" || fm == "light") { fm.to_string() } else if lum_base(c) < 0.5 { "dark".into() } else { "light".into() }
        }
    };
    let _ = native_mode;
    // Theme: the wallpaper's roles (next-palette.json) unless a palette is picked
    let roles = read_json(format!("{}/next-palette.json", state_dir()))["colors"].as_object().cloned().unwrap_or_default();
    // (your changes to the wallpaper's colours, laid over them again whatever the wallpaper)
    let roles = if colors.is_none() { let wm = mode_of(v); wall_edits(&roles, &theme["adjust"]["wallpaper"], &theme["overrides"][format!("wallpaper:{wm}")].as_object().cloned().unwrap_or_default(), wm) } else { roles };
    let pal = read_json(format!("{}/qs_matugen_colors.json", state_dir())).as_object().cloned().unwrap_or_default();
    let c = |n: &str, f: C| -> C { let src = colors.as_ref().unwrap_or(&pal); src.get(n).and_then(C::of).unwrap_or(f) };
    let m = |n: &str, f: C| -> C {
        if colors.is_some() { return f; }
        let Some(r) = roles.get(n) else { return f };
        let pick = if r[&mode_setting].is_object() { &r[&mode_setting] } else { &r["default"] };
        C::of(&pick["color"]).unwrap_or(f)
    };
    let hx = |s: &str| C::parse(s).unwrap();
    let base_c = c("base", hx("#111318"));
    let s0 = c("surface0", hx("#1d2026"));
    let s1 = c("surface1", hx("#272a31"));
    let s2 = c("surface2", hx("#32363e"));
    let oled = style["oled"].as_bool() == Some(true);
    let liquid = style["liquid"].as_bool() == Some(true);
    // (Accessibility → Reduce transparency: every panel solid; Liquid glass stays glass, frostier)
    let solid = theme["a11y"]["solid"].as_bool() == Some(true);
    let transparent = liquid || (theme["transparency"].as_bool() != Some(false) && !solid);
    let panel_opacity = if transparent { theme["panelOpacity"].as_f64().unwrap_or(1.0) } else { 1.0 };
    // (Frutiger and Aqua Aero's glass: as see-through as their small words stay readable over a black
    // wallpaper, 4.5:1. At 0.74 it went to 3:1, and the notifications were a murky grey there)
    let see = (if liquid { 0.08 } else if style["opaque"].as_bool() == Some(false) && !solid { 0.85 } else { 1.0 }) * panel_opacity;
    let named = colors.is_some();
    let card = (if oled { hx("#000000") } else { m("surface_container_low", base_c.mix(s0, 0.55)) }).alpha(see);
    let container = (if oled { hx("#0d0d0d") } else { m("surface_container", if named { c("mantle", s0) } else { s0 }) }).alpha(if liquid { 0.14 } else { 1.0 });
    let container_high = (if oled { hx("#171717") } else { m("surface_container_high", if named { s0 } else { s1 }) }).alpha(if liquid { 0.2 } else { 1.0 });
    let control = (if oled { hx("#242424") } else { m("surface_container_highest", if named { s1 } else { s2 }) }).alpha(if liquid { 0.28 } else { 1.0 });
    let frame = (if oled { hx("#000000") } else { m("surface", base_c.mix(s0, 0.35)) }).alpha(see);
    let dark = card.lum() < 0.5;
    let hairline = m("outline_variant", if dark { hx("#ffffff") } else { hx("#000000") }).alpha(if roles.contains_key("outline_variant") { 0.55 } else { 0.08 });
    let text = m("on_surface", c("text", hx("#e3e2e9")));
    let subtext = m("on_surface_variant", c("subtext0", hx("#a9aab4")));
    // (a few themes' small words are their editors' comment grey, 2:1 on the page: lifted until they
    // can be read. One you picked yourself stays)
    let subtext = if colors.is_some() && !overrides.contains_key("subtext0") { reads(subtext, base_c, SMALL) } else { subtext };
    let accent = m("primary", c("mauve", hx("#b6c4ff")));
    // (a style may name the ink on its accent itself: Frutiger Aero's dark ink on its glossy blue)
    // (turned round, the accent is another: the ink that reads best on it; and the two fills are made
    // from the turned colours, not the bright ones meant for the style's own words)
    let own = |k: &str| if flipped { None } else { C::of(&style[k]) };
    let on_accent = m("on_primary", own("onAccent").unwrap_or(if flipped { let dark = accent.mix(hx("#000000"), 0.85); if contrast(dark, accent) > contrast(hx("#ffffff"), accent) { dark } else { hx("#ffffff") } } else if accent.lum() > 0.5 { accent.mix(hx("#000000"), 0.78) } else { hx("#ffffff") }));
    // (a style may name these two itself: Frutiger Aero's are a full, glossy blue, not a pale mix)
    let accent_container = m("primary_container", own("accentContainer").unwrap_or(s1.mix(accent, 0.35)));
    let on_accent_container = m("on_primary_container", text);
    let selected = m("secondary_container", own("selected").unwrap_or(s1.mix(accent, 0.22)));
    let danger = m("error", c("red", hx("#ffb4ab")));
    let fills = json!({ "frame": frame.hex(), "card": card.hex(), "container": container.hex(), "containerHigh": container_high.hex(),
        "control": control.hex(), "selected": selected.hex(), "accentContainer": accent_container.hex(), "see": see,
        // (thin lines: the shell's quirk kept, white or black at 0.55 when a style's or a theme's colours are in use)
        "hairline": hairline.hex(), "hairlineAlpha": hairline.a });
    // AppColours: the roles
    let palette = if colors.is_none() && !roles.is_empty() {
        json!({ "colors": roles, "shell": fills })
    } else {
        let out: Vec<(&str, C)> = if let Some(p) = &app_colors { roles_from(p) } else {
            let teal = c("teal", C { r: -1.0, g: 0.0, b: 0.0, a: 1.0 });
            let stock = teal.r < 0.0 || teal.hex() == "#94e2d5";
            let catppuccin = picked.to_lowercase().contains("catppuccin");
            let tertiary = if stock && !catppuccin { accent.tint(C { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.45 } else { 0.25 } }) } else { teal };
            let crust = c("crust", hx("#000000"));
            vec![
                ("primary", accent), ("on_primary", on_accent), ("primary_container", accent_container), ("on_primary_container", on_accent_container),
                ("secondary", c("blue", accent)), ("on_secondary", crust), ("secondary_container", selected), ("on_secondary_container", text),
                ("tertiary", tertiary), ("on_tertiary", crust), ("tertiary_container", control), ("on_tertiary_container", text),
                ("error", danger), ("on_error", crust),
                ("background", c("base", card)), ("on_background", text), ("surface", c("base", card)), ("on_surface", text),
                ("surface_variant", c("surface1", control)), ("on_surface_variant", subtext),
                ("surface_container_lowest", c("crust", card)), ("surface_container_low", c("mantle", card)), ("surface_container", container),
                ("surface_container_high", container_high), ("surface_container_highest", control),
                ("outline", c("overlay0", subtext)), ("outline_variant", c("surface2", control)),
                ("inverse_surface", text), ("inverse_on_surface", c("base", card)), ("inverse_primary", accent_container),
                ("shadow", hx("#000000")), ("scrim", hx("#000000")), ("source_color", accent),
            ]
        };
        let mut cs = Map::new();
        for (k, col) in out { let x = json!({ "color": col.hex() }); cs.insert(k.into(), json!({ "default": x, "dark": x, "light": x })); }
        json!({ "mode": apps_mode, "colors": cs, "shell": fills })
    };
    // LoginSync's colours (the login screen)
    let opaque = frame.alpha(1.0);
    let login = vec![
        format!("primary={}", accent.hex()), format!("onPrimary={}", on_accent.hex()),
        format!("surface={}", opaque.hex()), format!("onSurface={}", text.hex()), format!("onSurfaceVariant={}", subtext.hex()),
        format!("container={}", container_high.over(opaque).hex()), format!("error={}", danger.hex()), format!("outline={}", hairline.over(opaque).hex()),
        format!("accent2={}", accent_container.over(opaque).hex()), format!("accent3={}", selected.over(opaque).hex()),
        format!("look={}", v["login"]["background"].as_str().unwrap_or("wallpaper")), format!("animated={}", !crate::settings::is_still(v) && v["login"]["animated"].as_bool() != Some(false) && !in_vm()),
    ];
    let login = login_layout(v, login);
    // (Theme.corner(400, 6): Alt+Tab's corners)
    let old_radius = read_json(format!("{}/.config/monolith/settings.json", home()))["theme"]["borderRadius"].as_f64().unwrap_or(12.0);
    let radius_setting = theme["radius"].as_f64().unwrap_or(old_radius);
    let square = style["square"].as_bool() == Some(true) || radius_setting <= 0.0;
    let radius = if square { 0.0 } else { (radius_setting * style["radiusScale"].as_f64().unwrap_or(1.0)).max(0.0) };
    let corner = if square { 0 } else { (radius + 6.0).min(200.0).max(0.0).round() as i64 };
    Made { accent: accent.hex(), danger: danger.hex(), corner, palette, apps_mode, login: { let mut l = login; l.insert(0, if dark { "dark".into() } else { "light".into() }); l } }
}

/// a colour theme picked (a file's or the style's own): its name and whether it's dark or light of
/// its own (Look.paletteName, Look.nativeMode); None with the wallpaper's colours
pub fn palette_mode(v: &Value) -> Option<(String, String)> {
    let dir = shell_dir()?;
    let theme = &v["theme"];
    let list = styles(&dir);
    let sid = theme["style"].as_str().unwrap_or("material");
    let style = schemed(list.iter().find(|s| s["id"].as_str() == Some(sid)).or_else(|| list.iter().find(|s| s["id"] == "material")).cloned().unwrap_or(Value::Null), theme);
    let picked = picked_of(theme);
    if picked == "wallpaper" { return None; }
    let name = if !picked.is_empty() { picked.to_string() } else if style["colors"].is_object() && style["matugen"].as_bool() != Some(true) { "style".into() } else { return None };
    // (nothing to turn round: it has colours for either mode)
    if name == "style" && style["light"].is_object() { return None; }
    let base = if name == "style" { style["colors"].clone() } else { read_json(dir.join(format!("themes/{name}.json")))["colors"].clone() };
    let lum = C::of(&base["base"]).map(|c| c.lum())?;
    Some((name, if lum < 0.5 { "dark".into() } else { "light".into() }))
}

/// AppColours.rolesFrom: a colour theme's own colours for the apps
fn roles_from(p: &Map<String, Value>) -> Vec<(&'static str, C)> {
    let q = |n: &str, f: C| p.get(n).and_then(C::of).unwrap_or(f);
    let hx = |s: &str| C::parse(s).unwrap();
    let base = q("base", hx("#f2f1f7"));
    let s0 = q("surface0", base);
    let s1 = q("surface1", s0);
    let text = q("text", hx("#1c1d30"));
    let accent = q("mauve", hx("#5558d4"));
    let on_accent = if accent.lum() > 0.5 { accent.mix(hx("#000000"), 0.78) } else { hx("#ffffff") };
    let crust = q("crust", hx("#000000"));
    vec![
        ("primary", accent), ("on_primary", on_accent), ("primary_container", s1.mix(accent, 0.35)), ("on_primary_container", text),
        ("secondary", q("blue", accent)), ("on_secondary", crust), ("secondary_container", s1.mix(accent, 0.22)), ("on_secondary_container", text),
        ("tertiary", q("teal", accent)), ("on_tertiary", crust), ("tertiary_container", s1), ("on_tertiary_container", text),
        ("error", q("red", hx("#ba1a1a"))), ("on_error", crust),
        ("background", base), ("on_background", text), ("surface", base), ("on_surface", text),
        ("surface_variant", s1), ("on_surface_variant", q("subtext0", text)),
        ("surface_container_lowest", q("crust", base)), ("surface_container_low", q("mantle", base)), ("surface_container", q("mantle", base)),
        ("surface_container_high", s0), ("surface_container_highest", s1),
        ("outline", q("overlay0", text)), ("outline_variant", q("surface2", s1)),
        ("inverse_surface", text), ("inverse_on_surface", base), ("inverse_primary", s1.mix(accent, 0.35)),
        ("shadow", hx("#000000")), ("scrim", hx("#000000")), ("source_color", accent),
    ]
}

/// the wallpaper's colours (matugen; a video's first frame), into next-palette.json
fn matugen(path: &str, mode: &str) -> bool { matugen_to(path, mode, &format!("{}/next-palette.json", state_dir())) }

/// the wallpaper's colours kept for each picture and dark or light (made once: matugen takes about
/// a second on a big picture, so switching dark and light, or back to a wallpaper, waited for it)
fn kept(path: &str, mode: &str) -> String {
    let m = std::fs::metadata(path).ok();
    let stamp = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    // ("grey": made again since a black-and-white picture's colours became grey too)
    let key = format!("{:x}", md5::compute(format!("{path}|{stamp}|{}|grey2", m.map_or(0, |m| m.len()))));
    format!("{}/matugen/{key}-{mode}.json", state_dir())
}
fn matugen_kept(path: &str, mode: &str) -> bool {
    let (k, out) = (kept(path, mode), format!("{}/next-palette.json", state_dir()));
    if std::fs::metadata(&k).is_ok_and(|m| m.len() > 0) {
        let tmp = format!("{out}.kept");
        if std::fs::copy(&k, &tmp).is_ok() && std::fs::rename(&tmp, &out).is_ok() { made_from(&k); return true; }
    }
    let ok = matugen(path, mode);
    if ok { let _ = std::fs::create_dir_all(format!("{}/matugen", state_dir())); let _ = std::fs::copy(&out, &k); made_from(&k); }
    ok
}
/// the colours in use made again in the other of dark and light, where they were made ahead (warm)
fn other_mode(mode: &str) {
    let from = std::fs::read_to_string(from_file()).unwrap_or_default();
    let Some(k) = sibling(from.trim(), mode) else { return };
    if !std::fs::metadata(&k).is_ok_and(|m| m.len() > 0) { return; }
    let out = format!("{}/next-palette.json", state_dir());
    let tmp = format!("{out}.kept");
    if std::fs::copy(&k, &tmp).is_ok() && std::fs::rename(&tmp, &out).is_ok() { made_from(&k); }
}
/// the kept file of the same picture in `mode`, when `from` is the other one's
fn sibling(from: &str, mode: &str) -> Option<String> {
    let (want, had) = if mode == "light" { ("light", "dark") } else { ("dark", "light") };
    Some(format!("{}-{want}.json", from.strip_suffix(&format!("-{had}.json"))?))
}
/// The colours of a profile being tried on (profshot.rs): the wallpaper's (`from`: the real state
/// folder, where the ones made before are kept, only read) and the shell's palette from them.
/// Nothing else follows: no app's colours, no login screen
pub fn rehearse(v: &Value, from: &Path) {
    if !crate::settings::rehearsing() { return; }
    let Some(dir) = shell_dir() else { return };
    let (path, mode) = (v["wallpaper"]["path"].as_str().unwrap_or(""), v["theme"]["mode"].as_str().unwrap_or("dark"));
    let _ = std::fs::create_dir_all(format!("{}/matugen", state_dir()));
    if !path.is_empty() {
        let k = kept(path, mode);
        if let Some(n) = Path::new(&k).file_name() { let _ = std::fs::copy(from.join("matugen").join(n), &k); }
        matugen_kept(path, mode);
    }
    let _ = std::fs::write(format!("{}/shell-palette.json", state_dir()), compute(v, &dir).palette.to_string());
}
/// which picture (and dark or light) next-palette.json was made from: at the start it's made again
/// when that isn't today's wallpaper (one changed while the shell was away, or restarting, kept the
/// last picture's colours until the next change)
fn from_file() -> String { format!("{}/next-palette.from", state_dir()) }
fn made_from(k: &str) { let _ = std::fs::write(from_file(), k); }
fn palette_is_from(path: &str, mode: &str) -> bool { std::fs::read_to_string(from_file()).is_ok_and(|s| s.trim() == kept(path, mode)) }
/// the other of dark and light made ahead, in the background, so a switch to it is at once
fn warm(path: String, mode: String) {
    std::thread::spawn(move || {
        let k = kept(&path, &mode);
        if std::fs::metadata(&k).is_ok_and(|m| m.len() > 0) { return; }
        let _ = std::fs::create_dir_all(format!("{}/matugen", state_dir()));
        let _ = matugen_to(&path, &mode, &k);
    });
}

/// the files played as videos (their colours: a picture from them)
pub fn is_video(path: &str) -> bool {
    let p = path.to_lowercase();
    crate::wall::is_scene(&p) || [".mp4", ".webm", ".mkv", ".mov", ".m4v", ".avi", ".ogv", ".wmv", ".flv"].iter().any(|e| p.ends_with(e))
}

/// the wallpaper's colours into `out` (matugen's JSON: colors.<role>.{dark,light,default}.color).
/// Never nothing: a video by a picture from it (one that shows it, not a black first frame); an
/// older matugen without --source-color-index asked without it; matugen 2's layout turned into
/// this one; and with no matugen at all (or it failing), colours made here from the picture's own,
/// dark and light both, so Dark or light works for everyone
fn matugen_to(path: &str, mode: &str, out: &str) -> bool {
    if let Some(d) = Path::new(out).parent() { let _ = std::fs::create_dir_all(d); }
    // (a video: its still if there's one, else a picture from it; anything else ffmpeg can read,
    // as a small PNG too, for the colours made here)
    let small = format!("{out}.frame.png");
    let mut src = path.to_string();
    if is_video(path) {
        let still = format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", home(), md5::compute(path.as_bytes()));
        // (only a still made since the video was: a new video under the old name got the old
        // one's colours (#575))
        let mt = |f: &str| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        if std::fs::metadata(&still).is_ok_and(|m| m.len() > 0) && mt(&still) >= mt(path) { src = still; }
        else if frame(path, &small, false) { src = small.clone(); }
    }
    let tmp = format!("{out}.tmp");
    // (a black-and-white picture: its colours grey too. Matugen's usual scheme gives every picture
    // a colour, a grey one a made-up green or blue; its monochrome one keeps it grey)
    let grey = {
        let png = if src.ends_with(".png") && src == small { Some(small.clone()) } else if frame(&src, &format!("{out}.grey.png"), true) { Some(format!("{out}.grey.png")) } else { None };
        let g = png.as_deref().and_then(|f| std::fs::read(f).ok()).and_then(|b| tiny_skia::Pixmap::decode_png(&b).ok()).is_some_and(|px| seed(px.data()).1 < 0.1);
        let _ = std::fs::remove_file(format!("{out}.grey.png"));
        g
    };
    let kind: &[&str] = if grey { &["-t", "scheme-monochrome"] } else { &[] };
    let try_matugen = |extra: &[&str]| -> Option<Value> {
        let o = Command::new("matugen").args(["image", &src, "--dry-run", "-j", "hex", "-m", mode]).args(kind).args(extra).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        if !o.status.success() { return None; }
        let v: Value = serde_json::from_slice(&o.stdout).ok()?;
        let v = newer_layout(v);
        let ok = v["colors"].as_object().is_some_and(|c| c.contains_key("primary") && c.contains_key("surface"));
        ok.then_some(v)
    };
    let made = try_matugen(&["--source-color-index", "0"]).or_else(|| try_matugen(&[])).or_else(|| {
        if src == path && !frame(path, &small, true) { return None; }
        let png = if src == path || src == small { small.clone() } else { src.clone() };
        let png = if png.ends_with(".png") { png } else if frame(&png, &small, true) { small.clone() } else { return None };
        let px = std::fs::read(&png).ok().and_then(|b| tiny_skia::Pixmap::decode_png(&b).ok())?;
        Some(own_palette(seed(px.data()), mode))
    });
    let Some(mut v) = made else { return false };
    // (matugen's monochrome scheme turns its containers over: the accent's light in dark mode and
    // dark in light, where the shell's text, made for a tint of the background, can't be read on
    // them (a picked card's title white on light grey); the secondary's, the right way round, there)
    if grey {
        if let Some(c) = v["colors"].as_object_mut() {
            for (to, from) in [("primary_container", "secondary_container"), ("on_primary_container", "on_secondary_container"), ("tertiary_container", "secondary_container"), ("on_tertiary_container", "on_secondary_container")] {
                if let Some(f) = c.get(from).cloned() { c.insert(to.to_string(), f); }
            }
        }
    }
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, out).is_ok()
}

/// a small picture (`out`, PNG) from a video or picture: for a video a frame that shows it
fn frame(src: &str, out: &str, small: bool) -> bool {
    let vf = if small { "select='not(mod(n\\,5))',scale=96:-2,thumbnail=6" } else { crate::wall::BEST_OF_FIRST };
    let vf = if is_video(src) { vf } else if small { "scale=96:-2" } else { "null" };
    Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-threads", "2", "-i", src, "-filter_threads", "2", "-vf", vf, "-frames:v", "1", out]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) && std::fs::metadata(out).is_ok_and(|m| m.len() > 0)
}

/// matugen 2's JSON (colors.dark.<role>, colors.light.<role>) as the newer one
fn newer_layout(mut v: Value) -> Value {
    let c = &v["colors"];
    if c["primary"].is_object() || !(c["dark"].is_object() && c["light"].is_object()) { return v; }
    let (d, l) = (c["dark"].clone(), c["light"].clone());
    let mut m = Map::new();
    for (k, dc) in d.as_object().cloned().unwrap_or_default() {
        let lc = l[&k].clone();
        m.insert(k, json!({"dark": {"color": dc}, "light": {"color": lc}, "default": {"color": dc}}));
    }
    v["colors"] = Value::Object(m);
    v
}

/// the picture's own colour (RGBA pixels): its most common hue among its coloured pixels, and how
/// coloured; a grey picture's is grey
pub fn seed(px: &[u8]) -> (f64, f64) {
    let mut bins = [0f64; 36];
    let mut sat = [0f64; 36];
    let mut all = 0f64;
    for p in px.chunks_exact(4) {
        let c = C { r: p[0] as f64 / 255.0, g: p[1] as f64 / 255.0, b: p[2] as f64 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        all += 1.0;
        if s < 0.12 || !(0.12..=0.9).contains(&l) { continue; }
        let w = s * (1.0 - (l - 0.5).abs() * 1.6);
        let b = ((h.max(0.0) * 36.0) as usize).min(35);
        bins[b] += w;
        sat[b] += s * w;
    }
    // (the best three bins together, so a hue between two bins isn't split)
    let score = |i: usize| bins[(i + 35) % 36] * 0.5 + bins[i] + bins[(i + 1) % 36] * 0.5;
    let best = (0..36).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0);
    let weight: f64 = bins.iter().sum();
    if all == 0.0 || weight / all < 0.02 { return (220.0, 0.04); }
    let (wsum, hsum) = [35, 0, 1].iter().map(|o| (best + o) % 36).fold((0.0, 0.0), |(w, h), i| {
        let mut hue = i as f64 * 10.0 + 5.0;
        if best == 0 && i == 35 { hue -= 360.0; } else if best == 35 && i == 0 { hue += 360.0; }
        (w + bins[i], h + bins[i] * hue)
    });
    let hue = if wsum > 0.0 { (hsum / wsum).rem_euclid(360.0) } else { best as f64 * 10.0 + 5.0 };
    let s = if bins[best] > 0.0 { sat[best] / bins[best] } else { 0.5 };
    (hue, s.clamp(0.3, 0.85))
}

/// colours made here, as matugen's roles (dark, light, and `mode` as the default): Material's
/// tones on the picture's hue
pub fn own_palette((hue, s): (f64, f64), mode: &str) -> Value {
    let col = |h: f64, s: f64, tone: f64| C::hsla(h.rem_euclid(360.0) / 360.0, s, tone / 100.0, 1.0).hex();
    let grey = s < 0.1;
    let (ps, ss, ts) = if grey { (0.06, 0.04, 0.06) } else { (s, (s * 0.35).max(0.12), s * 0.6) };
    let (ns, nvs) = if grey { (0.02, 0.03) } else { (0.08, 0.14) };
    let th = hue + 60.0;
    // (role, hue, saturation, tone dark, tone light)
    let roles: [(&str, f64, f64, f64, f64); 37] = [
        ("primary", hue, ps, 80.0, 40.0), ("on_primary", hue, ps, 20.0, 100.0), ("primary_container", hue, ps, 30.0, 90.0), ("on_primary_container", hue, ps, 90.0, 10.0),
        ("secondary", hue, ss, 80.0, 40.0), ("on_secondary", hue, ss, 20.0, 100.0), ("secondary_container", hue, ss, 30.0, 90.0), ("on_secondary_container", hue, ss, 90.0, 10.0),
        ("tertiary", th, ts, 80.0, 40.0), ("on_tertiary", th, ts, 20.0, 100.0), ("tertiary_container", th, ts, 30.0, 90.0), ("on_tertiary_container", th, ts, 90.0, 10.0),
        ("error", 4.0, 0.75, 80.0, 40.0), ("on_error", 4.0, 0.75, 20.0, 100.0), ("error_container", 4.0, 0.75, 30.0, 90.0), ("on_error_container", 4.0, 0.75, 90.0, 10.0),
        ("background", hue, ns, 6.0, 98.0), ("on_background", hue, ns, 90.0, 10.0), ("surface", hue, ns, 6.0, 98.0), ("surface_dim", hue, ns, 6.0, 87.0), ("surface_bright", hue, ns, 24.0, 98.0),
        ("surface_container_lowest", hue, ns, 4.0, 100.0), ("surface_container_low", hue, ns, 10.0, 96.0), ("surface_container", hue, ns, 12.0, 94.0),
        ("surface_container_high", hue, ns, 17.0, 92.0), ("surface_container_highest", hue, ns, 22.0, 90.0), ("on_surface", hue, ns, 90.0, 10.0),
        ("surface_variant", hue, nvs, 30.0, 90.0), ("on_surface_variant", hue, nvs, 80.0, 30.0), ("outline", hue, nvs, 60.0, 50.0), ("outline_variant", hue, nvs, 30.0, 80.0),
        ("inverse_surface", hue, ns, 90.0, 20.0), ("inverse_on_surface", hue, ns, 20.0, 95.0), ("inverse_primary", hue, ps, 40.0, 80.0),
        ("surface_tint", hue, ps, 80.0, 40.0), ("source_color", hue, ps, 50.0, 50.0), ("shadow", 0.0, 0.0, 0.0, 0.0),
    ];
    let mut m = Map::new();
    for (k, h, sat, d, l) in roles {
        let (dc, lc) = (col(h, sat, d), col(h, sat, l));
        let def = if mode == "light" { lc.clone() } else { dc.clone() };
        m.insert(k.into(), json!({"dark": {"color": dc}, "light": {"color": lc}, "default": {"color": def}}));
    }
    m.insert("scrim".into(), json!({"dark": {"color": "#000000"}, "light": {"color": "#000000"}, "default": {"color": "#000000"}}));
    json!({"colors": m, "mode": Value::Null, "is_dark_mode": mode != "light", "made_by": "monolith"})
}

/// Reapply asked: the next run sends everything to the apps again
static FORCE: AtomicBool = AtomicBool::new(false);
/// the login screen's pictures and words sent again on the next run (its folder just made by
/// `monolith login-theme`: nothing else changed, so it was never sent)
static LOGIN_AGAIN: AtomicBool = AtomicBool::new(false);
pub fn login_again() { LOGIN_AGAIN.store(true, Ordering::SeqCst); }
pub fn login_wanted() -> bool { LOGIN_AGAIN.load(Ordering::SeqCst) }

#[derive(Default)]
struct Last { wall: String, written: String, apps_mode: String, login: String, targets: String, first: bool }

/// the colours kept up to date (`request` when a setting changed; cheap when nothing did)
pub struct MakePal { busy: Arc<AtomicBool>, again: Arc<AtomicBool>, last: Arc<Mutex<Last>>, wake: Arc<Mutex<Option<calloop::ping::Ping>>> }

impl MakePal {
    pub fn new() -> MakePal { MakePal { busy: Arc::new(AtomicBool::new(false)), again: Arc::new(AtomicBool::new(false)), last: Arc::new(Mutex::new(Last { first: true, ..Default::default() })), wake: Arc::new(Mutex::new(None)) } }
    /// told the moment new colours are written (the shell takes them at once, not on its next look)
    pub fn set_wake(&self, p: calloop::ping::Ping) { *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(p); }

    /// dark or light told to the apps again on the next run (Apps follow dark or light switched on)
    /// (asked by a flag the worker reads: taking its lock here waited, the whole shell with it, for
    /// a wallpaper's colours being made (#573). And the colours sent to the apps again too, not only
    /// dark or light: a lost kitty colour file stayed lost (#572))
    pub fn reapply_apps(&self) { FORCE.store(true, Ordering::SeqCst); self.request(); }

    pub fn request(&self) {
        if self.busy.swap(true, Ordering::SeqCst) { self.again.store(true, Ordering::SeqCst); return; }
        let (busy, again, last, wake) = (self.busy.clone(), self.again.clone(), self.last.clone(), self.wake.clone());
        std::thread::spawn(move || loop {
            again.store(false, Ordering::SeqCst);
            let w = wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
            run(&last, w.as_ref());
            if again.load(Ordering::SeqCst) { continue; }
            busy.store(false, Ordering::SeqCst);
            // (asked just as it let go: on again, unless that ask started a run of its own)
            if !again.load(Ordering::SeqCst) || busy.swap(true, Ordering::SeqCst) { break; }
        });
    }
}

fn run(last: &Mutex<Last>, wake: Option<&calloop::ping::Ping>) {
    let Some(dir) = shell_dir() else { return };
    let v = read_json(format!("{}/.config/monolith/next.json", home()));
    if !v.is_object() { return; }
    let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
    if FORCE.swap(false, Ordering::SeqCst) { l.apps_mode.clear(); l.written.clear(); }
    if LOGIN_AGAIN.swap(false, Ordering::SeqCst) { l.login.clear(); }
    let path = v["wallpaper"]["path"].as_str().unwrap_or("").to_string();
    let mode = v["theme"]["mode"].as_str().unwrap_or("dark").to_string();
    // the wallpaper's colours: a new picture or dark/light (at the start, only if there are none)
    // (the picture's time and size in it too: a picture changed in place, the same name, made again)
    let key = if path.is_empty() { format!("|{mode}") } else { kept(&path, &mode) };
    let pal_file = format!("{}/next-palette.json", state_dir());
    // (the picture counted as done only once its colours were made: kept before, a picture that
    // couldn't be read for a moment left the old colours on, and it was never tried again (#574))
    if l.first {
        let empty = std::fs::metadata(&pal_file).map(|m| m.len() == 0).unwrap_or(true);
        // (or made by an older Monolith, before a grey picture's colours were grey: none kept under today's key)
        let stale = !path.is_empty() && (!std::fs::metadata(kept(&path, &mode)).is_ok_and(|m| m.len() > 0) || !palette_is_from(&path, &mode));
        if !((empty || stale) && !path.is_empty()) || matugen_kept(&path, &mode) { l.first = false; l.wall = key.clone(); } else { other_mode(&mode); }
    } else if key != l.wall && !path.is_empty() {
        // (a picture that isn't there: the last one's colours stay, but in the mode asked for.
        // They stayed light under a dark profile, and the menus came out half and half)
        if matugen_kept(&path, &mode) { l.wall = key.clone(); } else { other_mode(&mode); }
    }
    if !l.first && path.is_empty() && key != l.wall { other_mode(&mode); l.wall = key.clone(); }
    if !path.is_empty() { warm(path.clone(), if mode == "light" { "dark".into() } else { "light".into() }); }
    let made = compute(&v, &dir);
    let text = serde_json::to_string_pretty(&made.palette).unwrap_or_default() + "\n";
    let file = format!("{}/shell-palette.json", state_dir());
    let on_disk = read_json(&file);
    let targets: Vec<&str> = ["kitty", "gtk", "qt"].into_iter().filter(|t| v["apps"][*t].as_bool() == Some(true)).collect();
    // (Grey selections switched: written again too)
    let tkey = format!("{}{}", targets.join(","), if v["apps"]["greySelection"].as_bool() == Some(true) { " grey" } else { "" });
    let scripts = dir.join("scripts");
    // (written when it means something else: what's in the file now is compared, not its text)
    if on_disk != made.palette {
        let _ = std::fs::create_dir_all(state_dir());
        let tmp = format!("{file}.native-{}", std::process::id());
        if std::fs::write(&tmp, &text).is_ok() { let _ = std::fs::rename(&tmp, &file); }
        l.written.clear();
        if let Some(p) = wake { p.ping(); }
    }
    if l.written != text || l.targets != tkey {
        l.written = text.clone();
        l.targets = tkey;
        if !targets.is_empty() { let _ = Command::new("python3").arg(scripts.join("app_colours.py")).arg("apply").args(&targets).stdout(Stdio::null()).stderr(Stdio::null()).status(); }
        // (waited for on a thread: started and never asked after, it stayed as a dead process's entry)
        if let Ok(mut c) = Command::new("python3").arg(scripts.join("fastfetch.py")).arg("render").stdout(Stdio::null()).stderr(Stdio::null()).spawn() { std::thread::spawn(move || { let _ = c.wait(); }); }
    }
    crate::niriconf::sync(&v, &made.accent, &made.danger, made.corner, &scripts);
    // other apps dark or light with the shell (Appearance → Apps follow dark or light)
    let mode_key = format!("{}{}", made.apps_mode, if v["apps"]["greySelection"].as_bool() == Some(true) { " grey" } else { "" });
    if l.apps_mode != mode_key {
        l.apps_mode = mode_key;
        if v["theme"]["appsFollow"].as_bool() != Some(false) {
            let mut c = Command::new("python3");
            c.arg(scripts.join("app_colours.py")).arg("mode").arg(if made.apps_mode == "light" { "light" } else { "dark" });
            if v["apps"]["qt"].as_bool() == Some(true) { c.arg("--palette-qt"); }
            if v["apps"]["gtk"].as_bool() == Some(true) { c.arg("--own-gtk"); }
            if let Ok(mut c) = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn() { std::thread::spawn(move || { let _ = c.wait(); }); }
        }
    }
    // the login screen follows (LoginSync): the wallpaper's still, your picture, the font, the colours
    let still = if is_video(&path) {
        format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", home(), md5::compute(path.as_bytes()))
    } else { path.clone() };
    // (Login screen → Background → A picture of your own: that picture in the wallpaper's place)
    let own = v["login"]["picture"].as_str().unwrap_or("").to_string();
    let still = if v["login"]["background"].as_str() == Some("picture") && !own.is_empty() && std::path::Path::new(&own).is_file() { own } else { still };
    // (the picture the shell itself shows: avatar_path; none: the login screen drops its copy)
    let avatar = crate::avatar_path().unwrap_or_default();
    let font = v["theme"]["font"].as_str().filter(|s| !s.is_empty()).unwrap_or("Google Sans").to_string();
    // (the login screen's clock: 12-hour as the shell's is, Bar → Clock → 12-hour time)
    let h12 = format!("hour12={}", v["bar"]["clock"]["hour12"].as_bool() == Some(true));
    // (its words and date in your language: they were English whatever you picked (#53))
    let lang = crate::i18n::lang();
    let words: Vec<String> = std::iter::once(format!("lang={lang}")).chain([("t_wrong", "Wrong password"), ("t_caps", "Caps Lock is on"), ("t_password", "password"),
        ("t_sleep", "Sleep"), ("t_restart", "Restart"), ("t_off", "Power off"),
        ("t_enter", "press Enter"), ("t_learn", "Press Enter this once, it's done for you from then on"), ("t_again", "Wrong password. Press Enter yourself this time"), ("t_type", "Type your password this time"),
        // (the six full designs' own words)
        ("t_switch", "Click to switch"), ("t_last", "Last to log in"), ("t_same", "Your keys and your desktop are the same in all of them"), ("t_start0", "Start"),
        ("t_lay_bedrock", "Tiles and floats"), ("t_lay_niri", "One long strip"), ("t_lay_hyprland", "Splits and splits"), ("t_lay_sway", "Tabs and rows"), ("t_lay_mango", "A main one and a stack"),
        ("t_lay_driftwm", "An endless canvas"), ("t_lay_umbriel", "Scrolls or stacks"), ("t_lay_monolith", "The one you picked last"), ("t_lay_other", "Its own desktop"),
        ("t_board", "Board"), ("t_from", "From"), ("t_login", "Login"), ("t_to", "To"), ("t_passenger", "Passenger"), ("t_date", "Date"), ("t_leaves", "Leaves"), ("t_keys", "Keys"), ("t_passw", "Password"), ("t_seat", "Seat 1"),
        ("t_oneway_night", "One way, tonight"), ("t_oneway_day", "One way, today"), ("t_thetime", "the time"), ("t_aslong", "as long as your password"), ("t_enterkey", "Enter"), ("t_day", "Day"), ("t_desktop", "Desktop")].iter().map(|(k, w)| format!("{k}={}", crate::i18n::tr(w))))
        // (with a name put in: the theme's own mark for it is %1)
        .chain([("t_where", "Where to, {}?"), ("t_start", "Start {}")].iter().map(|(k, w)| format!("{k}={}", crate::i18n::tr(w).replace("{}", "%1")))).collect();
    // (the pictures' own times and sizes too: one replaced at the same path with the colours fixed
    // changed nothing here, and the login screen kept the old one (#576))
    let rev = |f: &str| std::fs::metadata(f).ok().map(|m| format!("{}:{}", m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis()), m.len())).unwrap_or_default();
    // (who gets in without a password: SDDM's rules say, the login screen can't read them itself)
    let nopass = format!("nopass={}", crate::prefs::login_nopass_users().join(" "));
    let ours = format!("ours={}", crate::pages::ours().join(" "));
    let login_key = format!("{nopass}|{ours}|{still}@{}|{avatar}@{}|{font}|{}|{h12}|{}", rev(&still), rev(&avatar), made.login.join("|"), words.join("|"));
    if l.login != login_key {
        l.login = login_key;
        let mut args = vec![still, avatar, font];
        args.extend(made.login.iter().cloned());
        args.push(h12);
        args.push(nopass);
        args.push(ours);
        args.extend(words);
        if let Ok(mut c) = Command::new("python3").arg(scripts.join("login_sync.py")).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn() { std::thread::spawn(move || { let _ = c.wait(); }); }
    }
}

    /// Dark Aero: true black in dark mode, its charcoal in light, never turned round to white
    #[test]
    fn dark_aero_has_a_set_for_each_mode() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell");
        for flip in ["", "style"] {
            let base = |mode: &str| compute(&json!({"theme": {"style": "darkaero", "mode": mode, "palette": "", "paletteFlip": flip}}), &dir).palette["colors"]["background"]["default"]["color"].as_str().unwrap().to_string();
            assert_eq!((base("dark").as_str(), base("light").as_str()), ("#000000", "#0c0e10"), "{flip}");
        }
    }

#[cfg(test)]
mod own_colours {
    use super::*;
    fn obj(v: Value) -> Map<String, Value> { v.as_object().cloned().unwrap() }
    /// matugen's layout: role → {dark, light, default} → color
    fn roles(primary: (&str, &str), surface: (&str, &str)) -> Map<String, Value> {
        let r = |(d, l): (&str, &str)| json!({ "dark": { "color": d }, "light": { "color": l }, "default": { "color": d } });
        obj(json!({ "primary": r(primary), "surface": r(surface) }))
    }
    #[test]
    fn the_other_mode_of_the_same_picture() {
        assert_eq!(super::sibling("/s/matugen/ab12-light.json", "dark").as_deref(), Some("/s/matugen/ab12-dark.json"));
        assert_eq!(super::sibling("/s/matugen/ab12-dark.json", "light").as_deref(), Some("/s/matugen/ab12-light.json"));
        // (already in that mode, or never made: nothing to do)
        assert_eq!(super::sibling("/s/matugen/ab12-dark.json", "dark"), None);
        assert_eq!(super::sibling("", "dark"), None);
    }

    #[test]
    fn a_theme_edited_keeps_its_own_colours_where_none_was_changed() {
        let nord = obj(json!({ "base": "#2e3440", "text": "#d8dee9", "mauve": "#b48ead" }));
        // (nothing changed: as it comes)
        assert_eq!(edited(&nord, &Value::Null, &Map::new()), nord);
        // (one colour set: that one, the rest as they were)
        let m = edited(&nord, &Value::Null, &obj(json!({ "mauve": "#ff0000" })));
        assert_eq!(m["mauve"], "#ff0000");
        assert_eq!(m["base"], "#2e3440");
        // (the whole theme turned: every colour moves, but the one set stays as set)
        let m = edited(&nord, &json!({ "hue": 90 }), &obj(json!({ "mauve": "#ff0000" })));
        assert_eq!(m["mauve"], "#ff0000");
        assert_ne!(m["base"], "#2e3440");
        assert_eq!(m["base"].as_str().unwrap().len(), 7);
    }
    #[test]
    fn the_wallpapers_colours_take_your_changes_again_for_each_new_wallpaper() {
        let ovr = obj(json!({ "primary": "#123456" }));
        let adj = json!({ "brightness": 40 });
        for (a, b) in [(("#aabbcc", "#334455"), ("#101418", "#f8f8fc")), (("#ffb4a8", "#904a40"), ("#1a1110", "#fff8f6"))] {
            let made = roles(a, b);
            let out = wall_edits(&made, &adj, &ovr, "dark");
            // (the colour picked: the same whatever the wallpaper, for dark and as the default)
            assert_eq!(out["primary"]["dark"]["color"], "#123456");
            assert_eq!(out["primary"]["default"]["color"], "#123456");
            // (light keeps its own, turned as the rest)
            assert_ne!(out["primary"]["light"]["color"], "#123456");
            // (the rest: this wallpaper's own, brighter)
            let lum = |x: &Value| C::of(x).unwrap().lum();
            assert!(lum(&out["surface"]["dark"]["color"]) > lum(&made["surface"]["dark"]["color"]));
            assert_eq!(wall_flat(&out, "dark")["primary"], "#123456");
            assert_eq!(wall_flat(&out, "dark")["surface"], out["surface"]["dark"]["color"]);
        }
        // (no changes: exactly as matugen made them)
        let made = roles(("#aabbcc", "#334455"), ("#101418", "#f8f8fc"));
        assert_eq!(wall_edits(&made, &Value::Null, &Map::new(), "dark"), made);
        // (a picked colour that isn't one: left out)
        assert_eq!(wall_edits(&made, &Value::Null, &obj(json!({ "primary": "#zz" })), "dark"), made);
        // (light: the light colours as the flat set, a light pick there)
        let out = wall_edits(&made, &Value::Null, &obj(json!({ "surface": "#ffffff" })), "light");
        assert_eq!(wall_flat(&out, "light")["surface"], "#ffffff");
        assert_eq!(wall_flat(&out, "light")["primary"], "#334455");
        assert_eq!(out["surface"]["dark"]["color"], "#101418");
    }
    #[test]
    fn the_wallpapers_adjustments_are_one_for_dark_and_light() {
        assert_eq!(adjust_key("wallpaper:dark"), "wallpaper");
        assert_eq!(adjust_key("wallpaper:light"), "wallpaper");
        assert_eq!(adjust_key("Nord"), "Nord");
        assert_eq!(adjust_key("style:terminal"), "style:terminal");
        assert_eq!(picked_of(&json!({ "palette": "Matugen" })), "wallpaper");
        assert_eq!(picked_of(&json!({ "palette": "Nord" })), "Nord");
    }
    #[test]
    fn a_see_through_colour_keeps_its_place_when_the_theme_is_adjusted() {
        // (brighter: still see-through red, the see-through first as it's read)
        let t = tune_colour("#80ff0000", Adjust { light: 50.0, ..Default::default() });
        assert_eq!(t, "#80ff4d4d");
        let c = C::parse(&t).unwrap();
        assert!((c.a - 128.0 / 255.0).abs() < 0.001 && c.r > 0.99 && c.g < 0.31 && c.b < 0.31);
        assert_eq!(tune_colour("#ff0000", Adjust { light: 50.0, ..Default::default() }), "#ff4d4d");
    }
    /// every colour theme and style, as it is and turned round: its words and accents read on its page
    /// and its cards; a pale page's dark twin is near black, not olive or pink
    #[test]
    fn every_theme_reads_in_dark_and_light() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell");
        let mut all: Vec<(String, Map<String, Value>)> = Vec::new();
        for f in std::fs::read_dir(dir.join("themes")).unwrap().flatten() { if let Some(c) = read_json(f.path())["colors"].as_object() { all.push((f.file_name().to_string_lossy().into(), c.clone())); } }
        for s in styles(&dir) {
            if let Some(c) = s["colors"].as_object() { all.push((s["id"].to_string(), c.clone())); }
            for k in s["schemes"].as_array().into_iter().flatten() { if let Some(c) = k["colors"].as_object() { all.push((format!("{}:{}", s["id"], k["id"]), c.clone())); } }
        }
        assert!(all.len() > 130, "{}", all.len());
        let mut bad = Vec::new();
        for (name, c) in &all { for turn in [false, true] {
            let m = if turn { flip(c) } else { c.clone() };
            let g = |k: &str| C::of(&m[k]).unwrap();
            let l = g("base").lum();
            if turn && !(l < 0.2 || l > 0.82) { bad.push(format!("{name} turned: page {l:.2}")); }
            if turn && (l < 0.5) == (C::of(&c["base"]).unwrap().lum() < 0.5) { bad.push(format!("{name}: not turned")); }
            for (k, on, min) in [("text", "base", 4.5), ("text", "surface1", 4.0), ("subtext0", "base", SMALL), ("mauve", "base", if turn { 2.9 } else { 1.5 })] {
                if m.get(k).is_none() { continue; }
                // (as compute lifts them)
                let r = contrast(if k == "subtext0" { reads(g(k), g(on), SMALL) } else { g(k) }, g(on));
                if r < min { bad.push(format!("{name}{}: {k} on {on} {r:.1}", if turn { " turned" } else { "" })); }
            }
        } }
        assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
    }
    #[test]
    fn a_colour_you_pick_shows_as_picked_turned_round() {
        let base = json!({"base": "#1e1e2e", "text": "#cdd6f4"}).as_object().unwrap().clone();
        for pick in ["#ffffff", "#ff0000", "#123456", "#80ffeedd"] {
            let m = turned(&base, &Value::Null, &[("base".to_string(), Value::String(flip_one(pick)))].into_iter().collect());
            let (a, b) = (C::of(&m["base"]).unwrap(), C::parse(pick).unwrap());
            assert!((a.r - b.r).abs() < 0.02 && (a.g - b.g).abs() < 0.02 && (a.b - b.b).abs() < 0.02, "{pick}: {}", m["base"]);
        }
    }
    #[test]
    fn letters_that_are_no_digits_are_no_colour() {
        // (three bytes, one letter: cut by bytes it stopped the shell)
        for t in ["#\u{20ac}", "#a\u{e9}", "#\u{e9}\u{e9}\u{e9}", "#a\u{e9}\u{e9}\u{e9}1", "#xyz", ""] { assert_eq!(C::parse(t), None, "{t}"); }
        assert_eq!(C::parse("#abc"), C::parse("#aabbcc"));
        assert_eq!(flip_one("#\u{20ac}"), "#\u{20ac}");
    }
    #[test]
    fn seed_and_palette() {
        // (an orange picture: its hue near 30 degrees; light and dark both made, the default the mode's)
        let px: Vec<u8> = (0..400).flat_map(|i| if i % 4 == 0 { [20u8, 20, 20, 255] } else { [230u8, 120, 30, 255] }).collect();
        let (h, s) = seed(&px);
        assert!((20.0..40.0).contains(&h), "hue {h}");
        assert!(s > 0.5);
        let v = own_palette((h, s), "light");
        let c = &v["colors"];
        let lum = |x: &Value| C::of(x).unwrap().lum();
        assert!(lum(&c["surface"]["light"]["color"]) > 0.9 && lum(&c["surface"]["dark"]["color"]) < 0.1);
        assert_eq!(c["surface"]["default"], c["surface"]["light"]);
        assert!(lum(&c["on_surface"]["light"]["color"]) < 0.2);
        // (a grey picture: greys)
        let (_, gs) = seed(&[128u8, 128, 128, 255].repeat(100));
        assert!(gs < 0.1);
        // (matugen 2's layout read as the newer one)
        let old = json!({"colors": {"dark": {"primary": "#ffaa00", "surface": "#101010"}, "light": {"primary": "#aa5500", "surface": "#fafafa"}}});
        let n = newer_layout(old);
        assert_eq!(n["colors"]["primary"]["light"]["color"], "#aa5500");
        assert_eq!(n["colors"]["surface"]["dark"]["color"], "#101010");
    }
}

/// the login screen's layout (Settings → Lock & login → Login screen) added to what login_sync.py
/// is told, and the colour of its buttons when one of your own is picked
pub fn login_layout(v: &Value, mut login: Vec<String>) -> Vec<String> {
    let w = |k: &str, d: &str| v["login"][k].as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string();
    let b = |k: &str| v["login"][k].as_bool() != Some(false);
    login.extend([
        format!("blur={}", w("blur", "strong")), format!("layout={}", w("layout", "center")), format!("design={}", w("design", "plain")), format!("version={}", crate::pages::version()), format!("clock={}", w("clock", "big")), format!("shape={}", w("shape", "pill")),
        format!("date={}", b("date")), format!("showface={}", b("face")), format!("power={}", b("power")), format!("session={}", b("session")), format!("sessionname={}", b("sessionName")),
        format!("dim={}", v["login"]["dim"].as_f64().unwrap_or(50.0).clamp(0.0, 100.0).round() as i64),
    ]);
    login.push(format!("autoenter={}", v["login"]["autoenter"].as_bool() == Some(true)));
    // (more of its look and its ways: each a word or a number the theme knows)
    let n = |k: &str, d: f64, lo: f64, hi: f64| v["login"][k].as_f64().unwrap_or(d).clamp(lo, hi).round() as i64;
    login.extend([
        format!("size={}", n("size", 100.0, 60.0, 140.0)), format!("vignette={}", n("vignette", 0.0, 0.0, 100.0)), format!("grain={}", n("grain", 0.0, 0.0, 100.0)), format!("rest={}", n("rest", 0.0, 0.0, 3600.0)),
        format!("datestyle={}", w("dateStyle", "long")), format!("dots={}", w("dots", "dots")), format!("name={}", w("name", "full")), format!("tint={}", w("tint", "theme")), format!("powerplace={}", w("powerPlace", "right")), format!("dunes={}", w("dunes", "clock")),
        format!("powersleep={}", b("powerSleep")), format!("powerrestart={}", b("powerRestart")), format!("poweroff={}", b("powerOff")), format!("intro={}", b("intro")),
    ]);
    // (a font of its own: its name, as fonts are named)
    let f: String = v["login"]["font"].as_str().unwrap_or("").trim().chars().filter(|c| c.is_alphanumeric() || " _.-".contains(*c)).take(60).collect();
    if !f.is_empty() { login.push(format!("ownfont={f}")); }
    // (a full design's own parts: each on unless switched off)
    for (name, _) in crate::loginart::PARTS { login.push(format!("part{name}={}", v["login"]["part"][*name].as_bool() != Some(false))); }
    // (a line of your own: one line, not too long for the screen)
    let g: String = v["login"]["greeting"].as_str().unwrap_or("").replace(['\n', '\r'], " ").trim().chars().take(80).collect();
    if !g.is_empty() { login.push(format!("greeting={g}")); }
    // (its own accent: the arrow, the caret, the ring round the box; the arrow's ink black or white, whichever reads)
    let a = v["login"]["accent"].as_str().unwrap_or("").trim().to_string();
    let a = if a.starts_with('#') { a } else { format!("#{a}") };
    if a.len() == 7 && a[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        let ch = |i: usize| u8::from_str_radix(&a[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        let lum = 0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5);
        for l in login.iter_mut() {
            if l.starts_with("primary=") { *l = format!("primary={}", a.to_lowercase()); }
            if l.starts_with("onPrimary=") { *l = format!("onPrimary={}", if lum > 0.5 { "#111111" } else { "#ffffff" }); }
        }
    }
    login
}

/// running in a virtual machine (its firmware says so, or the CPU's hypervisor flag). The login
/// screen stays still there: its moving background redraws the whole screen all the time, and a
/// VM's 3D display (GNOME Boxes, virgl) went away mid-login again and again with it (#38, #47)
pub fn in_vm() -> bool {
    static VM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VM.get_or_init(|| {
        let dmi = ["sys_vendor", "product_name", "board_vendor"].iter()
            .map(|f| std::fs::read_to_string(format!("/sys/class/dmi/id/{f}")).unwrap_or_default()).collect::<Vec<_>>().join(" ");
        ["QEMU", "KVM", "VirtualBox", "innotek", "VMware", "Parallels", "Bochs", "Standard PC", "Microsoft Corporation Virtual", "Xen", "BHYVE"].iter().any(|w| dmi.contains(w))
            || std::fs::read_to_string("/proc/cpuinfo").is_ok_and(|c| c.lines().any(|l| l.starts_with("flags") && l.split_whitespace().any(|f| f == "hypervisor")))
    })
}
