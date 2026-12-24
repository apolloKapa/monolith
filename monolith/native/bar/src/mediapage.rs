//! The Media page (hub/MediaPage.qml): the song over a wash of its cover (tinted with the cover's
//! colour), its cover, title, artist and album, the output and the player, the seek line, the
//! controls; then Equaliser (EasyEffects, written as the shell writes it), Audio (the output, the
//! volume, the balance) and Lyrics.

use std::process::Command;

use tiny_skia::{Color, Pixmap, PixmapMut, Transform};

use crate::cc::{glyph, glyph_f, toggle};
use crate::draw::Painter;

pub const W: u32 = (720.0 + 2.0 * 11.0) as u32 + 1;
const TOP_H: f32 = 210.0;
const TAB_H: f32 = 290.0;

/// (the same with nothing playing: the tabs are there either way)
/// the Media page's tabs: (icon, name)
const TABS: [(&str, &str); 4] = [("equalizer", "Equaliser"), ("tune", "Audio"), ("apps", "Apps"), ("lyrics", "Lyrics")];

pub fn page_h(_playing: bool) -> f32 { TOP_H + 18.0 + 40.0 + 14.0 + TAB_H }

pub const FREQS: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const PRESETS: [(&str, [f32; 10]); 6] = [("Flat", [0.0; 10]), ("Bass", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), ("Treble", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0]), ("Rock", [4.0, 3.0, 1.0, -1.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0]), ("Electronic", [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0])];

/// the equaliser as set (eq.*), and whether it can work here ("app": no EasyEffects, "lv2": no LSP plugins)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Eq { pub gains: [f32; 10], pub preset: String, pub enabled: bool, pub missing: String }

pub fn eq_read() -> Eq {
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let mut gains = [0.0; 10];
    for (i, g) in v["eq"]["gains"].as_array().into_iter().flatten().take(10).enumerate() { gains[i] = g.as_f64().unwrap_or(0.0) as f32; }
    // (Flathub's EasyEffects has LSP's plugins inside it)
    let missing = if ee_flatpak() { "ok".to_string() } else { String::from_utf8_lossy(&Command::new("sh").args(["-c", "command -v easyeffects >/dev/null || { echo app; exit; }; IFS=:; for d in ${LV2_PATH:-} \"$HOME/.lv2\" /usr/lib64/lv2 /usr/lib/lv2 /usr/local/lib64/lv2 /usr/local/lib/lv2 /usr/lib/x86_64-linux-gnu/lv2 /run/current-system/sw/lib/lv2 \"$HOME/.nix-profile/lib/lv2\" \"/etc/profiles/per-user/$USER/lib/lv2\"; do [ -n \"$d\" ] && ls -d \"$d\"/lsp-plugins*.lv2 >/dev/null 2>&1 && { echo ok; exit; }; done; echo lv2"]).output().map(|o| o.stdout).unwrap_or_default()).trim().to_string() };
    Eq { gains, preset: v["eq"]["preset"].as_str().unwrap_or("Flat").into(), enabled: v["eq"]["enabled"].as_bool() == Some(true), missing: if missing == "ok" { String::new() } else { missing } }
}

const EE_ID: &str = "com.github.wwmm.easyeffects";

/// EasyEffects is here only as Flathub's Flatpak (an installed program comes first): its presets,
/// its socket and how it's started are the sandbox's. Without this the page said it wasn't
/// installed, and the presets went where the Flatpak never looks
pub fn ee_flatpak() -> bool { ee_flatpak_in(&std::env::var("HOME").unwrap_or_default(), &std::env::var("PATH").unwrap_or_default(), "/var/lib/flatpak") }

fn ee_flatpak_in(home: &str, path: &str, system: &str) -> bool {
    let on_path = path.split(':').any(|d| !d.is_empty() && std::path::Path::new(d).join("easyeffects").is_file());
    !on_path && [format!("{home}/.local/share/flatpak/app/{EE_ID}/current"), format!("{system}/app/{EE_ID}/current")].iter().any(|d| std::path::Path::new(d).exists())
}

/// where EasyEffects reads its output presets from
fn ee_presets(flatpak: bool) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if flatpak { return format!("{home}/.var/app/{EE_ID}/data/easyeffects/output"); }
    format!("{}/easyeffects/output", std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{home}/.local/share")))
}

/// how far a band's knob goes from the middle of its track, for a track this tall: it stays
/// whole inside the track at +12 and −12 (it went half out of it, cut off by what's above)
pub fn eq_reach(track_h: f32) -> f32 { (track_h / 2.0 - 13.0).max(8.0) }

/// the wave a picked preset sends through the bands: each band's gain `ms` after the pick, on its
/// way from `from` to `to`, one band after the other from the left, a little past and back
pub fn eq_wave(from: &[f32; 10], to: &[f32; 10], ms: f32) -> ([f32; 10], bool) {
    let (step, dur) = (38.0, 420.0);
    let mut out = *to;
    for i in 0..10 {
        let t = ((ms - i as f32 * step) / dur).clamp(0.0, 1.0);
        let k = crate::draw::curve(crate::draw::OUT_BACK, t);
        // (a band the preset leaves where it was still nods as the wave passes it)
        let nod = if (to[i] - from[i]).abs() < 0.75 { 1.6 * (t * std::f32::consts::PI).sin() * (1.0 - t) } else { 0.0 };
        out[i] = from[i] + (to[i] - from[i]) * k + nod;
    }
    (out, ms < 9.0 * step + dur)
}

/// the equaliser kept (eq.*) and put on
pub fn eq_apply(e: &Eq) {
    // (the three in one write: one at a time, a write that stopped halfway brought the new curve
    // back under the old name. And a failed one is said (#658))
    let mut all = crate::settings::current()["eq"].as_object().cloned().unwrap_or_default();
    all.insert("gains".into(), serde_json::json!(e.gains.iter().map(|g| *g as f64).collect::<Vec<_>>()));
    all.insert("preset".into(), e.preset.clone().into());
    all.insert("enabled".into(), e.enabled.into());
    if !crate::settings::write("eq", serde_json::Value::Object(all)) {
        crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("The equalizer wasn't saved"), crate::i18n::tr("It's on for now, but comes back as it was")]).spawn());
    }
    eq_send(e);
}

/// EasyEffects' own record of the output preset loaded last (its rc file; the Flatpak's in its sandbox)
fn ee_last(flatpak: bool) -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let conf = if flatpak { format!("{home}/.var/app/{EE_ID}/config") } else { std::env::var("XDG_CONFIG_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{home}/.config")) };
    let t = std::fs::read_to_string(format!("{conf}/easyeffects/db/easyeffectsrc")).ok()?;
    let mut sec = "";
    for l in t.lines() {
        let l = l.trim();
        if l.starts_with('[') { sec = l; continue; }
        if sec == "[Presets]" { if let Some(v) = l.strip_prefix("lastLoadedOutputPreset=") { return Some(v.trim().to_string()).filter(|v| !v.is_empty()); } }
    }
    None
}
/// the preset that was on before Monolith's (put back when the equalizer's switched off (#659))
fn before_file() -> String { format!("{}/monolith/eq-before", std::env::var("XDG_STATE_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()))) }

/// what's waiting to go to EasyEffects (the newest only), and whether its sender is at work
static EQ_NEXT: std::sync::Mutex<(Option<(String, String, bool, bool)>, bool)> = std::sync::Mutex::new((None, false));

/// the equaliser put on, nothing kept (a band while it's dragged): EasyEffects' preset written and
/// loaded (started if it isn't). One at a time and the newest only: each change started a program
/// of its own that waited half a second before it said anything, so a change was heard a second
/// late and a few quick ones arrived out of order
pub fn eq_send(e: &Eq) {
    let band = |i: usize| serde_json::json!({ "frequency": FREQS[i], "gain": if e.enabled { e.gains[i] } else { 0.0 }, "mode": "RLC (BT)", "mute": false, "q": 1.5, "slope": "x1", "solo": false, "type": "Bell" });
    let mut left = serde_json::Map::new();
    for i in 0..10 { left.insert(format!("band{i}"), band(i)); }
    let preset = serde_json::json!({ "output": { "blocklist": [], "plugins_order": ["equalizer#0"], "equalizer#0": { "balance": 0.0, "bypass": !e.enabled, "input-gain": 0.0, "output-gain": 0.0,
        "mode": "IIR", "num-bands": 10, "split-channels": false, "pitch-left": 0.0, "pitch-right": 0.0, "left": left.clone(), "right": left } } });
    let flatpak = ee_flatpak();
    let file = format!("{}/monolith.json", ee_presets(flatpak));
    let text = preset.to_string();
    let on = e.enabled;
    {
        let mut n = EQ_NEXT.lock().unwrap_or_else(|p| p.into_inner());
        n.0 = Some((file, text, on, flatpak));
        if n.1 { return; }
        n.1 = true;
    }
    std::thread::spawn(move || loop {
        let job = { let mut n = EQ_NEXT.lock().unwrap_or_else(|p| p.into_inner()); let j = n.0.take(); if j.is_none() { n.1 = false; } j };
        let Some((file, text, on, flatpak)) = job else { return };
        if let Some(dir) = std::path::Path::new(&file).parent() { let _ = std::fs::create_dir_all(dir); }
        // (switched on: the preset that was on (another one's limiter, say) remembered. Switched
        // off: that one put back, rather than Monolith's with its equalizer bypassed, which left the
        // rest of that chain out (#659))
        let before = before_file();
        if on {
            if let Some(prev) = ee_last(flatpak).filter(|p| p != "monolith") { if let Some(d) = std::path::Path::new(&before).parent() { let _ = std::fs::create_dir_all(d); } let _ = std::fs::write(&before, prev); }
        } else if let Some(prev) = std::fs::read_to_string(&before).ok().map(|p| p.trim().to_string()).filter(|p| !p.is_empty() && !p.contains(['/', '\n', ':']) && std::path::Path::new(&file).with_file_name(format!("{p}.json")).is_file()) {
            let ee = if flatpak { format!("flatpak run --command=easyeffects {EE_ID}") } else { "easyeffects".into() };
            let back = eq_tell(&format!("load_preset:output:{prev}\n")) || Command::new("sh").args(["-c", &format!("{ee} -l \"$1\" >/dev/null 2>&1"), "_", &prev]).status().is_ok_and(|s| s.success());
            if back { let _ = std::fs::remove_file(&before); continue; }
        }
        if std::fs::write(&file, &text).is_err() { continue; }
        // (running: told over its own socket, as its "-l" does: at once, no program started)
        // (turned on: EasyEffects' own bypass off too. It's kept between its runs, so one switched
        // on in its window or tray made this switch do nothing you could hear)
        // (one line a connection: EasyEffects 7 read a single message from each)
        if eq_tell("load_preset:output:monolith\n") { if on { eq_tell("global_bypass:0\n"); } std::thread::sleep(std::time::Duration::from_millis(40)); continue; }
        let ee = if flatpak { format!("flatpak run --command=easyeffects {EE_ID}") } else { "easyeffects".into() };
        // (the bypass lifted only once the preset is in: lifted after a failed load, effects you had
        // bypassed came back on (#660); and a load that failed is said)
        let unbypass = if on { format!(" && {ee} -b 2 >/dev/null 2>&1") } else { String::new() };
        let ok = Command::new("sh").args(["-c", &format!("pgrep -x easyeffects >/dev/null || setsid -f {ee} --service-mode >/dev/null 2>&1; for i in $(seq 1 30); do pactl list short sinks 2>/dev/null | grep -q easyeffects_sink && {{ [ $i -gt 1 ] && sleep 0.5; {ee} -l monolith{unbypass}; exit $?; }}; sleep 0.5; done; exit 1")]).status().is_ok_and(|s| s.success());
        if !ok { crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("The equalizer couldn't be put on"), crate::i18n::tr("EasyEffects didn't load it")]).spawn()); }
    });
}

/// a line to the running EasyEffects, over the socket its own command line talks to it by
fn eq_tell(line: &str) -> bool {
    use std::io::Write;
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(t) = std::env::var("TMPDIR") { dirs.push(t); }
    dirs.push("/tmp".into());
    if let Ok(r) = std::env::var("XDG_RUNTIME_DIR") { dirs.push(format!("{r}/app/{EE_ID}")); dirs.push(r); }
    for d in dirs {
        let Ok(mut s) = std::os::unix::net::UnixStream::connect(format!("{d}/EasyEffectsServer")) else { continue };
        let _ = s.set_write_timeout(Some(std::time::Duration::from_millis(300)));
        if s.write_all(line.as_bytes()).is_ok() && s.flush().is_ok() { return true; }
    }
    false
}

/// the player's extras the page shows (playerctl): its name, shuffle, repeat
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Player { pub name: String, pub shuffle: Option<bool>, pub looping: Option<String>, pub count: usize }

pub fn player_read() -> Player {
    // (the picked player gone: playerctl's own pick again)
    let there = Command::new("playerctl").arg("-l").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if let Ok(mut p) = crate::hub::PLAYER.lock() { if !p.is_empty() && !there.lines().any(|l| l.trim() == *p) { p.clear(); } }
    let o = |a: &[&str]| crate::hub::playerctl().args(a).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let bus = o(&["metadata", "--format", "{{playerInstance}}"]).unwrap_or_default();
    // (its own name for itself, MPRIS's Identity, else the bus name)
    let identity = (!bus.is_empty()).then(|| Command::new("busctl").args(["--user", "get-property", &format!("org.mpris.MediaPlayer2.{bus}"), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2", "Identity"]).output().ok()).flatten()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("s ").trim_matches('"').to_string()).filter(|x| !x.is_empty());
    let mut c = bus.chars();
    Player { name: identity.unwrap_or_else(|| c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()), shuffle: o(&["shuffle"]).map(|s| s == "On"), looping: o(&["loop"]), count: there.lines().filter(|l| !l.trim().is_empty()).count() }
}

/// The cover's colour: the colour most of its colour is in, at its most colourful there; a cover
/// with next to none (grey, black and white): the accent. (It was the single most colourful pixel
/// anywhere on it: a lens flare a few pixels wide on a pale photo made the whole page green, a
/// small picture on a yellow sleeve made it blue.)
pub fn tone(art: Option<&Pixmap>, accent: Color) -> Color {
    let Some(a) = art else { return accent };
    // (the colours sorted round the wheel in 24 parts, each weighed by how much colour is in it)
    const N: usize = 24;
    let mut weight = [0.0f32; N];
    let mut best: [Option<(f32, (f32, f32, f32, f32, f32))>; N] = [None; N];
    let (mut seen, mut coloured) = (0u32, 0u32);
    for px in a.pixels().iter().step_by(7) {
        if px.alpha() == 0 { continue; }
        let c = px.demultiply();
        // (the buffer's colours are B, G, R)
        let (r, g, b) = (c.blue() as f32 / 255.0, c.green() as f32 / 255.0, c.red() as f32 / 255.0);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        seen += 1;
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if mx <= 0.25 || sat < 0.18 { continue; }
        coloured += 1;
        let d = mx - mn;
        let hue = (if mx == r { ((g - b) / d).rem_euclid(6.0) } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }) / 6.0;
        let k = ((hue * N as f32) as usize).min(N - 1);
        let sc = sat * (0.35 + mx);
        weight[k] += sc;
        if best[k].is_none_or(|x| sc > x.0) { best[k] = Some((sc, (r, g, b, sat, mx))); }
    }
    // (a few coloured pixels on a grey cover aren't its colour)
    if seen == 0 || (coloured as f32) < seen as f32 * 0.03 { return accent; }
    let near = |k: usize| [(k + N - 1) % N, k, (k + 1) % N];
    let heavy = |k: usize| weight[k] + 0.5 * (weight[(k + N - 1) % N] + weight[(k + 1) % N]);
    let k = (0..N).max_by(|x, y| heavy(*x).total_cmp(&heavy(*y))).unwrap_or(0);
    let Some((_, (r, g, b, sat, v))) = near(k).into_iter().filter_map(|j| best[j]).max_by(|x, y| x.0.total_cmp(&y.0)) else { return accent };
    // (bright enough on the dark look: the value raised, the saturation kept in hand)
    let nv = v.max(0.78);
    let ns = sat.min(0.75);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let f = |x: f32| { let t = if mx > mn { (x - mn) / (mx - mn) } else { 0.0 }; nv * (1.0 - ns + ns * t) };
    crate::draw::c((f(r) * 255.0) as u8, (f(g) * 255.0) as u8, (f(b) * 255.0) as u8, 255)
}

thread_local! {
    /// the page's backdrop as last made (what says which, the picture), and the cover as it's shown
    static BACK: std::cell::RefCell<Option<(String, Pixmap)>> = const { std::cell::RefCell::new(None) };
    static COVER: std::cell::RefCell<Option<(String, Pixmap)>> = const { std::cell::RefCell::new(None) };
}
/// the kept pictures let go (the menu closed)
thread_local! {
    /// plain lyrics scrolled: how far, how far it can go, and for which song
    static PLAIN_SCROLL: std::cell::RefCell<(f32, f32, String)> = const { std::cell::RefCell::new((0.0, 0.0, String::new())) };
}
thread_local! {
    /// the outputs' list scrolled: the first row shown, and the most it can be
    static OUT_FIRST: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    static OUT_WHEEL: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// the Apps tab scrolled: its first row shown, the most it can be; the wheel's leftover
    static APP_FIRST: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    static APP_WHEEL: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}
/// the wheel over the Apps tab: a row per 72 px (true: moved)
pub fn app_scroll(d: f32) -> bool {
    let acc = APP_WHEEL.with(|w| w.get()) + d;
    let rows = (acc / 72.0).trunc();
    APP_WHEEL.with(|w| w.set(acc - rows * 72.0));
    if rows == 0.0 { return false; }
    APP_FIRST.with(|c| { let (f, max) = c.get(); let n = (f as i64 + rows as i64).clamp(0, max as i64) as usize; c.set((n, max)); n != f })
}
/// the wheel over the open outputs' list: a row per 36 px (true: moved)
pub fn out_scroll(d: f32) -> bool {
    let acc = OUT_WHEEL.with(|w| w.get()) + d;
    let rows = (acc / 36.0).trunc();
    OUT_WHEEL.with(|w| w.set(acc - rows * 36.0));
    if rows == 0.0 { return false; }
    OUT_FIRST.with(|c| { let (f, max) = c.get(); let n = (f as i64 + rows as i64).clamp(0, max as i64) as usize; c.set((n, max)); n != f })
}
/// the wheel on the Media page: plain lyrics longer than the body scroll (true: moved)
pub fn plain_scroll(d: f32) -> bool {
    PLAIN_SCROLL.with(|c| { let mut st = c.borrow_mut(); let n = (st.0 + d).clamp(0.0, st.1); let moved = n != st.0; st.0 = n; moved })
}

pub fn forget() { BACK.with(|b| *b.borrow_mut() = None); COVER.with(|c| *c.borrow_mut() = None); LANGS.with(|c| c.set(false)); crate::lyrmask::forget(); }

/// `src` laid over `dst` (both premultiplied, the same size)
fn over(dst: &mut [u8], src: &[u8]) {
    if dst.len() != src.len() { return; }
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a = s[3] as u32;
        if a == 0 { continue; }
        if a == 255 { d.copy_from_slice(s); continue; }
        let inv = 255 - a;
        for c in 0..4 { d[c] = (s[c] as u32 + ((d[c] as u32 * inv + 128) * 257 >> 16)).min(255) as u8; }
    }
}

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
pub(crate) fn fmt(s: f64) -> String { let s = s.max(0.0) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Tab(usize), Shuffle, Prev, Play, Next, Repeat, Seek, Output, Player, EqToggle, Preset(usize), Band(usize), OutPick(usize), Volume, VolIcon, Balance, BalIcon, PickLyrics,
    /// the Lyrics tab: its look (Mask, or List), the translation on or off, its languages shown, one picked (0: the shell's)
    LyrLook(bool), LyrTranslate, LyrLangs, LyrLang(usize),
    /// the Apps tab: an app's sound (by its stream's number) set, muted
    AppVol(u32), AppMute(u32) }

pub struct View<'a> {
    pub media: &'a crate::widgets::Media,
    pub pos: f64,
    pub art: Option<&'a Pixmap>,
    pub tone: Color,
    pub player: &'a Player,
    pub sound: &'a crate::sound::Data,
    pub eq: &'a Eq,
    /// the bands as shown now (a preset's wave on its way through them), else as set
    pub eq_shown: [f32; 10],
    pub tab: usize,
    pub lyrics: &'a crate::lyrics::Lyrics,
    pub line: Option<usize>,
    pub balance: f64,
    pub out_open: bool,
    pub hover: Option<&'a Hit>,
    /// the control held down (a button shrinks a little under it, a knob grows)
    pub pressed: Option<&'a Hit>,
    /// what moves by itself on it (the control center's own clock: hovers ease in and out; with
    /// animations off they're there at once, #45)
    pub motion: &'a std::cell::RefCell<crate::draw::Motion>,
    /// which showing of the page this is: each one comes in anew (its parts one after another)
    pub visit: u32,
}

thread_local! {
    /// the song shown last and since when (a new one: its cover crossfades in, its words tint in),
    /// and the record of the one before, fading out
    static TRACK: std::cell::RefCell<(String, Option<std::time::Instant>, Option<Pixmap>)> = const { std::cell::RefCell::new((String::new(), None, None)) };
    /// the record's turn (degrees) and when it was last turned: it turns while a song plays and
    /// stays where it stopped when it's paused
    static TURN: std::cell::Cell<(f32, Option<std::time::Instant>)> = const { std::cell::Cell::new((0.0, None)) };
}

/// the record is turning (a song plays, the page shows a record): the panel keeps drawing frames.
/// (A flag, not the page's Motion: that's borrowed while the page draws)
pub fn turning() -> bool { TURN.with(|t| t.get().1.is_some()) }
/// the page is gone: the record stops (and no frames are asked for it)
pub fn stop_turning() { TURN.with(|t| { let (a, _) = t.get(); t.set((a, None)); }); }

/// the record the cover is on, `d` across (px already scaled): the cover cut round, its grooves,
/// the label in the middle with the tone's ring and the hole. Square styles keep a square cover
fn record(art: Option<&Pixmap>, d: f32, square: bool, round: f32, tone: Color, label: Color, text: Color) -> Option<Pixmap> {
    use tiny_skia::{Paint, PathBuilder, Stroke};
    let side = d.ceil().max(1.0) as u32;
    let mut pic = Pixmap::new(side, side)?;
    let (c, r) = (d / 2.0, d / 2.0);
    let mut mask = tiny_skia::Mask::new(side, side)?;
    if square { crate::draw::pill_mask(&mut mask, 0.0, 0.0, d, d, round); } else if let Some(path) = PathBuilder::from_circle(c, c, r) { mask.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
    let mut paint = Paint::default();
    paint.anti_alias = true;
    // (the vinyl under it: what shows with no cover)
    paint.set_color(crate::draw::c(17, 17, 21, 255));
    pic.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, d, d)?, &paint, Transform::identity(), Some(&mask));
    if let Some(a) = art {
        let k = d / a.width().min(a.height()).max(1) as f32;
        let (ox, oy) = ((d - a.width() as f32 * k) / 2.0, (d - a.height() as f32 * k) / 2.0);
        pic.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ox, oy), Some(&mask));
    }
    if square { return Some(pic); }
    // (the grooves: faint rings, a light one and a dark one beside it so they show on any cover)
    for f in [0.93f32, 0.81, 0.69, 0.57] {
        for (dr, col) in [(0.0, alpha(text, 0.07)), (1.0, crate::draw::c(0, 0, 0, 30))] {
            if let Some(path) = PathBuilder::from_circle(c, c, r * f - dr) {
                paint.set_color(col);
                pic.stroke_path(&path, &paint, &Stroke { width: 1.0, ..Default::default() }, Transform::identity(), None);
            }
        }
    }
    // (the label: about a quarter of the record, the panel's colour, the tone's ring, the hole)
    let lr = d * 0.13;
    if let Some(path) = PathBuilder::from_circle(c, c, lr) {
        paint.set_color(label);
        pic.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    if let Some(path) = PathBuilder::from_circle(c, c, lr - 0.75 * d / 202.0) {
        paint.set_color(alpha(tone, 0.45));
        pic.stroke_path(&path, &paint, &Stroke { width: 1.5 * d / 202.0, ..Default::default() }, Transform::identity(), None);
    }
    if let Some(path) = PathBuilder::from_circle(c, c, 4.0 * d / 202.0) {
        paint.set_color(crate::draw::c(0, 0, 0, 200));
        pic.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    Some(pic)
}

/// the cover, small and soft: blurred well past recognition, a little more colourful (the panel's
/// material, item 3 of #45)
fn soft(a: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut small = Pixmap::new(w.max(1), h.max(1))?;
    let k = (w as f32 / a.width().max(1) as f32).max(h as f32 / a.height().max(1) as f32);
    let (ox, oy) = ((w as f32 - a.width() as f32 * k) / 2.0, (h as f32 - a.height() as f32 * k) / 2.0);
    small.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ox, oy), None);
    let r = (w.min(h) / 9).max(2) as usize;
    for _ in 0..3 { box_blur(small.data_mut(), w as usize, h as usize, r); }
    for px in small.data_mut().chunks_exact_mut(4) {
        let (b, g, rr) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let l = 0.114 * b + 0.587 * g + 0.299 * rr;
        for i in 0..3 { px[i] = (l + (px[i] as f32 - l) * 1.2).clamp(0.0, px[3] as f32) as u8; }
    }
    Some(small)
}

/// a box blur `r` wide each way, along the rows then the columns (premultiplied, edges held)
fn box_blur(d: &mut [u8], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0u8; d.len()];
    let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let div = (2 * r + 1) as u32;
        for l in 0..lines {
            for ch in 0..4 {
                let get = |i: isize| src[at(l, i.clamp(0, n as isize - 1) as usize) + ch] as u32;
                let mut sum: u32 = (-(r as isize)..=r as isize).map(get).sum();
                for i in 0..n {
                    dst[at(l, i) + ch] = (sum / div) as u8;
                    sum = sum + get(i as isize + r as isize + 1) - get(i as isize - r as isize);
                }
            }
        }
    };
    pass(d, &mut tmp, w, h, &|l, i| (l * w + i) * 4);
    pass(&tmp, d, h, w, &|l, i| (i * w + l) * 4);
}

/// `f` drawn at `k` of its strength (0 … 1, the page coming in): straight onto `pm` once it's all
/// there, else on a layer of its own laid over at that strength, only inside `clip`
fn staged(pm: &mut PixmapMut, k: f32, clip: (f32, f32, f32, f32), f: impl FnOnce(&mut PixmapMut)) {
    if k >= 0.999 { f(pm); return; }
    // (not in yet: still drawn aside, its controls are there to press)
    if let Some(mut l) = crate::draw::scratch(pm.width(), pm.height()) {
        f(&mut l.as_mut());
        crate::draw::blit_shift(pm, &l, clip, 0.0, k);
    }
}

/// a slider as the seek line: a thin track, the fill in the tone, a knob with a soft halo
/// (`grow`: the knob under the pointer or held)
#[allow(clippy::too_many_arguments)]
pub(crate) fn line_slider(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, frac: f32, s: f32, tone: Color, track: Color, grow: f32) {
    let fx = x + w * frac.clamp(0.0, 1.0);
    Painter::pill_plain(pm, x * s, (mid - 2.0) * s, w * s, 4.0 * s, 2.0 * s, track);
    if fx > x + 0.5 { Painter::pill_plain(pm, x * s, (mid - 2.0) * s, (fx - x) * s, 4.0 * s, 2.0 * s, tone); }
    let kd = 11.0 * grow;
    let hd = kd + 8.0;
    Painter::pill_plain(pm, (fx - hd / 2.0) * s, (mid - hd / 2.0) * s, hd * s, hd * s, hd / 2.0 * s, alpha(tone, 0.22));
    Painter::pill_plain(pm, (fx - kd / 2.0) * s, (mid - kd / 2.0) * s, kd * s, kd * s, kd / 2.0 * s, tone);
}

/// the page from `top`, its backdrop on the panel `(pw, ph)`; returns its controls
/// `tab_pos`: where the tabs' highlight is now, in tabs (it glides to the one picked)
/// (#45: the cover on a record, the panel made from the cover, the transport quiet and the tone
/// kept for what it says (the seek knob, the tab picked, the line sung), one radius per kind,
/// and a motion layer: hovers, presses, the play button's pop, the parts coming in one after
/// another, a new song's cover crossfading. All of it once, nothing that keeps drawing)
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, panel: (f32, f32), v: &View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, tab_pos: f32) {
    use crate::draw::{mid as id, OUT_BACK, OUT_CUBIC};
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let tone = v.tone;
    let on_tone = { let l = (tone.red().max(tone.green()).max(tone.blue()) + tone.red().min(tone.green()).min(tone.blue())) / 2.0; if l > 0.6 { crate::draw::c(0x15, 0x16, 0x1a, 255) } else { crate::draw::c(255, 255, 255, 255) } };
    // (a light look: dark ink, the soft cards a touch of shade instead of a dark wash)
    let light = text.red() + text.green() + text.blue() < 1.2;
    let look = crate::draw::look();
    let x0 = 11.0;
    let pw = panel.0 - 22.0;
    let (cw_px, ch_px) = (pm.width() as f32, pm.height() as f32);
    let mut mo = v.motion.borrow_mut();
    // (coming in: each part a little after the one before, 250 ms each; none with animations off)
    let mut inn = |n: usize, delay: f32| mo.arrive(id(&format!("mpin{}", v.visit), n), 0.0, 1.0, delay, 250.0, OUT_CUBIC);
    let k_in = [inn(0, 0.0), inn(1, 40.0), inn(2, 80.0), inn(3, 100.0), inn(4, 120.0), inn(5, 160.0)];
    drop(inn);
    let idle = v.media.title.is_empty();
    // (a new song: when it came; the record before it kept to fade out)
    let song = format!("{}\u{1}{}\u{1}{:?}", v.media.title, v.media.artist, v.art.map(|a| (a.data().as_ptr() as usize, a.width())));
    let since = TRACK.with(|t| {
        let mut t = t.borrow_mut();
        if t.0 != song {
            let first = t.0.is_empty();
            t.0 = song.clone();
            t.1 = (!first).then(std::time::Instant::now);
            t.2 = COVER.with(|c| c.borrow().as_ref().map(|c| c.1.clone()));
        }
        t.1
    });
    let dur = |ms: f32| crate::draw::ms(ms).max(0.001);
    let k_track = since.map_or(1.0, |t| (t.elapsed().as_secs_f32() / dur(300.0)).min(1.0));
    let k_words = since.map_or(1.0, |t| (t.elapsed().as_secs_f32() / dur(400.0)).min(1.0));
    if k_track < 1.0 || k_words < 1.0 { mo.moving = true; }
    if idle {
        staged(pm, k_in[0], (0.0, top * s, cw_px, (top + TOP_H + 8.0) * s), |pm| {
            let lines = crate::netpage::balanced(p, "Play something in any app (a music player, a browser, a video) and it shows up here", 13.0 * s, (pw - 64.0) * s);
            let total = 72.0 + 10.0 + 27.0 + 8.0 + lines.len() as f32 * 17.0;
            let mut y = top + (TOP_H + 8.0 - total) / 2.0;
            let cx = x0 + pw / 2.0;
            if look.blobs {
                let a = p.colors.accent;
                let bw = pw - 40.0;
                Painter::pill(pm, (cx - bw / 2.0) * s, (y - 16.0) * s, bw * s, (total + 32.0) * s, 40.0 * s, tiny_skia::Color::from_rgba(a.red(), a.green(), a.blue(), 0.07).unwrap_or(a));
            }
            Painter::pill(pm, (cx - 36.0) * s, y * s, 72.0 * s, 72.0 * s, 36.0 * s, container);
            glyph(p, pm, "music_off", cx, y + 36.0, 36.0, sub, s);
            y += 72.0 + 10.0;
            let t = "Nothing is playing";
            let tw = p.width_k(t, 20.0 * s, 5) / s;
            p.text_k(pm, t, (cx - tw / 2.0) * s, (y + 13.5) * s, 20.0 * s, text, 5);
            y += 27.0 + 8.0;
            for l in lines { let lw = p.width_k(&l, 13.0 * s, 0) / s; p.text_k(pm, &l, (cx - lw / 2.0) * s, (y + 8.5) * s, 13.0 * s, sub, 0); y += 17.0; }
        });
    }
    let cut = |p: &mut Painter, t: &str, px: f32, k: u8, room: f32| { let mut x = t.to_string(); if p.width_k(&x, px, k) <= room { return x; } while p.width_k(&format!("{x}…"), px, k) > room && x.chars().count() > 1 { x.pop(); } format!("{x}…") };
    let (tx, ty) = (x0 + 8.0, top + 8.0);
    let cs = TOP_H - 8.0;
    if !idle {
    // the panel's material: the cover, blurred and a little more colourful, under a veil of the
    // panel's own colour (lighter at the top), in the page's box; the record's glow in the tone.
    // Made when the cover, the size or the colours change, then laid over as it is
    let (gx, gy, gw, gh) = (x0 - 4.0, top - 4.0, pw + 8.0, page_h(true) + 8.0);
    let art_id = v.art.map(|a| (a.data().as_ptr() as usize, a.width(), a.height()));
    let card = p.colors.card;
    let see = p.colors.see;
    let key = format!("{art_id:?} {} {} {panel:?} {s} {top} {:?} {card:?} {see} {}", pm.width(), pm.height(), tone.to_color_u8(), look.square) + &crate::joined::stamp();
    BACK.with(|b| {
        let mut b = b.borrow_mut();
        if b.as_ref().is_none_or(|k| k.0 != key) {
            *b = Pixmap::new(pm.width(), pm.height()).map(|mut back| {
                let mut bm = back.as_mut();
                let mut mask = tiny_skia::Mask::new(bm.width(), bm.height());
                if let Some(m) = &mut mask { crate::draw::pill_mask(m, gx * s, gy * s, gw * s, gh * s, 28.0 * s); }
                if let Some(layer) = Pixmap::new(bm.width(), bm.height()) {
                    let mut layer = layer;
                    let mut lm = layer.as_mut();
                    // (as see-through as the panel is, never less than a tint: under Liquid Glass the
                    // panel's own fill is next to nothing, the cover still colours it)
                    let strength = see.max(if look.liquid { 0.35 } else { 0.0 });
                    if let Some(a) = v.art {
                        let (bw, bh) = (((gw * s) / 4.0).ceil() as u32, ((gh * s) / 4.0).ceil() as u32);
                        if let Some(sm) = soft(a, bw, bh) {
                            let k = gw * s / bw as f32;
                            lm.draw_pixmap(0, 0, sm.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity: strength, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, gx * s, gy * s), None);
                        }
                        // (the veil: the panel's colour, 62 % at the top to 92 % at the bottom)
                        let rows = (gh * s).ceil() as i32;
                        for i in 0..rows {
                            let f = i as f32 / rows.max(1) as f32;
                            let a = (0.62 + 0.30 * f) * strength;
                            Painter::pill_plain(&mut lm, gx * s, gy * s + i as f32, gw * s, 1.0, 0.0, crate::draw::c(card.0, card.1, card.2, (a * 255.0) as u8));
                        }
                    } else {
                        // (no cover: the tone's wash from the top, as before)
                        let fade = gh * 0.55;
                        for i in 0..(fade as i32) { Painter::pill_plain(&mut lm, gx * s, (gy + i as f32) * s, gw * s, s, 0.0, alpha(tone, 0.10 * (1.0 - i as f32 / fade))); }
                    }
                    // (the record's glow: round, in the tone, a little below it)
                    let (ccx, ccy) = ((tx + cs / 2.0) * s, (ty + cs / 2.0 + 6.0) * s);
                    for k in (1..=12).rev() {
                        let e = k as f32 * 2.2;
                        let r = (cs / 2.0 + e) * s;
                        Painter::pill_plain(&mut lm, ccx - r, ccy - r, 2.0 * r, 2.0 * r, if look.square { 20.0 * s } else { r }, alpha(tone, 0.10 / 12.0 * 1.6));
                    }
                    crate::joined::feather(&mut layer, s);
                    bm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), mask.as_ref());
                }
                (key.clone(), back)
            });
        }
        if let Some((_, back)) = b.as_ref() { over(pm.data_mut(), back.data()); }
    });
    // the record (or a square cover, square styles)
    staged(pm, k_in[0], ((tx - 30.0) * s, (ty - 30.0) * s, (tx + cs + 30.0) * s, (ty + cs + 36.0) * s), |pm| {
        let d = (cs * s).ceil();
        let key = format!("{art_id:?} {d} {:?} {card:?} {}", tone.to_color_u8(), look.square);
        COVER.with(|c| {
            let mut c = c.borrow_mut();
            if c.as_ref().is_none_or(|k| k.0 != key) {
                *c = record(v.art, d, look.square, 20.0 * s, tone, crate::draw::c(card.0, card.1, card.2, 255), text).map(|pic| (key.clone(), pic));
            }
            let at = ((tx * s).round() as i32, (ty * s).round() as i32);
            // (a record turns while the song plays, a turn every 8 s; a square cover stays still)
            let turn = if look.square { 0.0 } else {
                let (mut a, last) = TURN.with(|t| t.get());
                let now = std::time::Instant::now();
                if v.media.playing {
                    if let Some(l) = last { a = (a + now.duration_since(l).as_secs_f32().min(0.25) * 45.0) % 360.0; }
                    TURN.with(|t| t.set((a, Some(now))));
                } else { TURN.with(|t| t.set((a, None))); }
                a
            };
            let place = Transform::from_translate(at.0 as f32, at.1 as f32).pre_concat(Transform::from_rotate_at(turn, d / 2.0, d / 2.0));
            let quality = if turn == 0.0 { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
            // (a new song: the one before fades out as this one comes in)
            if k_track < 1.0 {
                TRACK.with(|t| if let Some(prev) = t.borrow().2.as_ref() { pm.draw_pixmap(0, 0, prev.as_ref(), &tiny_skia::PixmapPaint { opacity: 1.0 - k_track, quality, ..Default::default() }, place, None); });
            }
            if let Some((_, pic)) = c.as_ref() { pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { opacity: k_track, quality, ..Default::default() }, place, None); }
        });
        if v.art.is_none() { glyph(p, pm, "music_note", tx + cs / 2.0, ty + cs / 2.0, if look.square { 64.0 } else { 22.0 }, faint, s); }
    });
    let cx = tx + cs + 22.0;
    let cw = x0 + pw - 8.0 - cx;
    // the words and the chips (a new song's tint in over 400 ms)
    let wk = crate::digitfade::ease(k_words);
    staged(pm, k_in[1], (cx * s, ty * s, (x0 + pw) * s, (ty + 96.0) * s), |pm| {
        let title = cut(p, &v.media.title, 26.0 * s, 3, cw * s);
        p.text_k(pm, &title, cx * s, (ty + 17.0) * s, 26.0 * s, alpha(text, 0.35 + 0.65 * wk), 3);
        let artist = [v.media.artist.clone(), v.media.album.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let artist = cut(p, if artist.is_empty() { "Unknown artist" } else { &artist }, 15.0 * s, 0, cw * s);
        p.text_k(pm, &artist, cx * s, (ty + 46.0) * s, 15.0 * s, alpha(sub, 0.35 + 0.65 * wk), 0);
        let mut chx = cx;
        let chy = ty + 64.0;
        let out_name = v.sound.current().map(|d| d.desc.clone()).unwrap_or_else(|| "No output".into());
        for (n, (ic, t, more, hit)) in [("speaker", out_name, false, Hit::Output), ("graphic_eq", if v.player.name.is_empty() { "A player".into() } else { v.player.name.clone() }, v.player.count > 1, Hit::Player)].into_iter().enumerate() {
            let t = cut(p, &t, 12.0 * s, 0, 190.0 * s);
            let tw = p.width_k(&t, 12.0 * s, 0) / s;
            let w = 15.0 + 6.0 + tw + if more { 6.0 + 14.0 } else { 0.0 } + 20.0;
            let hk = mo.to(id("mchip", n), (v.hover == Some(&hit)) as u8 as f32, 150.0, OUT_CUBIC);
            Painter::pill(pm, chx * s, chy * s, w * s, 28.0 * s, 13.0 * s, alpha(text, 0.06 + 0.06 * hk));
            glyph(p, pm, ic, chx + 10.0 + 7.5, chy + 14.0, 15.0, sub, s);
            p.text_k(pm, &t, (chx + 10.0 + 21.0) * s, (chy + 14.0) * s, 12.0 * s, text, 0);
            if more { glyph(p, pm, "unfold_more", chx + 10.0 + 21.0 + tw + 6.0 + 7.0, chy + 14.0, 14.0, sub, s); }
            hits.push((chx, chy, w, 28.0, hit));
            chx += w + 6.0;
        }
    });
    // the seek line: the text column's width, the times at its two ends, the knob in the tone
    let mid = ty + cs - 28.0;
    let seek_mid = mid - 26.0 - 22.0;
    staged(pm, k_in[3], (cx * s, (seek_mid - 16.0) * s, (x0 + pw) * s, (seek_mid + 16.0) * s), |pm| {
        let frac = if v.media.len > 0.0 { (v.pos / v.media.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let lt = fmt(v.pos);
        let rt = if v.media.len > 0.0 { format!("-{}", fmt(v.media.len - v.pos)) } else { String::new() };
        // (the times' room as wide as the widest they'll be, so the line doesn't shift as they tick)
        let room = p.width_k(&format!("-{}", fmt(v.media.len.max(v.pos)).replace(|c: char| c.is_ascii_digit(), "0")), 11.0 * s, 0) / s + 10.0;
        p.text_k(pm, &lt, cx * s, seek_mid * s, 11.0 * s, sub, 0);
        if !rt.is_empty() { let rw = p.width_k(&rt, 11.0 * s, 0) / s; p.text_k(pm, &rt, (cx + cw - rw) * s, seek_mid * s, 11.0 * s, sub, 0); }
        let (lx, lw) = (cx + room, cw - 2.0 * room);
        let grow = mo.to(id("mknob", 0), if v.pressed == Some(&Hit::Seek) { 1.25 } else if v.hover == Some(&Hit::Seek) { 1.15 } else { 1.0 }, 150.0, OUT_BACK);
        crate::songline::slider(pm, crate::songline::Of::Shell, lx, seek_mid, lw, frac, s, tone, alpha(text, 0.13), grow);
        hits.push((lx, seek_mid - 12.0, lw, 24.0, Hit::Seek));
    });
    // the transport: quiet buttons in the text's colour, the play button a little bigger
    staged(pm, k_in[2], (cx * s, (mid - 34.0) * s, (x0 + pw) * s, (mid + 34.0) * s), |pm| {
        let row = [("shuffle", 34.0, Hit::Shuffle), ("skip_previous", 38.0, Hit::Prev), (if v.media.playing { "pause" } else { "play_arrow" }, 52.0, Hit::Play), ("skip_next", 38.0, Hit::Next),
            (if v.player.looping.as_deref() == Some("Track") { "repeat_one" } else { "repeat" }, 34.0, Hit::Repeat)];
        let gap = 14.0;
        let row_w: f32 = row.iter().map(|r| r.1).sum::<f32>() + gap * 4.0;
        let mut bx = cx + (cw - row_w) / 2.0;
        // (the play button's pop when it's pressed: from 1.10 back to its size)
        let pop = mo.to(id("mpop", 0), 1.0, 510.0, OUT_BACK);
        for (i, (ic, w, hit)) in row.into_iter().enumerate() {
            let hk = mo.to(id("mptr", i), (v.hover == Some(&hit)) as u8 as f32, 150.0, OUT_CUBIC);
            let pk = mo.to(id("mprs", i), (v.pressed == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
            let side = matches!(hit, Hit::Shuffle | Hit::Repeat);
            let k = (1.0 + 0.03 * hk) * (1.0 - 0.06 * pk) * if hit == Hit::Play { pop } else { 1.0 };
            let c0 = bx + w / 2.0;
            let d = w * k;
            let on = match hit { Hit::Shuffle => v.player.shuffle == Some(true), Hit::Repeat => v.player.looping.as_deref().is_some_and(|l| l != "None"), _ => false };
            let usable = match hit { Hit::Shuffle => v.player.shuffle.is_some(), Hit::Repeat => v.player.looping.is_some(), _ => true };
            if side {
                if hk > 0.004 { Painter::pill(pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, 13.0 * s, alpha(text, 0.08 * hk)); }
                glyph_f(p, pm, ic, c0, mid, 20.0 * k, if on { tone } else if usable { sub } else { faint }, s, false);
                if on { Painter::pill(pm, (c0 - 2.0) * s, (mid + d / 2.0 - 5.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, tone); }
            } else {
                let (fill, r) = if hit == Hit::Play { (0.12, 18.0) } else { (0.09, 13.0) };
                Painter::pill(pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, r * k * s, alpha(text, fill + 0.05 * hk));
                glyph_f(p, pm, ic, c0, mid, if hit == Hit::Play { 30.0 } else { 22.0 } * k, text, s, true);
            }
            hits.push((bx, mid - w / 2.0, w, w, hit));
            bx += w + gap;
        }
    });
    }
    // the tabs: pills, the one picked filled with the tone and gliding there
    let tby = top + TOP_H + 18.0;
    let (tbx, tbw) = (x0 + 8.0, pw - 16.0);
    staged(pm, k_in[4], (tbx * s, tby * s, (tbx + tbw) * s, (tby + 40.0) * s), |pm| {
        Painter::pill(pm, tbx * s, tby * s, tbw * s, 40.0 * s, 20.0 * s, alpha(text, 0.05));
        let seg = (tbw - 8.0) / TABS.len() as f32;
        let sx = tbx + 4.0 + seg * tab_pos;
        Painter::pill_plain(pm, sx * s, (tby + 4.0) * s, seg * s, 32.0 * s, 16.0 * s, tone);
        for (i, (ic, label)) in TABS.iter().enumerate() {
            // (how much of the highlight is under it now: its label turns as the highlight passes)
            let under = (1.0 - (tab_pos - i as f32).abs()).clamp(0.0, 1.0);
            let hk = mo.to(id("mtab", i), (v.hover == Some(&Hit::Tab(i)) && i != v.tab) as u8 as f32, 150.0, OUT_CUBIC);
            if hk > 0.004 { Painter::pill(pm, (tbx + 4.0 + seg * i as f32) * s, (tby + 4.0) * s, seg * s, 32.0 * s, 16.0 * s, alpha(text, 0.06 * hk)); }
            let col = crate::draw::lerp(sub, on_tone, under);
            let k = if i == v.tab { 3 } else { 0 };
            let lw = p.width_k(label, 13.0 * s, k) / s;
            let lx = tbx + 4.0 + seg * i as f32 + (seg - (17.0 + 7.0 + lw)) / 2.0;
            glyph_f(p, pm, ic, lx + 8.5, tby + 20.0, 17.0, col, s, i == v.tab);
            p.text_k(pm, label, (lx + 24.0) * s, (tby + 20.0) * s, 13.0 * s, col, k);
            hits.push((tbx + 4.0 + seg * i as f32, tby + 4.0, seg, 32.0, Hit::Tab(i)));
        }
    });
    // the tab's body
    let (bx0, by0, bw, bh) = (x0 + 10.0, tby + 40.0 + 14.0, pw - 20.0, TAB_H - 18.0);
    let card_fill = if light { crate::draw::c(0, 0, 0, 14) } else { crate::draw::c(0, 0, 0, 64) };
    // (a tab picked: its body slides in from that side, drawn by itself and laid in; the body
    // before isn't shown under it, the two ran through each other)
    let off = tab_pos - v.tab as f32;
    let k_body = k_in[5];
    let mut side = if off.abs() > 0.004 || k_body < 0.999 { crate::draw::scratch(pm.width(), pm.height()) } else { None };
    let whole = pm;
    let mut body = |pm: &mut PixmapMut| {
    match v.tab {
        0 => {
            let e = v.eq;
            toggle(p, pm, bx0, by0 + 1.0, e.enabled, s);
            hits.push((bx0, by0, 52.0, 34.0, Hit::EqToggle));
            p.text_k(pm, if e.enabled { "On" } else { "Off" }, (bx0 + 60.0) * s, (by0 + 17.0) * s, 13.0 * s, if e.enabled { text } else { sub }, 3);
            let mut px = bx0 + 60.0 + p.width_k("Off", 13.0 * s, 3) / s + 6.0 + 8.0;
            for (i, (name, _)) in PRESETS.iter().enumerate() {
                let on = e.preset == *name;
                let tw = p.width_k(name, 12.0 * s, if on { 3 } else { 0 }) / s;
                let w = tw + 24.0;
                if px + w > bx0 + bw { break; }
                let hk = mo.to(id("mpre", i), (v.hover == Some(&Hit::Preset(i))) as u8 as f32, 150.0, OUT_CUBIC);
                Painter::pill(pm, px * s, (by0 + 2.0) * s, w * s, 30.0 * s, 13.0 * s, if on { alpha(tone, 0.22) } else { alpha(text, 0.05 + 0.06 * hk) });
                p.text_k(pm, name, (px + 12.0) * s, (by0 + 17.0) * s, 12.0 * s, if on { text } else { sub }, if on { 3 } else { 0 });
                hits.push((px, by0 + 2.0, w, 30.0, Hit::Preset(i)));
                px += w + 6.0;
            }
            let ry = by0 + 34.0 + 18.0;
            let rh = bh - 34.0 - 18.0;
            let band_w = bw / 10.0;
            let track_h = rh - 36.0;
            let mid = ry + track_h / 2.0;
            let op = if e.enabled { 1.0 } else { 0.45 };
            let reach = eq_reach(track_h);
            // (the grid: +12, +6, 0, −6, −12 dB, faint; the middle one a little less so)
            for g in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
                let gy = mid - g / 12.0 * reach;
                Painter::pill_plain(pm, bx0 * s, (gy - 0.5) * s, bw * s, s, 0.0, alpha(text, if g == 0.0 { 0.09 } else { 0.04 }));
            }
            for i in 0..10 {
                let (set, g) = (e.gains[i], v.eq_shown[i]);
                let cxb = bx0 + band_w * i as f32 + band_w / 2.0;
                let pos = mid - (g / 12.0).clamp(-1.0, 1.0) * reach;
                Painter::pill_plain(pm, (cxb - 1.0) * s, ry * s, 2.0 * s, track_h * s, s, alpha(text, 0.08 * op));
                // (the fill from the middle to the knob, the tone fading towards the middle)
                let (y0, y1) = (pos.min(mid), pos.max(mid));
                if y1 - y0 > 0.5 {
                    let (from, to) = if pos < mid { (y1, y0) } else { (y0, y1) };
                    if let (Some(rect), Some(sh)) = (tiny_skia::Rect::from_xywh((cxb - 3.0) * s, y0 * s, 6.0 * s, (y1 - y0) * s),
                        tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, from * s), tiny_skia::Point::from_xy(0.0, to * s), vec![tiny_skia::GradientStop::new(0.0, alpha(tone, 0.30 * op)), tiny_skia::GradientStop::new(1.0, alpha(tone, op))], tiny_skia::SpreadMode::Pad, Transform::identity())) {
                        let mut paint = tiny_skia::Paint::default();
                        paint.shader = sh;
                        paint.anti_alias = true;
                        pm.fill_rect(rect, &paint, Transform::identity(), None);
                    }
                }
                let hk = mo.to(id("mband", i), (v.hover == Some(&Hit::Band(i)) || v.pressed == Some(&Hit::Band(i))) as u8 as f32, 150.0, OUT_BACK);
                let kd = 9.0 + 5.0 * hk;
                if hk > 0.01 { let hd = kd + 8.0; Painter::pill_plain(pm, (cxb - hd / 2.0) * s, (pos - hd / 2.0) * s, hd * s, hd * s, hd / 2.0 * s, alpha(tone, 0.22 * hk * op)); }
                Painter::pill_plain(pm, (cxb - kd / 2.0) * s, (pos - kd / 2.0) * s, kd * s, kd * s, kd / 2.0 * s, alpha(tone, op));
                let gt = format!("{}{}", if set > 0.0 { "+" } else { "" }, if set.fract() == 0.0 { format!("{}", set as i32) } else { format!("{set:.1}") });
                let gw = p.width_k(&gt, 10.0 * s, 3) / s;
                p.text_k(pm, &gt, (cxb - gw / 2.0) * s, (ry + track_h + 8.0 + 6.0) * s, 10.0 * s, alpha(if set == 0.0 { sub } else { text }, op), 3);
                let ft = if FREQS[i] >= 1000 { format!("{}k", FREQS[i] / 1000) } else { FREQS[i].to_string() };
                let fw = p.width_k(&ft, 9.0 * s, 0) / s;
                p.text_k(pm, &ft, (cxb - fw / 2.0) * s, (ry + track_h + 22.0 + 6.0) * s, 9.0 * s, alpha(text, 0.45 * op), 0);
                hits.push((bx0 + band_w * i as f32, ry, band_w, track_h, Hit::Band(i)));
            }
            // (it can't work here: the reason, over it, and the controls under it can't be pressed.
            // A click on the notice turned the equalizer on unseen, or saved another preset (#657))
            if !e.missing.is_empty() { hits.retain(|h| !matches!(h.4, Hit::EqToggle | Hit::Preset(_) | Hit::Band(_))); }
            if !e.missing.is_empty() {
                Painter::pill(pm, bx0 * s, by0 * s, bw * s, bh * s, 22.0 * s, alpha(p.colors.frame(), 0.92 / p.colors.see.max(0.01)));
                let (t1, t2) = if e.missing == "app" { ("The equalizer needs EasyEffects", "Install easyeffects; the equalizer runs through it.") }
                    else { ("The equalizer needs LSP's plugins as LV2", "EasyEffects is here, but its equalizer can't load without them, so it does nothing.") };
                let lines = crate::netpage::balanced(p, t2, 11.0 * s, (bw - 60.0) * s);
                let total = 34.0 + 8.0 + 17.0 + 8.0 + lines.len() as f32 * 14.5;
                let mut yy = by0 + (bh - total) / 2.0;
                glyph(p, pm, "equalizer", bx0 + bw / 2.0, yy + 17.0, 34.0, sub, s);
                yy += 42.0;
                let tw = p.width_k(t1, 13.0 * s, 5) / s;
                p.text_k(pm, t1, (bx0 + (bw - tw) / 2.0) * s, (yy + 8.5) * s, 13.0 * s, text, 5);
                yy += 25.0;
                for l in lines { let lw = p.width_k(&l, 11.0 * s, 0) / s; p.text_k(pm, &l, (bx0 + (bw - lw) / 2.0) * s, (yy + 7.25) * s, 11.0 * s, sub, 0); yy += 14.5; }
            }
        }
        1 => {
            // (each row a soft card: its name, its control, its value at the right)
            let (ch, gap) = (60.0, 12.0);
            let (lx, vw) = (bx0 + 112.0, 70.0);
            let cxr = bx0 + bw - 16.0;
            let mut y = by0;
            let row = |p: &mut Painter, pm: &mut PixmapMut, y: f32, label: &str| {
                Painter::pill(pm, bx0 * s, y * s, bw * s, ch * s, 16.0 * s, card_fill);
                p.text_k(pm, label, (bx0 + 18.0) * s, (y + ch / 2.0) * s, 13.0 * s, text, 3);
            };
            // the output: a chip with its own chevron, opening the list
            row(p, pm, y, "Output");
            let (ox, ow) = (lx, cxr - lx);
            let hk = mo.to(id("mout", 0), (v.hover == Some(&Hit::Output) || v.out_open) as u8 as f32, 150.0, OUT_CUBIC);
            Painter::pill(pm, ox * s, (y + 12.0) * s, ow * s, 36.0 * s, 12.0 * s, alpha(text, 0.05 + 0.05 * hk));
            let cur = v.sound.current().map(|d| d.desc.clone()).unwrap_or_else(|| "No output".into());
            glyph(p, pm, "speaker", ox + 20.0, y + 30.0, 17.0, sub, s);
            let ct = cut(p, &cur, 13.0 * s, 0, (ow - 74.0) * s);
            p.text_k(pm, &ct, (ox + 38.0) * s, (y + 30.0) * s, 13.0 * s, text, 0);
            glyph(p, pm, if v.out_open { "expand_less" } else { "expand_more" }, ox + ow - 20.0, y + 30.0, 20.0, sub, s);
            hits.push((ox, y + 12.0, ow, 36.0, Hit::Output));
            let list_y = y + 12.0 + 40.0;
            y += ch + gap;
            // the volume and the balance: the seek line's slider, their values at the right
            let vol = v.sound.current().map_or(0.0, |d| d.vol);
            let muted = v.sound.current().is_some_and(|d| d.muted);
            let bal_t = if v.balance.abs() < 0.02 { "Centre".to_string() } else { format!("{}% {}", (v.balance.abs() * 100.0).round(), if v.balance < 0.0 { "L" } else { "R" }) };
            for (n, (label, ic, frac, value, hit, icon_hit)) in [("Volume", if muted { "volume_off" } else { "volume_up" }, vol, if muted { "Muted".to_string() } else { format!("{} %", (vol * 100.0).round()) }, Hit::Volume, Hit::VolIcon),
                ("Balance", "balance", ((v.balance + 1.0) / 2.0) as f32, bal_t, Hit::Balance, Hit::BalIcon)].into_iter().enumerate() {
                row(p, pm, y, label);
                let my = y + ch / 2.0;
                let ihk = mo.to(id("micon", n), (v.hover == Some(&icon_hit)) as u8 as f32, 150.0, OUT_CUBIC);
                if ihk > 0.004 { Painter::pill(pm, (lx - 2.0) * s, (my - 15.0) * s, 30.0 * s, 30.0 * s, 13.0 * s, alpha(text, 0.08 * ihk)); }
                glyph(p, pm, ic, lx + 13.0, my, 18.0, if muted && n == 0 { faint } else { sub }, s);
                hits.push((lx - 2.0, my - 15.0, 30.0, 30.0, icon_hit));
                let (sx, sw) = (lx + 40.0, cxr - vw - lx - 40.0);
                let grow = mo.to(id("mknob", n + 1), if v.pressed == Some(&hit) { 1.25 } else if v.hover == Some(&hit) { 1.15 } else { 1.0 }, 150.0, OUT_BACK);
                // (the balance: from its middle, either way)
                if hit == Hit::Balance {
                    let fx = sx + sw * frac.clamp(0.0, 1.0);
                    let cxm = sx + sw / 2.0;
                    Painter::pill_plain(pm, sx * s, (my - 2.0) * s, sw * s, 4.0 * s, 2.0 * s, alpha(text, 0.13));
                    Painter::pill_plain(pm, (cxm - 1.0) * s, (my - 6.0) * s, 2.0 * s, 12.0 * s, s, alpha(text, 0.25));
                    if (fx - cxm).abs() > 0.5 { Painter::pill_plain(pm, fx.min(cxm) * s, (my - 2.0) * s, (fx - cxm).abs() * s, 4.0 * s, 2.0 * s, tone); }
                    let kd = 11.0 * grow;
                    let hd = kd + 8.0;
                    Painter::pill_plain(pm, (fx - hd / 2.0) * s, (my - hd / 2.0) * s, hd * s, hd * s, hd / 2.0 * s, alpha(tone, 0.22));
                    Painter::pill_plain(pm, (fx - kd / 2.0) * s, (my - kd / 2.0) * s, kd * s, kd * s, kd / 2.0 * s, tone);
                } else {
                    line_slider(pm, sx, my, sw, frac, s, if muted { faint } else { tone }, alpha(text, 0.13), grow);
                }
                hits.push((sx, y + 8.0, sw, ch - 16.0, hit));
                let tw = p.width_k(&value, 12.0 * s, 0) / s;
                p.text_k(pm, &value, (cxr - tw) * s, my * s, 12.0 * s, sub, 0);
                y += ch + gap;
            }
            // (the outputs' list over what's under it: the tone only on the one playing)
            if v.out_open {
                // (as many rows as fit above the window's bottom, the wheel bringing the rest: eight
                // outputs ran past it, the last ones out of reach (#661))
                let total = v.sound.sinks.len();
                let room = ((pm.height() as f32 / s - 10.0 - list_y - 8.0) / 36.0).floor().max(1.0) as usize;
                let shown = total.min(room);
                let first = OUT_FIRST.with(|c| { let max = total - shown; let f = c.get().0.min(max); c.set((f, max)); f });
                let lh = shown as f32 * 36.0 + 8.0;
                crate::cc::edged(pm, ox, list_y, ow, lh, 14.0, s, p.colors.frame(), alpha(text, 0.12));
                if total > shown {
                    // (where in the list this is: a thin bar at the right)
                    let track = lh - 16.0;
                    let th = (track * shown as f32 / total as f32).max(12.0);
                    let ty = list_y + 8.0 + (track - th) * first as f32 / (total - shown) as f32;
                    Painter::pill(pm, (ox + ow - 6.0) * s, ty * s, 3.0 * s, th * s, 1.5 * s, alpha(text, 0.25));
                }
                for (i, d) in v.sound.sinks.iter().enumerate().skip(first).take(shown) {
                    let ry = list_y + 4.0 + (i - first) as f32 * 36.0;
                    let on = Some(&d.name) == v.sound.sink.as_ref();
                    if on { Painter::pill(pm, (ox + 4.0) * s, ry * s, (ow - 8.0) * s, 36.0 * s, 12.0 * s, alpha(tone, 0.12)); }
                    else if v.hover == Some(&Hit::OutPick(i)) { Painter::pill(pm, (ox + 4.0) * s, ry * s, (ow - 8.0) * s, 36.0 * s, 12.0 * s, alpha(text, 0.06)); }
                    let t = cut(p, &d.desc, 13.0 * s, if on { 5 } else { 0 }, (ow - 60.0) * s);
                    p.text_k(pm, &t, (ox + 14.0) * s, (ry + 18.0) * s, 13.0 * s, text, if on { 5 } else { 0 });
                    if on { glyph(p, pm, "check", ox + ow - 24.0, ry + 18.0, 18.0, tone, s); }
                    hits.insert(0, (ox + 4.0, ry, ow - 8.0, 36.0, Hit::OutPick(i)));
                }
            }
        }
        2 => {
            // (every app playing sound: its icon and name, what it plays, its own volume)
            let (ch, gap) = (60.0, 12.0);
            let list = &v.sound.streams;
            if list.is_empty() {
                let t = "No app is playing sound right now";
                let tw = p.width_k(t, 13.0 * s, 0) / s;
                glyph(p, pm, "volume_off", bx0 + bw / 2.0, by0 + bh / 2.0 - 22.0, 28.0, faint, s);
                p.text_k(pm, t, (bx0 + (bw - tw) / 2.0) * s, (by0 + bh / 2.0 + 14.0) * s, 13.0 * s, sub, 0);
            } else {
                // (as many rows as the body holds, the wheel bringing the rest)
                let room = (((bh + gap) / (ch + gap)).floor() as usize).max(1);
                let shown = list.len().min(room);
                let first = APP_FIRST.with(|c| { let max = list.len() - shown; let f = c.get().0.min(max); c.set((f, max)); f });
                // (more than fit: the rows leave room at the right for the bar that says where you are)
                let rw = if list.len() > shown { bw - 12.0 } else { bw };
                let cxr = bx0 + rw - 16.0;
                let (lx, vw) = (bx0 + 200.0, 52.0);
                for (n, st) in list.iter().enumerate().skip(first).take(shown) {
                    let y = by0 + (n - first) as f32 * (ch + gap);
                    let my = y + ch / 2.0;
                    Painter::pill(pm, bx0 * s, y * s, rw * s, ch * s, 16.0 * s, card_fill);
                    // (its own icon, else a sound wave)
                    let ip = (26.0 * s).round() as u32;
                    match (!st.icon.is_empty()).then(|| crate::dock::icon_by_id(&st.icon, ip)).flatten() {
                        Some(ic) => pm.draw_pixmap(((bx0 + 16.0) * s).round() as i32, ((my - 13.0) * s).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None),
                        None => glyph(p, pm, "graphic_eq", bx0 + 29.0, my, 20.0, sub, s),
                    }
                    let tx = bx0 + 52.0;
                    let room = (lx - 12.0 - tx) * s;
                    let name = cut(p, &st.app, 13.0 * s, 3, room);
                    if st.media.is_empty() || st.media == st.app { p.text_k(pm, &name, tx * s, my * s, 13.0 * s, text, 3); }
                    else {
                        p.text_k(pm, &name, tx * s, (my - 8.0) * s, 13.0 * s, text, 3);
                        let what = cut(p, &st.media, 11.0 * s, 0, room);
                        p.text_k(pm, &what, tx * s, (my + 10.0) * s, 11.0 * s, sub, 0);
                    }
                    // (its mute: the speaker before the slider)
                    let (mute, vol) = (Hit::AppMute(st.index), Hit::AppVol(st.index));
                    let ihk = mo.to(id("mapic", n), (v.hover == Some(&mute)) as u8 as f32, 150.0, OUT_CUBIC);
                    if ihk > 0.004 { Painter::pill(pm, (lx - 2.0) * s, (my - 15.0) * s, 30.0 * s, 30.0 * s, 13.0 * s, alpha(text, 0.08 * ihk)); }
                    glyph(p, pm, if st.muted { "volume_off" } else { "volume_up" }, lx + 13.0, my, 18.0, if st.muted { faint } else { sub }, s);
                    hits.push((lx - 2.0, my - 15.0, 30.0, 30.0, mute));
                    let (sx, sw) = (lx + 40.0, cxr - vw - lx - 40.0);
                    let grow = mo.to(id("mapknob", n), if v.pressed == Some(&vol) { 1.25 } else if v.hover == Some(&vol) { 1.15 } else { 1.0 }, 150.0, OUT_BACK);
                    line_slider(pm, sx, my, sw, st.vol.clamp(0.0, 1.0), s, if st.muted { faint } else { tone }, alpha(text, 0.13), grow);
                    hits.push((sx, y + 8.0, sw, ch - 16.0, vol));
                    let value = if st.muted { "Muted".to_string() } else { format!("{} %", (st.vol * 100.0).round()) };
                    let tw = p.width_k(&value, 12.0 * s, 0) / s;
                    p.text_k(pm, &value, (cxr - tw) * s, my * s, 12.0 * s, sub, 0);
                }
                if list.len() > shown {
                    // (where in the list this is: a thin bar at the right)
                    let track = shown as f32 * (ch + gap) - gap;
                    let th = (track * shown as f32 / list.len() as f32).max(16.0);
                    let ty = by0 + (track - th) * first as f32 / (list.len() - shown) as f32;
                    Painter::pill(pm, (bx0 + bw - 4.0) * s, ty * s, 3.0 * s, th * s, 1.5 * s, alpha(text, 0.25));
                }
            }
        }
        _ => {
            let l = v.lyrics;
            if !l.lines.is_empty() {
                let set = crate::settings::current();
                let masked = set["lyrics"]["look"].as_str() == Some("mask");
                let (tr_on, to) = crate::lyrtrans::tab(&set);
                // (its look and the translation, on a row of their own over the words)
                lyrics_row(p, pm, &mut mo, (bx0, by0, bw), s, v, (masked, tr_on, &to, crate::lyrtrans::local(&set)), (tone, text, sub), hits);
                let (ly0, lh) = (by0 + 38.0, bh - 38.0);
                if LANGS.with(|c| c.get()) { languages(p, pm, &mut mo, (bx0, ly0 + 4.0, bw, lh - 4.0), s, v, set["lyrics"]["translateTo"].as_str().unwrap_or("auto"), (tone, text), hits); }
                else {
                    let tr = l.tr.iter().find(|t| t.lang == to).map(|t| (t, tr_on));
                    let at = v.pos as f32;
                    let area = (bx0 * s, ly0 * s, bw * s, lh * s);
                    let moving = if masked {
                        let k = crate::lyrmask::Look { id: crate::lyrmask::TAB, x: (bx0 + 4.0) * s, y: area.1, w: (bw - 8.0) * s, h: area.3, s, big: 34.0 * s, near: 18.0 * s, around: 2, gap: 14.0 * s, align: 0, fade: 40.0 * s,
                            sung: tone, ink: text, before: 0.38, after: 0.38, far: 0.24, tr_sung: 0.84, shade: false, steady: true, vignette: false };
                        crate::lyrmask::mask(p, pm, &k, l, at, v.media.playing, tr)
                    } else { crate::lyrmask::list(p, pm, area, s, l, at, v.media.playing, tone, text, tr) };
                    if moving { mo.moving = true; }
                }
            } else {
                let loading = l.state == crate::lyrics::State::Loading;
                // (words with no times: all of them, line by line, the wheel scrolling them. Only
                // the first eight showed, joined by slashes, the rest out of reach (#156))
                let lines: Vec<String> = if loading { crate::netpage::balanced(p, "Looking for lyrics…", 15.0 * s, bw * s) }
                    else if !l.plain.is_empty() { l.plain.lines().flat_map(|ln| if ln.trim().is_empty() { vec![String::new()] } else { crate::netpage::balanced(p, ln.trim(), 15.0 * s, bw * s) }).collect() }
                    else { crate::netpage::balanced(p, if crate::net::off() { "No lyrics: internet lookups are off" } else { "No lyrics found for this song" }, 15.0 * s, bw * s) };
                let show_button = !loading && l.state != crate::lyrics::State::None;
                let total = 40.0 + 10.0 + lines.len() as f32 * 20.0 + if show_button { 10.0 + 40.0 } else { 0.0 };
                let over = (total + 24.0 - bh).max(0.0);
                let off = PLAIN_SCROLL.with(|c| { let mut st = c.borrow_mut(); if st.2 != l.key { *st = (0.0, 0.0, l.key.clone()); } st.1 = over; st.0 = st.0.clamp(0.0, over); st.0 });
                let mut y = if over > 0.0 { by0 + 12.0 - off } else { by0 + (bh - total) / 2.0 };
                let mut paint = |pm: &mut PixmapMut, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
                glyph(p, pm, if loading { "progress_activity" } else { "lyrics" }, bx0 + bw / 2.0, y + 20.0, 40.0, faint, s);
                y += 50.0;
                for line in lines { let lw = p.width_k(&line, 15.0 * s, 0) / s; p.text_k(pm, &line, (bx0 + (bw - lw) / 2.0) * s, (y + 10.0) * s, 15.0 * s, if l.plain.is_empty() { sub } else { text }, 0); y += 20.0; }
                if show_button {
                    y += 10.0;
                    let label = "Pick a lyrics file";
                    let lw = p.width_k(label, 13.0 * s, 5) / s;
                    let bwid = (18.0 + 6.0 + lw + 32.0).max(96.0);
                    let bxx = bx0 + (bw - bwid) / 2.0;
                    let hk = mo.to(id("mpick", 0), (v.hover == Some(&Hit::PickLyrics)) as u8 as f32, 150.0, OUT_CUBIC);
                    Painter::pill(pm, bxx * s, y * s, bwid * s, 40.0 * s, 14.0 * s, crate::draw::lerp(control, alpha(text, 0.2), 0.3 * hk));
                    let ix = bxx + (bwid - (18.0 + 6.0 + lw)) / 2.0;
                    glyph(p, pm, "folder_open", ix + 9.0, y + 20.0, 18.0, text, s);
                    p.text_k(pm, label, (ix + 24.0) * s, (y + 20.0) * s, 13.0 * s, text, 5);
                    if y >= by0 && y + 40.0 <= by0 + bh { hits.push((bxx, y, bwid, 40.0, Hit::PickLyrics)); }
                }
                };
                match crate::draw::scratch(pm.width(), pm.height()).filter(|_| over > 0.0) {
                    Some(mut layer) => { paint(&mut layer.as_mut(), hits); crate::draw::blit_clip(pm, &layer, 0.0, by0 * s, pm.width() as f32, bh * s); }
                    None => paint(pm, hits),
                }
            }
        }
    }
    };
    match side.as_mut() { Some(t) => body(&mut t.as_mut()), None => body(whole) }
    let _ = ch_px;
    if let Some(t) = &side { crate::draw::blit_shift(whole, t, (x0 * s, (by0 - 6.0) * s, (x0 + pw) * s, whole.height() as f32), -off * 28.0 * s, (1.0 - off.abs().min(1.0)) * k_body); }
}

thread_local! {
    /// the Lyrics tab shows the languages to translate to, in the words' place
    static LANGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// the languages shown or put away; true: they were shown
pub fn lyr_langs(on: bool) -> bool { LANGS.with(|c| c.replace(on)) }

/// the row over the lyrics: List or Mask at the left; the translation's switch and language at the
/// right, what it does with the words said beside it
#[allow(clippy::too_many_arguments)]
fn lyrics_row(p: &mut Painter, pm: &mut PixmapMut, mo: &mut crate::draw::Motion, (x, y, w): (f32, f32, f32), s: f32, v: &View, (masked, on, to, local): (bool, bool, &str, bool), (tone, text, sub): (Color, Color, Color), hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{mid as id, OUT_CUBIC};
    let mut chip = |p: &mut Painter, pm: &mut PixmapMut, n: usize, x: f32, icon: Option<&str>, label: &str, on: bool, more: bool, hit: Hit| -> f32 {
        let k = if on { 3 } else { 0 };
        let tw = p.width_k(label, 12.0 * s, k) / s;
        let cw = tw + 24.0 + if icon.is_some() { 21.0 } else { 0.0 } + if more { 18.0 } else { 0.0 };
        let hk = mo.to(id("mlyr", n), (v.hover == Some(&hit)) as u8 as f32, 150.0, OUT_CUBIC);
        let ok = mo.to(id("mlyron", n), on as u8 as f32, 180.0, OUT_CUBIC);
        Painter::pill(pm, x * s, (y + 2.0) * s, cw * s, 30.0 * s, 13.0 * s, crate::draw::lerp(alpha(text, 0.05 + 0.06 * hk), alpha(tone, 0.22 + 0.05 * hk), ok));
        let col = if on { text } else { sub };
        let mut tx = x + 12.0;
        if let Some(ic) = icon { glyph(p, pm, ic, tx + 7.5, y + 17.0, 15.0, if on { tone } else { sub }, s); tx += 21.0; }
        p.text_k(pm, label, tx * s, (y + 17.0) * s, 12.0 * s, col, k);
        if more { glyph(p, pm, "expand_more", tx + tw + 11.0, y + 17.0, 15.0, sub, s); }
        hits.push((x, y + 2.0, cw, 30.0, hit));
        cw
    };
    let mut lx = x;
    lx += chip(p, pm, 0, lx, None, "List", !masked, false, Hit::LyrLook(false)) + 6.0;
    lx += chip(p, pm, 1, lx, None, "Mask", masked, false, Hit::LyrLook(true)) + 16.0;
    // (from the right: the language, then the switch)
    let name = crate::translate::name(to);
    let nw = p.width_k(&name, 12.0 * s, 0) / s + 24.0 + 18.0;
    let tw = p.width_k("Translation", 12.0 * s, if on { 3 } else { 0 }) / s + 24.0 + 21.0;
    let rx = x + w - nw;
    chip(p, pm, 3, rx, None, &name, false, true, Hit::LyrLangs);
    let tx = rx - 6.0 - tw;
    chip(p, pm, 2, tx, Some("translate"), "Translation", on, false, Hit::LyrTranslate);
    let note = if local { "Translated by Ollama, on this PC" } else { "Translation sends the words to Google's translator" };
    let room = tx - 12.0 - lx;
    if room < 60.0 { return; }
    // (on two short rows when it's long in this language)
    let lines = crate::netpage::balanced(p, note, 10.5 * s, room * s);
    let n = lines.len().min(3) as f32;
    for (i, t) in lines.iter().take(3).enumerate() {
        let lw = p.width_k(t, 10.5 * s, 0) / s;
        p.text_k(pm, t, (tx - 12.0 - lw) * s, (y + 17.0 + (i as f32 - (n - 1.0) / 2.0) * 13.0) * s, 10.5 * s, alpha(text, 0.55), 0);
    }
}

/// the languages, six to a row, in the lyrics' place: the shell's own first
#[allow(clippy::too_many_arguments)]
fn languages(p: &mut Painter, pm: &mut PixmapMut, mo: &mut crate::draw::Motion, (x, y, w, h): (f32, f32, f32, f32), s: f32, v: &View, now: &str, (tone, text): (Color, Color), hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{mid as id, OUT_CUBIC};
    let n = crate::translate::TO.len() + 1;
    let (cols, gap) = (6usize, 6.0);
    let rows = n.div_ceil(cols) as f32;
    let (cw, ch) = ((w - gap * (cols as f32 - 1.0)) / cols as f32, ((h - gap * (rows - 1.0)) / rows).min(34.0));
    let mine = crate::translate::TO.iter().position(|l| l.0 == now).map_or(0, |i| i + 1);
    for i in 0..n {
        let (cx, cy) = (x + (i % cols) as f32 * (cw + gap), y + (i / cols) as f32 * (ch + gap));
        let on = i == mine;
        let hk = mo.to(id("mlang", i), (v.hover == Some(&Hit::LyrLang(i))) as u8 as f32, 150.0, OUT_CUBIC);
        Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, 11.0 * s, if on { alpha(tone, 0.22) } else { alpha(text, 0.05 + 0.06 * hk) });
        let name = if i == 0 { crate::i18n::tr("Automatic") } else { crate::translate::TO[i - 1].1 };
        let k = if on { 3 } else { 0 };
        let name = p.fit(name, 12.0 * s, k, (cw - 12.0) * s);
        let tw = p.width_k(&name, 12.0 * s, k) / s;
        p.text_k(pm, &name, (cx + (cw - tw) / 2.0) * s, (cy + ch / 2.0) * s, 12.0 * s, text, k);
        hits.push((cx, cy, cw, ch, Hit::LyrLang(i)));
    }
}

#[cfg(test)]
mod ee_flatpak_test {
    #[test]
    fn flatpak_found_only_without_a_program() {
        let d = std::env::temp_dir().join(format!("eefp-{}", std::process::id()));
        let (home, bin, sys) = (d.join("home"), d.join("bin"), d.join("sys"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&bin).unwrap(); std::fs::create_dir_all(&sys).unwrap();
        let (h, b, s) = (home.to_str().unwrap(), bin.to_str().unwrap(), sys.to_str().unwrap());
        assert!(!super::ee_flatpak_in(h, b, s), "nothing installed");
        std::fs::create_dir_all(sys.join("app/com.github.wwmm.easyeffects/current")).unwrap();
        assert!(super::ee_flatpak_in(h, b, s), "system Flatpak");
        std::fs::write(bin.join("easyeffects"), "").unwrap();
        assert!(!super::ee_flatpak_in(h, b, s), "a program on PATH comes first");
        std::fs::remove_file(bin.join("easyeffects")).unwrap();
        std::fs::remove_dir_all(sys.join("app")).unwrap();
        std::fs::create_dir_all(home.join(".local/share/flatpak/app/com.github.wwmm.easyeffects/current")).unwrap();
        assert!(super::ee_flatpak_in(h, b, s), "user Flatpak");
        assert!(super::ee_presets(true).ends_with("/.var/app/com.github.wwmm.easyeffects/data/easyeffects/output"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// the real send, for the sandboxed EasyEffects test (MONO_EQ="1 6,5,4,…": on + gains)
#[cfg(test)]
mod eq_live_test {
    #[test]
    #[ignore]
    fn eq_send_live() {
        let a = std::env::var("MONO_EQ").expect("MONO_EQ");
        let (on, g) = a.split_once(' ').unwrap();
        let mut gains = [0.0f32; 10];
        for (i, x) in g.split(',').enumerate() { gains[i] = x.parse().unwrap(); }
        super::eq_send(&super::Eq { gains, preset: "Custom".into(), enabled: on == "1", missing: String::new() });
        std::thread::sleep(std::time::Duration::from_millis(100));
        while super::EQ_NEXT.lock().unwrap().1 { std::thread::sleep(std::time::Duration::from_millis(50)); }
    }
}

#[cfg(test)]
mod over_test {
    /// one picture laid over another as tiny-skia lays it: the kept backdrop looks as the one
    /// drawn straight onto the panel did
    #[test]
    fn laid_over_as_drawn() {
        use tiny_skia::*;
        let mut a = Pixmap::new(8, 8).unwrap();
        a.fill(Color::from_rgba8(20, 60, 200, 190));
        let mut top = Pixmap::new(8, 8).unwrap();
        for (i, px) in top.pixels_mut().iter_mut().enumerate() { *px = ColorU8::from_rgba((i * 3) as u8, 90, (255 - i * 2) as u8, (i * 4) as u8).premultiply(); }
        let mut b = a.clone();
        a.as_mut().draw_pixmap(0, 0, top.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        super::over(b.data_mut(), top.data());
        for (x, y) in a.data().iter().zip(b.data()) { assert!((*x as i32 - *y as i32).abs() <= 1, "{x} {y}"); }
    }
}

/// the whole page drawn offscreen, the pointer on each control in turn: the page's own clock (the
/// control center's Motion) asked for while the page draws, no borrow of it left held (#45)
#[cfg(test)]
mod draw_test {
    use super::*;
    /// a cover of rows of colours (true r, g, b), as the page gets it (B, G, R in the buffer)
    fn rows(rows: &[((u8, u8, u8), u32)]) -> tiny_skia::Pixmap {
        let h: u32 = rows.iter().map(|r| r.1).sum();
        let mut pm = tiny_skia::Pixmap::new(70, h).unwrap();
        let mut y = 0;
        for ((r, g, b), n) in rows {
            pm.fill_rect(tiny_skia::Rect::from_xywh(0.0, y as f32, 70.0, *n as f32).unwrap(), &{ let mut p = tiny_skia::Paint::default(); p.set_color_rgba8(*b, *g, *r, 255); p.anti_alias = false; p }, tiny_skia::Transform::identity(), None);
            y += n;
        }
        pm
    }

    #[test]
    fn the_covers_colour_is_where_most_of_its_colour_is() {
        let accent = Color::from_rgba8(210, 210, 210, 255);
        // (the shell's colours are kept as the screen's buffer has them, blue first: read back as r, g, b)
        let rgb = |t: Color| (t.blue(), t.green(), t.red());
        // a grey photo with a lens flare: a row of vivid green in seventy
        let flare = rows(&[((120, 120, 120), 40), ((30, 220, 90), 1), ((90, 90, 90), 29)]);
        assert_eq!(super::tone(Some(&flare), accent), accent, "a few coloured pixels aren't the cover's colour");
        // a pale blue sky over grey, the same flare in it: the sky's blue, not the flare's green
        let sky = rows(&[((150, 175, 215), 14), ((30, 220, 90), 1), ((110, 110, 110), 55)]);
        let (r, g, b) = rgb(super::tone(Some(&sky), accent));
        assert!(b > g && g > r, "blue: {r} {g} {b}");
        // a yellow sleeve with a small blue picture on it: yellow
        let sleeve = rows(&[((240, 225, 120), 60), ((40, 80, 230), 6), ((240, 225, 120), 4)]);
        let (r, g, b) = rgb(super::tone(Some(&sleeve), accent));
        assert!(r > b && g > b, "yellow: {r} {g} {b}");
        // one colour all over: that one
        let red = rows(&[((200, 40, 50), 70)]);
        let (r, g, b) = rgb(super::tone(Some(&red), accent));
        assert!(r > g * 2.0 && r > b * 2.0, "red: {r} {g} {b}");
        // (a real cover, to look at: MONO_COVER=/path/to/cover.jpg)
        if let Ok(f) = std::env::var("MONO_COVER") {
            let (r, g, b) = rgb(super::tone(crate::widgets::art(&f, 240).as_ref(), accent));
            eprintln!("cover tone: {} {} {}", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
        }
        // no cover: the accent
        assert_eq!(super::tone(None, accent), accent);
    }

    #[test]
    fn the_apps_tab_lists_each_app() {
        let mut p = crate::draw::Painter::new();
        let mut pix = Pixmap::new(742, 640).unwrap();
        let media = crate::widgets::Media { playing: true, title: "A song".into(), artist: "Someone".into(), len: 200.0, ..Default::default() };
        let st = |index: u32, app: &str, media: &str, vol: f32, muted: bool| crate::sound::Stream { index, app: app.into(), media: media.into(), vol, muted, icon: app.to_lowercase() };
        let sound = crate::sound::Data { streams: vec![st(5, "Firefox", "A video", 0.8, false), st(9, "Lab Music", "The Rumbling", 0.55, false), st(12, "Discord", "", 0.3, true), st(14, "osu!", "osu!", 1.0, false), st(20, "Steam", "", 0.4, false)], ..Default::default() };
        let (player, eq, lyrics) = (Player::default(), Eq::default(), crate::lyrics::Lyrics::default());
        let motion = std::cell::RefCell::new(crate::draw::Motion::default());
        let v = View { media: &media, pos: 40.0, art: None, tone: Color::from_rgba8(200, 60, 90, 255), player: &player, sound: &sound, eq: &eq, eq_shown: [0.0; 10],
            tab: 2, lyrics: &lyrics, line: None, balance: 0.0, out_open: false, hover: None, pressed: None, motion: &motion, visit: 0 };
        let mut hits = Vec::new();
        // (its parts come in one after another: drawn till they're there)
        for _ in 0..40 { hits.clear(); pix.fill(Color::from_rgba8(30, 24, 28, 255)); draw(&mut p, &mut pix.as_mut(), 0.0, 1.0, (742.0, 640.0), &v, &mut hits, 2.0); std::thread::sleep(std::time::Duration::from_millis(25)); }
        assert!(hits.iter().any(|x| x.4 == Hit::AppVol(5)) && hits.iter().any(|x| x.4 == Hit::AppMute(12)));
        assert!(hits.iter().any(|x| x.4 == Hit::Tab(3)), "four tabs");
        if let Ok(out) = std::env::var("MP_SHOT") { pix.save_png(out).unwrap(); }
    }

    #[test]
    fn page_draws_with_hovers() {
        let mut p = crate::draw::Painter::new();
        let mut pix = Pixmap::new(742, 640).unwrap();
        let media = crate::widgets::Media { playing: true, title: "A song".into(), artist: "Someone".into(), len: 200.0, ..Default::default() };
        let (player, sound, eq, lyrics) = (Player::default(), crate::sound::Data::default(), Eq::default(), crate::lyrics::Lyrics::default());
        let motion = std::cell::RefCell::new(crate::draw::Motion::default());
        for h in [None, Some(Hit::Play), Some(Hit::Next), Some(Hit::Shuffle)] {
            for tab in 0..4 {
                let v = View { media: &media, pos: 40.0, art: None, tone: Color::from_rgba8(200, 120, 140, 255), player: &player, sound: &sound, eq: &eq, eq_shown: [0.0; 10],
                    tab, lyrics: &lyrics, line: None, balance: 0.0, out_open: false, hover: h.as_ref(), pressed: None, motion: &motion, visit: 0 };
                let mut hits = Vec::new();
                draw(&mut p, &mut pix.as_mut(), 0.0, 1.0, (742.0, 640.0), &v, &mut hits, tab as f32);
                assert!(hits.iter().any(|x| x.4 == Hit::Play), "the play button's there");
                assert!(motion.try_borrow_mut().is_ok(), "the clock let go after the page");
            }
        }
    }
}
