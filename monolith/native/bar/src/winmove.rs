//! Settings → Animations → Windows & panels: how windows and panels (layer surfaces: a launcher like
//! rofi, mako's notifications) come, go and move, on Bedrock and on Hyprland. Each kind has a
//! style, one of the named curves (curves.rs) or one of your own, and a length; one left at "Its
//! own" is as the desktop (or your own config) has it, and nothing is written for it.
//!
//! Kept in Monolith's settings (`animations.moves.<kind>.<part>`), so they're the same on both.
//! Bedrock reads them from its animations.toml (prefs::bedrock_anims_save puts the lines here in),
//! Hyprland from ~/.config/hypr/monolith/moves.lua or .conf (scripts/hypr_moves.py).

use serde_json::{json, Value};

use crate::curves::{self, Shape};
use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Window, Panel, Plain, Workspace, Turn }

pub struct Group {
    pub id: &'static str,
    title: &'static str,
    what: &'static str,
    kind: Kind,
    /// what it is once it's yours and nothing else is said: its curve, ms, and the size it grows from (%)
    curve: &'static str,
    ms: f64,
    from: f64,
    /// Hyprland's name for it
    leaf: &'static str,
    /// Bedrock's ("": it has none of it)
    bed: &'static str,
}

const fn g(id: &'static str, title: &'static str, what: &'static str, kind: Kind, curve: &'static str, ms: f64, from: f64, leaf: &'static str, bed: &'static str) -> Group { Group { id, title, what, kind, curve, ms, from, leaf, bed } }

pub const GROUPS: &[Group] = &[
    g("open", "Window opening", "A new window appearing", Kind::Window, "glide", 380.0, 85.0, "windowsIn", "open"),
    g("close", "Window closing", "A window going away", Kind::Window, "smooth-out", 220.0, 90.0, "windowsOut", "close"),
    g("move", "Windows moving", "Windows going to their new places, and changing size", Kind::Plain, "glide", 400.0, 0.0, "windowsMove", "move"),
    g("layerIn", "Panel opening", "Launchers, notifications and bars of other programs", Kind::Panel, "glide", 260.0, 94.0, "layersIn", "layer_open"),
    g("layerOut", "Panel closing", "The same ones going away", Kind::Panel, "gentle-out", 160.0, 96.0, "layersOut", "layer_close"),
    g("border", "Border colour", "The border changing colour as you go from window to window", Kind::Plain, "breeze-out", 300.0, 0.0, "border", "border"),
    g("fade", "Fading", "How windows and panels fade as they come and go", Kind::Plain, "gentle-out", 250.0, 0.0, "fade", ""),
    g("special", "Special workspace", "The scratchpad coming over your windows", Kind::Workspace, "glide", 350.0, 0.0, "specialWorkspace", ""),
    g("turn", "Turning border", "A two-colour border going round the window", Kind::Turn, "steady", 3000.0, 0.0, "borderangle", ""),
    g("zoom", "Zoom", "The screen's zoom following the pointer", Kind::Plain, "glide", 400.0, 0.0, "zoomFactor", ""),
    g("screen", "A new screen", "A monitor you plug in coming up", Kind::Plain, "glide", 500.0, 0.0, "monitorAdded", ""),
];

pub fn group(id: &str) -> Option<&'static Group> { GROUPS.iter().find(|x| x.id == id) }

/// this desktop has them
pub fn here() -> bool { crate::hypr::here() || crate::umbriel::bedrock() }
fn has(g: &Group) -> bool { crate::hypr::here() || !g.bed.is_empty() }

/// "animations.moves.open.curve" → ("open", "curve")
pub fn split(key: &str) -> Option<(&str, &str)> { key.strip_prefix("animations.moves.")?.split_once('.') }

const WIN: &[(Lit, &str)] = &[(Lit::S(""), "Its own"), (Lit::S("popin"), "Grow"), (Lit::S("slide"), "Slide"), (Lit::S("gnomed"), "Unroll"), (Lit::S("fade"), "Fade"), (Lit::S("off"), "Off")];
const PANEL_H: &[(Lit, &str)] = &[(Lit::S(""), "Its own"), (Lit::S("popin"), "Grow"), (Lit::S("slide"), "Slide"), (Lit::S("fade"), "Fade"), (Lit::S("off"), "Off")];
const PLAIN: &[(Lit, &str)] = &[(Lit::S(""), "Its own"), (Lit::S("on"), "Yours"), (Lit::S("off"), "Off")];
const SPACE: &[(Lit, &str)] = &[(Lit::S(""), "Its own"), (Lit::S("slidevert"), "Slide up and down"), (Lit::S("slide"), "Slide sideways"), (Lit::S("fade"), "Fade"), (Lit::S("off"), "Off")];
const TURN: &[(Lit, &str)] = &[(Lit::S(""), "Its own"), (Lit::S("once"), "Once"), (Lit::S("loop"), "Keeps turning"), (Lit::S("off"), "Off")];
const SIDES: &[(Lit, &str)] = &[(Lit::S(""), "The nearest edge"), (Lit::S("top"), "Top"), (Lit::S("bottom"), "Bottom"), (Lit::S("left"), "Left"), (Lit::S("right"), "Right")];

/// what a style can be, for the rules of a shared theme (community_rules.rs)
pub const STYLES: &[&str] = &["", "popin", "slide", "gnomed", "fade", "off", "on", "slidevert", "once", "loop"];

fn curve_opts() -> &'static [(Lit, &'static str)] {
    static O: std::sync::OnceLock<Vec<(Lit, &'static str)>> = std::sync::OnceLock::new();
    O.get_or_init(|| curves::CURVES.iter().map(|c| (Lit::S(c.id), c.name)).chain([(Lit::S("own"), "Your own curve")]).collect())
}

/// the ready-made sets: a name, and each kind's (style, size or side, curve, ms)
type Set = (&'static str, &'static str, &'static [(&'static str, &'static str, &'static str, &'static str, f64)]);
pub const SETS: &[Set] = &[
    ("monolith", "Monolith", &[("open", "popin", "88", "rocket-out", 300.0), ("close", "popin", "92", "gentle-out", 180.0), ("move", "on", "", "glide", 360.0), ("layerIn", "popin", "94", "glide", 260.0), ("layerOut", "popin", "96", "gentle-out", 160.0), ("border", "on", "", "breeze-out", 260.0)]),
    ("dusk", "Dusk", &[("open", "popin", "80", "fluid", 620.0), ("close", "popin", "86", "smooth-out", 340.0), ("move", "on", "", "fluid", 620.0), ("layerIn", "slide", "", "arrive", 520.0), ("layerOut", "slide", "", "depart", 300.0), ("border", "on", "", "breeze", 620.0)]),
    ("snappy", "Snappy", &[("open", "popin", "94", "rocket-out", 150.0), ("close", "popin", "96", "gentle-out", 90.0), ("move", "on", "", "rocket-out", 200.0), ("layerIn", "popin", "97", "rocket-out", 120.0), ("layerOut", "fade", "", "gentle-out", 80.0), ("border", "on", "", "breeze-out", 120.0)]),
    ("smooth", "Smooth", &[("open", "popin", "85", "glide", 480.0), ("close", "popin", "90", "smooth-out", 280.0), ("move", "on", "", "glide", 520.0), ("layerIn", "popin", "92", "glide", 360.0), ("layerOut", "popin", "95", "smooth-out", 220.0), ("border", "on", "", "breeze", 400.0)]),
    ("bouncy", "Bouncy", &[("open", "popin", "70", "rubber", 380.0), ("close", "popin", "80", "slingshot-in", 240.0), ("move", "on", "", "easy-spring", 420.0), ("layerIn", "popin", "80", "rubber", 320.0), ("layerOut", "popin", "90", "gentle-out", 160.0), ("border", "on", "", "breeze-out", 260.0)]),
    ("sliding", "Sliding", &[("open", "slide", "", "arrive", 420.0), ("close", "slide", "", "depart", 260.0), ("move", "on", "", "arrive", 420.0), ("layerIn", "slide", "", "glide", 340.0), ("layerOut", "slide", "", "smooth-in", 200.0), ("border", "on", "", "breeze-out", 260.0)]),
    ("unrolling", "Unrolling", &[("open", "gnomed", "", "swell", 360.0), ("close", "gnomed", "", "swell", 260.0), ("move", "on", "", "swell", 380.0), ("layerIn", "slide", "", "swell", 300.0), ("layerOut", "fade", "", "gentle-out", 160.0), ("border", "on", "", "breeze-out", 260.0)]),
    ("hyprland", "Hyprland's", &[("open", "popin", "87", "easy-spring", 650.0), ("close", "popin", "87", "steady", 150.0), ("move", "on", "", "easy-spring", 650.0), ("layerIn", "fade", "", "glide", 400.0), ("layerOut", "fade", "", "steady", 150.0), ("border", "on", "", "glide", 540.0)]),
];

/// the set as it is now: one's name, "own" when nothing is set, "" when it's changed by hand
pub fn set_now(v: &Value) -> &'static str {
    let now = kinds(v);
    if GROUPS.iter().all(|g| style_of(&now, g).is_empty()) { return "own"; }
    SETS.iter().find(|s| GROUPS.iter().filter(|g| !g.bed.is_empty()).all(|g| match s.2.iter().find(|x| x.0 == g.id) {
        None => style_of(&now, g).is_empty(),
        Some(x) => {
            let m = &now[g.id];
            let part = match x.1 { "popin" => number(&m["from"], g.from) == x.2.parse::<f64>().unwrap_or(g.from), "slide" => m["side"].as_str().unwrap_or("") == x.2, _ => true };
            style_of(&now, g) == x.1 && part && m["curve"].as_str().unwrap_or(g.curve) == x.3 && number(&m["ms"], g.ms) == x.4
        }
    })).map_or("", |s| s.0)
}

/// a ready-made set put on ("own": each one the desktop's again). Hyprland's extra ones stay as they are
pub fn set(name: &str) {
    let mut now = kinds(&crate::prefs::load_raw());
    let Some(o) = now.as_object_mut() else { return };
    if name == "own" { crate::settings::unset("animations.moves"); return; }
    let Some(s) = SETS.iter().find(|s| s.0 == name) else { return };
    for (id, style, part, curve, ms) in s.2 {
        let mut m = json!({ "style": style, "curve": curve, "ms": ms });
        match *style { "popin" => m["from"] = json!(part.parse::<f64>().unwrap_or(90.0)), "slide" if !part.is_empty() => m["side"] = json!(part), _ => {} }
        o.insert(id.to_string(), m);
    }
    crate::settings::write("animations.moves", now);
}

fn kinds(v: &Value) -> Value { let m = &v["animations"]["moves"]; if m.is_object() { m.clone() } else { json!({}) } }
fn number(v: &Value, d: f64) -> f64 { v.as_f64().filter(|n| n.is_finite()).unwrap_or(d) }
fn style_of<'a>(m: &'a Value, g: &Group) -> &'a str { m[g.id]["style"].as_str().unwrap_or("") }

/// one kind as it will move
#[derive(Clone, Debug, PartialEq)]
pub struct Way { pub style: String, pub from: f64, pub side: String, pub shape: Shape, pub curve: String, pub ms: f64, pub off: bool }

/// what's set for a kind (None: its own)
pub fn way(v: &Value, g: &Group) -> Option<Way> {
    let all = &v["animations"]["moves"];
    let m = &all[g.id];
    let style = m["style"].as_str().filter(|s| !s.is_empty() && STYLES.contains(s))?;
    let curve = m["curve"].as_str().filter(|c| *c == "own" || curves::find(c).is_some()).unwrap_or(g.curve);
    let shape = if curve == "own" { m["own"].as_str().and_then(curves::typed) } else { curves::find(curve).map(|c| c.shape) };
    Some(Way {
        style: style.into(), from: number(&m["from"], g.from).clamp(0.0, 100.0), side: m["side"].as_str().unwrap_or("").into(),
        shape: shape.or_else(|| curves::find(g.curve).map(|c| c.shape)).unwrap_or(Shape::Bezier(0.23, 1.0, 0.32, 1.0)),
        curve: curve.into(), ms: number(&m["ms"], g.ms).clamp(10.0, if g.kind == Kind::Turn { 30000.0 } else { 3000.0 }), off: style == "off",
    })
}

/// what the desktop does by itself (for the preview)
fn own_way(g: &Group) -> Way {
    let w = |style: &str, from: f64, curve: &str, ms: f64| Way { style: style.into(), from, side: String::new(), shape: curves::find(curve).map(|c| c.shape).unwrap_or(Shape::Spring(1.0)), curve: curve.into(), ms, off: false };
    if crate::hypr::here() {
        return match g.id { "open" => w("popin", 87.0, "easy-spring", 650.0), "close" => w("popin", 87.0, "steady", 150.0), "move" => w("on", 0.0, "easy-spring", 650.0), "layerIn" => w("fade", 0.0, "glide", 400.0), "layerOut" => w("fade", 0.0, "steady", 150.0), _ => w("on", 0.0, "glide", 540.0) };
    }
    match g.id { "open" => w("popin", 88.0, "landing", 400.0), "close" => w("popin", 92.0, "smooth-out", 240.0), "move" => w("on", 0.0, "landing", 400.0), "layerIn" => w("popin", 94.0, "glide", 260.0), "layerOut" => w("popin", 96.0, "gentle-out", 160.0), _ => Way { off: true, ..w("off", 0.0, "steady", 0.0) } }
}

// ── the rows ──

/// the lines under a card's first one, in order: (part, the left column?)
fn parts(v: &Value, g: &Group) -> Vec<&'static str> {
    let m = &v["animations"]["moves"][g.id];
    let style = m["style"].as_str().unwrap_or("");
    if style.is_empty() || style == "off" { return Vec::new(); }
    let mut l = vec!["ms", "curve"];
    match style { "popin" => l.push("from"), "slide" if matches!(g.kind, Kind::Window | Kind::Panel) => l.push("side"), _ => {} }
    if m["curve"].as_str() == Some("own") { l.push("own"); }
    l
}

pub fn rows(page: &str) -> Vec<&'static Row> {
    if page != "WindowAnims" || !here() { return Vec::new(); }
    let hypr = crate::hypr::here();
    let mut out = Vec::new();
    let sets: &'static [(Lit, &'static str)] = {
        static O: std::sync::OnceLock<Vec<(Lit, &'static str)>> = std::sync::OnceLock::new();
        O.get_or_init(|| std::iter::once((Lit::S("own"), "The desktop's own")).chain(SETS.iter().map(|s| (Lit::S(s.0), s.1))).collect())
    };
    out.push(intern_row(Row { page: "WindowAnims", key: "moves:set", def: Lit::S("own"), icon: "auto_awesome", title: "A set for all of them", desc: "", ctl: Ctl::Choice(sets), show: Show::Always }));
    for g in GROUPS.iter().filter(|g| has(g)) {
        let k = |part: &str| intern(&format!("animations.moves.{}.{part}", g.id));
        let row = |part: &str, def: Lit, title: &'static str, desc: &'static str, ctl: Ctl| intern_row(Row { page: "WindowAnims", key: k(part), def, icon: "", title, desc, ctl, show: Show::Always });
        let styles = match g.kind { Kind::Window => WIN, Kind::Panel => if hypr { PANEL_H } else { WIN }, Kind::Plain => PLAIN, Kind::Workspace => SPACE, Kind::Turn => TURN };
        out.push(row("style", Lit::S(""), g.title, g.what, Ctl::Choice(styles)));
        let far = if g.kind == Kind::Turn { 20000.0 } else { 1500.0 };
        out.push(row("ms", Lit::N(g.ms), "Length", "", Ctl::Number { from: 10.0, to: far, step: 10.0, scale: 1.0, unit: "ms", zero: "" }));
        out.push(row("curve", Lit::S(g.curve), "Curve", "", Ctl::Choice(curve_opts())));
        if matches!(g.kind, Kind::Window | Kind::Panel) {
            out.push(row("from", Lit::N(g.from), "Starts at", "", Ctl::Number { from: 0.0, to: 100.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }));
            out.push(row("side", Lit::S(""), "From", "", Ctl::Choice(SIDES)));
        }
        out.push(row("own", Lit::S(""), "Numbers", "", Ctl::Field { placeholder: "0.25, 0.1, 0.25, 1" }));
    }
    out
}

/// a row that only shows for how its card is set
pub fn keep(key: &str) -> bool {
    let Some((id, part)) = split(key) else { return true };
    let Some(g) = group(id) else { return true };
    part == "style" || parts(&crate::settings::current(), g).contains(&part)
}

/// where a card's controls go (pages::place)
pub fn place(key: &str, pw: f32) -> Option<crate::pages::Place> {
    let (id, part) = split(key)?;
    let list = parts(&crate::settings::current(), group(id)?);
    let lines = list.len().div_ceil(2) as f32;
    let one = |head, x, w, h, top, advance, card, label| crate::pages::Place { head, x, w, h, top, advance, card, label, dim: false, dy: 0.0 };
    if part == "style" {
        let card = if lines > 0.0 { 60.0 + 44.0 * lines + 4.0 } else { 64.0 };
        return Some(one(true, pw - 16.0 - 220.0, 220.0, 40.0, 12.0, if lines > 0.0 { 60.0 } else { 72.0 }, card, ""));
    }
    let i = list.iter().position(|x| *x == part)?;
    let col = (pw - 32.0 - 28.0) / 2.0;
    let right = i % 2 == 1;
    let last = i + 1 == list.len();
    let label = match part { "ms" => "Length", "curve" => "Curve", "from" => if matches!(id, "close" | "layerOut") { "Ends at" } else { "Starts at" }, "side" if matches!(id, "close" | "layerOut") => "Towards", "side" => "From", _ => "Numbers" };
    // (the next row: beside it, on the next line, or the next card with its gap)
    let advance = if last { 44.0 + 4.0 + 8.0 } else if right { 44.0 } else { 0.0 };
    Some(one(false, 16.0 + if right { col + 28.0 } else { 0.0 } + 72.0, col - 72.0, 36.0, 0.0, advance, 0.0, label))
}

// ── told to the desktop ──

/// Bedrock's lines in animations.toml for what's set here
pub fn bedrock_lines(v: &Value) -> String {
    let mut out = String::new();
    for g in GROUPS.iter().filter(|g| !g.bed.is_empty()) {
        let Some(w) = way(v, g) else { continue };
        let b = g.bed;
        if w.off { out.push_str(&format!("{b}_ms = 0\n")); continue; }
        out.push_str(&format!("{b}_ms = {}\n", w.ms.round() as i64));
        // (as numbers: a Bedrock from before the names reads them too)
        let name = curves::find(&w.curve).map_or("Your own curve", |c| c.name);
        out.push_str(&match w.shape { Shape::Bezier(a, b2, c, d) => format!("{b}_ease = \"bezier {a} {b2} {c} {d}\"  # {name}\n"), Shape::Spring(z) => format!("{b}_ease = \"spring {z}\"  # {name}\n") });
        if let Some(s) = words(&w, g, false) { out.push_str(&format!("{b}_style = \"{s}\"\n")); }
    }
    out
}

/// its style in Hyprland's words (Bedrock reads the same)
fn words(w: &Way, g: &Group, hypr: bool) -> Option<String> {
    Some(match (g.kind, w.style.as_str()) {
        (Kind::Plain, _) => return None,
        (_, "popin") => format!("popin {}%", w.from.round() as i64),
        (Kind::Window | Kind::Panel, "slide") => if ["top", "bottom", "left", "right"].contains(&w.side.as_str()) { format!("slide {}", w.side) } else { "slide".into() },
        // (Hyprland: windows always grow by a little unless told where from; whole, they only fade)
        (Kind::Window, "fade") if hypr => "popin 100%".into(),
        (Kind::Panel, "gnomed") if hypr => "popin 80%".into(),
        (_, s) => s.to_string(),
    })
}

/// Hyprland's, for scripts/hypr_moves.py: each leaf that's set
pub fn hypr_list(v: &Value) -> Value {
    Value::Array(GROUPS.iter().filter_map(|g| {
        let w = way(v, g)?;
        if w.off { return Some(json!({ "leaf": g.leaf, "on": false })); }
        let curve = match w.shape {
            Shape::Bezier(a, b, c, d) => json!({ "bezier": [a, b, c, d] }),
            // (as stiff as Bedrock's of the same length)
            Shape::Spring(z) => { let k = (10000.0 / w.ms).powi(2); json!({ "spring": [(k * 100.0).round() / 100.0, (2.0 * z * k.sqrt() * 100.0).round() / 100.0], "ratio": z }) }
        };
        let mut o = json!({ "leaf": g.leaf, "on": true, "speed": (w.ms / 10.0).round() / 10.0, "curve": curve });
        if let Some(s) = words(&w, g, true) { o["style"] = json!(s); }
        Some(o)
    }).collect())
}

static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// written a moment after the last change (a slider on its way says a hundred of them)
pub fn apply_soon() {
    use std::sync::atomic::Ordering::SeqCst;
    let n = GEN.fetch_add(1, SeqCst) + 1;
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(300)); if GEN.load(SeqCst) == n { apply(); } });
}

pub fn apply() {
    if crate::settings::rehearsing() { return; }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if crate::umbriel::bedrock() { crate::prefs::bedrock_moves_save(); return; }
    if !crate::hypr::here() { return; }
    let Some(dir) = crate::makepal::shell_dir() else { return };
    let _ = std::process::Command::new("python3").arg(dir.join("scripts/hypr_moves.py")).args(["apply", &hypr_list(&crate::settings::current()).to_string()]).stdout(std::process::Stdio::null()).status();
}

/// at start: what was set on the old cards (Bedrock: a spring or a timed curve each) is taken over
/// here, once, then everything is as it's set
pub fn start() {
    if !here() { return; }
    if crate::umbriel::bedrock() && !crate::settings::rehearsing() {
        let old = crate::prefs::bedrock_cards_take();
        let mut now = kinds(&crate::prefs::load_raw());
        let mut any = false;
        for (kind, text) in old {
            let Some(id) = (match kind.as_str() { "window-open" => Some("open"), "window-close" => Some("close"), "window-movement" => Some("move"), _ => None }) else { continue };
            if !now[id].is_null() { continue; }
            if let Some(m) = taken_over(id, &text) { now[id] = m; any = true; }
        }
        if any { crate::settings::write("animations.moves", now); }
    }
    apply();
}

/// an old card's value (niri's words) as one of ours, moving as it did
fn taken_over(id: &str, text: &str) -> Option<Value> {
    let ms = crate::prefs::bedrock_anim_ms(text)?;
    if ms == 0 { return Some(json!({ "style": "off" })); }
    let ease = crate::prefs::bedrock_anim_ease(text)?;
    let style = if id == "move" { "on" } else { "popin" };
    let mut m = json!({ "style": style, "ms": ms });
    match id { "open" => m["from"] = json!(88), "close" => m["from"] = json!(92), _ => {} }
    let w: Vec<&str> = ease.split_whitespace().collect();
    let n: Vec<f64> = w[1..].iter().filter_map(|x| x.parse().ok()).collect();
    let curve = match (w[0], &n[..]) {
        ("spring", [z]) => curves::CURVES.iter().filter_map(|c| match c.shape { Shape::Spring(x) => Some((c.id, (x - z).abs())), _ => None }).min_by(|a, b| a.1.total_cmp(&b.1))?.0,
        ("bezier", [a, b, c, d]) => match curves::CURVES.iter().find(|k| k.shape == Shape::Bezier(*a, *b, *c, *d)) { Some(k) => k.id, None => { m["own"] = json!(format!("{a}, {b}, {c}, {d}")); "own" } },
        ("linear", _) => "steady", ("ease-out-quad", _) => "gentle-out", ("ease-out-expo", _) => "rocket-out", _ => "smooth-out",
    };
    m["curve"] = json!(curve);
    Some(m)
}

// ── the preview ──

/// how long a movement takes until it rests (a bouncy spring goes on after its time), and where it is
fn rests(shape: Shape, ms: f64) -> f64 { match shape { Shape::Spring(z) if z < 0.999 => ms / z.max(0.2), _ => ms } }
fn reach(shape: Shape, t: f64, ms: f64) -> f64 { along(shape, t, ms, !crate::hypr::here()) }
/// the same; `soft`: as Bedrock plays it, which lets what stands still gather speed first (wm.rs,
/// from_rest). Without: the curve itself, as it's drawn
fn along(shape: Shape, t: f64, ms: f64, soft: bool) -> f64 {
    let u = t / ms.max(1.0);
    if t <= 0.0 { return 0.0; }
    match shape {
        Shape::Bezier(a, b, c, d) => {
            let at = |u: f64| if u >= 1.0 { 1.0 } else { crate::draw::curve([a as f32, b as f32, c as f32, d as f32], u as f32) as f64 };
            if !soft { return at(u); }
            let steep = at(0.02) / 0.02;
            let over = (130.0 / ms.max(1.0)).min(0.33) * ((steep - 0.5) / 2.0).clamp(0.0, 1.0);
            let n = 2.0 + ((steep - 6.0) / 6.0).clamp(0.0, 1.0);
            let less = over * (1.0 - 1.0 / n);
            if over < 1e-3 || u >= 1.0 { return at(u); }
            at(if u < over { over * (u / over).powf(n) / n } else { u - less } / (1.0 - less))
        }
        // (Bedrock's own springs: wm.rs)
        Shape::Spring(z) if z >= 0.999 => if u >= 1.0 { 1.0 } else { 1.0 - (1.0 + 10.0 * u) * (-10.0 * u).exp() },
        Shape::Spring(z) => {
            let a = z * 10.0;
            if a * u >= 10.0 - 1e-6 { return 1.0; }
            let wd = 10.0 * (1.0 - z * z).sqrt();
            1.0 + (-a * u).exp() * (-(wd * u).cos() - a / wd * (wd * u).sin())
        }
    }
}

/// a style at `p` of the way in, for a box on the little screen: (scale across and down, how solid, moved by)
fn looks(w: &Way, p: f64, b: (f32, f32, f32, f32), screen: (f32, f32)) -> (f32, f32, f32, (f32, f32)) {
    let seen = |k: f64| (p * k).clamp(0.0, 1.0) as f32;
    let p32 = p as f32;
    match w.style.as_str() {
        "popin" => { let f = w.from as f32 / 100.0; let k = (f + (1.0 - f) * p32).max(0.0); (k, k, seen(1.0), (0.0, 0.0)) }
        "gnomed" => (1.0, p32.max(0.0), seen(2.0), (0.0, 0.0)),
        "slide" => {
            let far = 1.0 - p32;
            let side = match w.side.as_str() {
                "" => {
                    let (cx, cy) = ((b.0 + b.2 / 2.0) / screen.0, (b.1 + b.3 / 2.0) / screen.1);
                    [(cy, "top"), (1.0 - cy, "bottom"), (cx, "left"), (1.0 - cx, "right")].into_iter().fold((f32::MAX, "top"), |m, x| if x.0 < m.0 - 1e-4 { x } else { m }).1
                }
                s => s,
            };
            let by = match side { "left" => (-(b.0 + b.2) * far, 0.0), "right" => ((screen.0 - b.0) * far, 0.0), "bottom" => (0.0, (screen.1 - b.1) * far), _ => (0.0, -(b.1 + b.3) * far) };
            (1.0, 1.0, seen(2.5), by)
        }
        _ => (1.0, 1.0, seen(1.0), (0.0, 0.0)),
    }
}

/// a curve drawn in a box: where it goes past the end too (a fifth over, a fifth under)
pub fn graph(pm: &mut tiny_skia::PixmapMut, shape: Shape, x: f32, y: f32, w: f32, h: f32, s: f32, line: f32, col: (tiny_skia::Color, tiny_skia::Color), at: Option<f64>) {
    let total = rests(shape, 1.0);
    let py = |v: f64| y + h * (0.84 - 0.68 * v.clamp(-0.24, 1.24) as f32);
    let mut pb = tiny_skia::PathBuilder::new();
    let n = 56;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let (a, b) = ((x + w * t as f32) * s, py(along(shape, t * total, 1.0, false)) * s);
        if i == 0 { pb.move_to(a, b); } else { pb.line_to(a, b); }
    }
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let stops = vec![tiny_skia::GradientStop::new(0.0, col.0), tiny_skia::GradientStop::new(1.0, col.1)];
    match tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(x * s, 0.0), tiny_skia::Point::from_xy((x + w) * s, 0.0), stops, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) { Some(g) => paint.shader = g, None => paint.set_color(col.1) }
    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: line * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
    if let Some(t) = at {
        let t = t.clamp(0.0, 1.0);
        let (a, b) = ((x + w * t as f32) * s, py(along(shape, t * total, 1.0, false)) * s);
        crate::draw::Painter::pill(pm, a - 7.0 * s, b - 7.0 * s, 14.0 * s, 14.0 * s, 7.0 * s, crate::dusk::soft(col.1, 0.25));
        crate::draw::Painter::pill(pm, a - 3.5 * s, b - 3.5 * s, 7.0 * s, 7.0 * s, 3.5 * s, crate::dusk::ink());
    }
}

/// the list's curve under the pointer, for the kind it's being picked for
fn looking(st: &crate::prefs::Prefs) -> Option<(&'static str, Shape, &'static str)> {
    let i = st.popup?;
    let (id, part) = split(st.rows.get(i)?.key)?;
    if part != "curve" { return None; }
    let Some(crate::prefs::Hit::Pick(k)) = st.hover else { return None };
    let c = curves::CURVES.get(k)?;
    Some((group(id)?.id, c.shape, c.name))
}

/// a step of what's played: a pause, or kinds on their way together (the first one's curve is drawn)
type Step = (&'static [&'static str], f64);

fn story(of: Option<&str>) -> &'static [Step] {
    match of {
        Some("open" | "close" | "fade") => &[(&[], 260.0), (&["open", "border"], 0.0), (&[], 620.0), (&["close"], 0.0), (&[], 300.0)],
        Some("move") => &[(&[], 260.0), (&["move", "open"], 0.0), (&[], 520.0), (&["move", "close"], 0.0), (&[], 300.0)],
        Some("layerIn" | "layerOut") => &[(&[], 260.0), (&["layerIn"], 0.0), (&[], 620.0), (&["layerOut"], 0.0), (&[], 300.0)],
        Some("border") => &[(&[], 300.0), (&["border"], 0.0), (&[], 400.0), (&["unborder"], 0.0), (&[], 300.0)],
        _ => &[(&[], 420.0), (&["open", "move", "border"], 0.0), (&[], 620.0), (&["layerIn"], 0.0), (&[], 620.0), (&["layerOut"], 0.0), (&[], 420.0), (&["close", "move"], 0.0), (&[], 420.0)],
    }
}

/// windows and a panel coming and going the way they're set, over the sunset, with the curve they
/// move on beside them. It plays while the pointer's on it, and for a while after a change
#[allow(clippy::too_many_arguments)]
pub fn stage(p: &mut crate::draw::Painter, pm: Option<&mut tiny_skia::PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::draw::Painter;
    use crate::prefs::Hit;
    use std::cell::RefCell;
    use std::time::{Duration, Instant};
    const H: f32 = 236.0;
    struct Play { set: Value, of: Option<&'static str>, since: Instant, till: Option<Instant>, hov: bool, look: Option<&'static str> }
    thread_local! { static PLAY: RefCell<Option<Play>> = const { RefCell::new(None) }; }
    let hit = Hit::Set("noop", "movestage");
    let still = crate::settings::is_still(&st.v);
    let hov = st.hover.as_ref() == Some(&hit);
    let look = looking(st);
    let now = Instant::now();
    let set = st.v["animations"]["moves"].clone();
    // (what changed since it was last drawn is what's played: the card you're at)
    let (of, t) = PLAY.with(|c| {
        let mut c = c.borrow_mut();
        let pl = c.get_or_insert_with(|| Play { set: set.clone(), of: None, since: now, till: None, hov: false, look: None });
        if pl.set != set {
            let changed: Vec<&'static str> = GROUPS.iter().filter(|g| pl.set[g.id] != set[g.id]).map(|g| g.id).collect();
            pl.of = if changed.len() == 1 { Some(changed[0]) } else { None };
            pl.set = set.clone(); pl.since = now; pl.till = Some(now + Duration::from_secs(9));
        }
        let lk = look.map(|l| l.2);
        if lk != pl.look { pl.look = lk; if let Some(l) = look { pl.of = Some(l.0); pl.since = now; pl.till = Some(now + Duration::from_secs(5)); } }
        if hov && !pl.hov { if pl.till.is_none_or(|t| t < now) { pl.of = None; } pl.since = now; }
        pl.hov = hov;
        let plays = !still && (hov || look.is_some() || pl.till.is_some_and(|t| t > now));
        (pl.of, plays.then(|| (now - pl.since).as_secs_f64() * 1000.0))
    });
    if t.is_some() { st.motion.moving = true; }
    let Some(pm) = pm else { hits.push((x, y, w, H, hit)); return H };

    let get = |id: &str| -> Way {
        let g = group(id).unwrap();
        let mut w = way(&st.v, g).unwrap_or_else(|| own_way(g));
        if let Some(l) = look.filter(|l| l.0 == id) { w.shape = l.1; w.curve = l.2.into(); }
        w
    };
    let lasts = |id: &str| { let w = get(if id == "unborder" { "border" } else { id }); if w.off { 0.0 } else { rests(w.shape, w.ms) } };
    let steps = story(of);
    let length = |step: &Step| if step.0.is_empty() { step.1 } else { step.0.iter().map(|k| lasts(k)).fold(60.0, f64::max) };
    let whole: f64 = steps.iter().map(length).sum();
    // (how far in each is: 1 there, 0 away; a closing one runs back on its own curve)
    let (mut win, mut panel, mut room, mut lit) = (None::<f64>, None::<f64>, None::<f64>, None::<f64>);
    let mut shown: (&str, Option<f64>) = (match of { Some("close") => "close", Some("layerOut") => "layerOut", Some(o) => o, None => "open" }, None);
    // (which way each begins)
    let begins = |k: &str| steps.iter().flat_map(|s| s.0.iter()).any(|x| *x == k);
    let (mut closing_w, mut closing_p) = (false, false);
    if let Some(t) = t {
        let mut t = t % whole;
        win = Some(0.0); room = Some(0.0); panel = Some(0.0); lit = Some(if of == Some("border") { 0.0 } else { 1.0 });
        if !begins("open") { win = Some(1.0); room = Some(1.0); }
        let mut moved = false;
        for step in steps {
            let len = length(step);
            let here = t.min(len).max(0.0);
            for k in step.0 {
                let w = get(if *k == "unborder" { "border" } else { k });
                let r = if w.off { if here > 0.0 { 1.0 } else { 0.0 } } else { reach(w.shape, here, w.ms) };
                let back = step.0.contains(&"close");
                match *k {
                    "open" => { win = Some(r); closing_w = false; }
                    "close" => if here > 0.0 { win = Some(1.0 - r); closing_w = true; },
                    "move" => if here > 0.0 || !moved { room = Some(if back { 1.0 - r } else { r }); moved = true; },
                    "layerIn" => { panel = Some(r); closing_p = false; }
                    "layerOut" => if here > 0.0 { panel = Some(1.0 - r); closing_p = true; },
                    "border" => lit = Some(r),
                    "unborder" => if here > 0.0 { lit = Some(1.0 - r); },
                    _ => {}
                }
            }
            if t < len && !step.0.is_empty() {
                let k = step.0[0];
                let w = get(if k == "unborder" { "border" } else { k });
                shown = (if k == "unborder" { "border" } else { k }, Some(if w.off { 1.0 } else { t / rests(w.shape, w.ms) }));
            }
            t -= len;
            if t <= 0.0 { break; }
        }
        // (no move of its own in this story: the other window makes room with the one that comes)
        if !begins("move") && begins("open") { room = None; }
    }

    let (bw, bh) = ((w * s).round() as u32, (H * s).round() as u32);
    let Some(mut tmp) = tiny_skia::Pixmap::new(bw.max(1), bh.max(1)) else { return H };
    let mut c = tmp.as_mut();
    let sky = crate::dusk::scene(bw, bh, crate::dusk::Hour::Dusk);
    c.draw_pixmap(0, 0, sky.as_ref().as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    let (ink, quiet) = (crate::dusk::ink(), crate::dusk::quiet());

    // (the little screen: the whole of it but the graph's side)
    let side = 196.0f32.min(w * 0.36);
    let sw = w - side;
    let pad = 26.0;
    // (the curve's pane is on the left: the curves' list opens over the right half)
    let ox = side - 8.0;
    Painter::pill(&mut c, (ox + sw / 2.0 - 52.0) * s, 9.0 * s, 104.0 * s, 9.0 * s, 4.5 * s, crate::dusk::body());
    let (top, low) = (34.0, H - 52.0);
    let wide = sw - pad * 2.0;
    let half = (wide - 10.0) / 2.0;
    let r = room.unwrap_or(if of.is_some_and(|o| o != "move") || t.is_none() { 1.0 } else { 0.0 }) as f32;
    let aw = wide + (half - wide) * r;
    let l = lit.unwrap_or(1.0).clamp(0.0, 1.0) as f32;
    let a = crate::dusk::window(aw, low - top, s, crate::dusk::violet(), if of == Some("border") { 1.0 - l } else { 0.0 });
    crate::dusk::lay(&mut c, &a, ((ox + pad + aw / 2.0) * s, (top + low) / 2.0 * s), 1.0, 1.0, 1.0);
    let screen = (sw, H);
    // (Bedrock uncovers an unrolling one, Hyprland squeezes it)
    let blind = !crate::hypr::here();
    {
        let b = (pad + half + 10.0, top, half, low - top);
        let (sx, sy, al, by) = match win { None => (1.0, 1.0, 1.0, (0.0, 0.0)), Some(k) => { let w = get(if closing_w { "close" } else { "open" }); if w.off { (1.0, 1.0, (k > 0.5) as u8 as f32, (0.0, 0.0)) } else { looks(&w, k, b, screen) } } };
        let pic = crate::dusk::window(b.2, b.3, s, crate::dusk::rose(), l);
        let (pic, sy) = if blind && win.is_some() && get(if closing_w { "close" } else { "open" }).style == "gnomed" { (crate::dusk::unrolled(&pic, sy, s, Some((crate::dusk::rose(), l))), 1.0) } else { (pic, sy) };
        crate::dusk::lay(&mut c, &pic, ((ox + b.0 + b.2 / 2.0 + by.0) * s, (b.1 + b.3 / 2.0 + by.1) * s), sx, sy, al);
    }
    if let Some(k) = panel.filter(|k| *k != 0.0) {
        let (pw, ph) = ((sw * 0.46).clamp(120.0, 240.0), 96.0);
        let b = ((sw - pw) / 2.0, 34.0, pw, ph);
        let w = get(if closing_p { "layerOut" } else { "layerIn" });
        let (sx, sy, al, by) = if w.off { (1.0, 1.0, (k > 0.5) as u8 as f32, (0.0, 0.0)) } else { looks(&w, k, b, screen) };
        let mut pic = tiny_skia::Pixmap::new((pw * s).ceil() as u32, (ph * s).ceil() as u32).unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap());
        {
            let mut q = pic.as_mut();
            crate::prefs::boxed(&mut q, 0.0, 0.0, pw, ph, 14.0, crate::draw::c(0x22, 0x16, 0x4e, 246), 1.0, crate::dusk::soft(crate::dusk::rose(), 0.45), s);
            crate::prefs::boxed(&mut q, 12.0, 12.0, pw - 24.0, 18.0, 9.0, crate::dusk::soft(ink, 0.10), 0.0, ink, s);
            for (i, k) in [0.62f32, 0.48, 0.55].iter().enumerate() {
                let yy = 41.0 + i as f32 * 17.0;
                Painter::pill(&mut q, 14.0 * s, yy * s, 9.0 * s, 9.0 * s, 3.0 * s, crate::dusk::soft(if i == 0 { crate::dusk::rose() } else { crate::dusk::violet() }, 0.95));
                Painter::pill(&mut q, 30.0 * s, (yy + 2.0) * s, (pw - 44.0) * k * s, 5.0 * s, 2.5 * s, crate::dusk::soft(quiet, if i == 0 { 0.75 } else { 0.40 }));
            }
        }
        let (pic, sy) = if blind && !w.off && w.style == "gnomed" { (crate::dusk::unrolled(&pic, sy, s, None), 1.0) } else { (pic, sy) };
        crate::dusk::lay(&mut c, &pic, ((ox + b.0 + b.2 / 2.0 + by.0) * s, (b.1 + b.3 / 2.0 + by.1) * s), sx, sy, al);
    }

    // (the curve it's on, its name and its length, on a pane of its own so nothing slides under the words)
    let gx = 16.0;
    let gw = side - 20.0;
    crate::prefs::boxed(&mut c, gx, 16.0, gw, H - 32.0, 14.0, crate::draw::c(0x0d, 0x0b, 0x2b, 246), 1.0, crate::dusk::edge(), s);
    let of_w = get(shown.0);
    let g = group(shown.0).unwrap();
    let words = gw - 28.0;
    let title = p.fit(&crate::i18n::tr(g.title), 12.0 * s, 5, words * s);
    p.text_k(&mut c, &title, (gx + 14.0) * s, 35.0 * s, 12.0 * s, ink, 5);
    let (gy, gh) = (48.0, H - 48.0 - 66.0);
    for v in [0.16f32, 0.84] { Painter::pill(&mut c, (gx + 14.0) * s, (gy + gh * v) * s, words * s, 1.0 * s, 0.5 * s, crate::dusk::soft(quiet, 0.22)); }
    if of_w.off {
        let n = crate::i18n::tr("Off");
        p.text_k(&mut c, &n, (gx + 14.0) * s, (H - 50.0) * s, 12.0 * s, quiet, 0);
    } else {
        graph(&mut c, of_w.shape, gx + 14.0, gy, words, gh, s, 2.6, (crate::dusk::violet(), crate::dusk::rose()), shown.1);
        let name = match look.filter(|l| l.0 == shown.0) { Some(l) => l.2, None => curves::find(&of_w.curve).map_or("Your own curve", |k| k.name) };
        let name = p.fit(&crate::i18n::tr(name), 11.5 * s, 0, words * s);
        p.text_k(&mut c, &name, (gx + 14.0) * s, (H - 52.0) * s, 11.5 * s, ink, 0);
        let num = format!("{} ms", of_w.ms.round() as i64);
        p.text_k(&mut c, &num, (gx + 14.0) * s, (H - 35.0) * s, 10.5 * s, quiet, 0);
    }
    crate::pages::blit_round(pm, &tmp, (x * s).round(), (y * s).round(), 20.0 * s);
    hits.push((x, y, w, H, hit));
    H
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_for_each() {
        let v = json!({ "animations": { "moves": { "open": { "style": "popin", "from": 70, "curve": "glide", "ms": 300 }, "close": { "style": "off" }, "move": { "style": "on", "curve": "rubber", "ms": 500 },
            "layerIn": { "style": "slide", "side": "top", "curve": "own", "own": "0.1, 0.2, 0.3, 1.1", "ms": 250 }, "layerOut": { "style": "fade" }, "turn": { "style": "loop", "ms": 4000 } } } });
        let t = bedrock_lines(&v);
        for l in ["open_ms = 300\n", "open_ease = \"bezier 0.23 1 0.32 1\"  # Glide\n", "open_style = \"popin 70%\"\n", "close_ms = 0\n", "move_ease = \"spring 0.6\"  # Rubber (spring)\n", "layer_open_style = \"slide top\"\n", "layer_open_ease = \"bezier 0.1 0.2 0.3 1.1\"  # Your own curve\n", "layer_close_style = \"fade\"\n"] { assert!(t.contains(l), "{l} in\n{t}"); }
        assert!(!t.contains("border") && !t.contains("move_style") && !t.contains("turn"), "{t}");
        let h = hypr_list(&v);
        let of = |leaf: &str| h.as_array().unwrap().iter().find(|x| x["leaf"] == leaf).cloned().unwrap_or(Value::Null);
        assert_eq!(of("windowsIn"), json!({ "leaf": "windowsIn", "on": true, "speed": 3.0, "curve": { "bezier": [0.23, 1.0, 0.32, 1.0] }, "style": "popin 70%" }));
        assert_eq!(of("windowsOut"), json!({ "leaf": "windowsOut", "on": false }));
        assert_eq!(of("windowsMove")["curve"]["spring"], json!([400.0, 24.0]));
        assert_eq!(of("borderangle")["style"], "loop");
        assert!(of("border").is_null() && bedrock_lines(&json!({})).is_empty());
    }

    #[test]
    fn springs_and_curves_end_in_place() {
        for c in curves::CURVES {
            assert!(reach(c.shape, 0.0, 300.0) == 0.0 && (reach(c.shape, rests(c.shape, 300.0), 300.0) - 1.0).abs() < 1e-6, "{}", c.id);
            for i in 0..=40 { let p = reach(c.shape, rests(c.shape, 300.0) * i as f64 / 40.0, 300.0); assert!((-0.3..=1.6).contains(&p), "{} {p}", c.id); }
        }
    }

    #[test]
    fn a_set_reads_back_as_itself() {
        for s in SETS {
            for x in s.2 { assert!(group(x.0).is_some() && curves::find(x.3).is_some() && STYLES.contains(&x.1), "{} {x:?}", s.0); }
            let mut m = json!({});
            for (id, style, part, curve, ms) in s.2 {
                m[*id] = json!({ "style": style, "curve": curve, "ms": ms });
                if *style == "popin" { m[*id]["from"] = json!(part.parse::<f64>().unwrap()); }
            }
            assert_eq!(set_now(&json!({ "animations": { "moves": m.clone() } })), s.0);
            m["open"]["ms"] = json!(77);
            assert_eq!(set_now(&json!({ "animations": { "moves": m } })), "");
        }
        assert_eq!(set_now(&json!({})), "own");
    }

    #[test]
    fn the_old_cards_are_taken_over() {
        assert_eq!(taken_over("open", "{ duration-ms 180; curve \"ease-out-expo\"; }").unwrap(), json!({ "style": "popin", "ms": 180, "from": 88, "curve": "rocket-out" }));
        assert_eq!(taken_over("move", "{ spring damping-ratio=0.65 stiffness=700 epsilon=0.0001; }").unwrap()["curve"], "rubber");
        assert_eq!(taken_over("close", "{ off; }").unwrap(), json!({ "style": "off" }));
        let own = taken_over("open", "{ duration-ms 200; curve \"cubic-bezier\" 0.1 0.2 0.3 0.4; }").unwrap();
        assert_eq!((own["curve"].as_str(), own["own"].as_str()), (Some("own"), Some("0.1, 0.2, 0.3, 0.4")));
    }
}
