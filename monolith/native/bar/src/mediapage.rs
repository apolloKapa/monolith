//! The Media page (hub/MediaPage.qml): the song over a wash of its cover (tinted with the cover's
//! colour), its cover, title, artist and album, the output and the player, the seek line, the
//! controls; then Equaliser (EasyEffects, written as the shell writes it), Audio (the output, the
//! volume, the balance) and Lyrics.

use std::process::Command;

use tiny_skia::{Color, Pixmap, PixmapMut, Transform};

use crate::cc::{glyph, glyph_f, toggle, wavy};
use crate::draw::Painter;

pub const W: u32 = (720.0 + 2.0 * 11.0) as u32 + 1;
const TOP_H: f32 = 210.0;
const TAB_H: f32 = 290.0;

/// (the same with nothing playing: the tabs are there either way)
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
    crate::settings::write("eq.gains", serde_json::json!(e.gains.iter().map(|g| *g as f64).collect::<Vec<_>>()));
    crate::settings::write("eq.preset", e.preset.clone().into());
    crate::settings::write("eq.enabled", e.enabled.into());
    eq_send(e);
}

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
        if std::fs::write(&file, &text).is_err() { continue; }
        // (running: told over its own socket, as its "-l" does: at once, no program started)
        // (turned on: EasyEffects' own bypass off too. It's kept between its runs, so one switched
        // on in its window or tray made this switch do nothing you could hear)
        // (one line a connection: EasyEffects 7 read a single message from each)
        if eq_tell("load_preset:output:monolith\n") { if on { eq_tell("global_bypass:0\n"); } std::thread::sleep(std::time::Duration::from_millis(40)); continue; }
        let ee = if flatpak { format!("flatpak run --command=easyeffects {EE_ID}") } else { "easyeffects".into() };
        let unbypass = if on { format!("; {ee} -b 2 >/dev/null 2>&1") } else { String::new() };
        let _ = Command::new("sh").args(["-c", &format!("pgrep -x easyeffects >/dev/null || setsid -f {ee} --service-mode >/dev/null 2>&1; for i in $(seq 1 30); do pactl list short sinks 2>/dev/null | grep -q easyeffects_sink && {{ [ $i -gt 1 ] && sleep 0.5; {ee} -l monolith{unbypass}; exit 0; }}; sleep 0.5; done; exit 1")]).status();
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
    let o = |a: &[&str]| Command::new("playerctl").args(a).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let bus = o(&["metadata", "--format", "{{playerInstance}}"]).unwrap_or_default();
    // (its own name for itself, MPRIS's Identity, else the bus name)
    let identity = (!bus.is_empty()).then(|| Command::new("busctl").args(["--user", "get-property", &format!("org.mpris.MediaPlayer2.{bus}"), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2", "Identity"]).output().ok()).flatten()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("s ").trim_matches('"').to_string()).filter(|x| !x.is_empty());
    let mut c = bus.chars();
    Player { name: identity.unwrap_or_else(|| c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()), shuffle: o(&["shuffle"]).map(|s| s == "On"), looping: o(&["loop"]), count: o(&["-l"]).map_or(0, |l| l.lines().count()) }
}

/// the cover's colour (its most colourful bright pixel group; grey covers: the accent)
pub fn tone(art: Option<&Pixmap>, accent: Color) -> Color {
    let Some(a) = art else { return accent };
    let (mut best, mut score) = (None, -1.0f32);
    for px in a.pixels().iter().step_by(7) {
        let c = px.demultiply();
        // (the buffer's colours are B, G, R)
        let (r, g, b) = (c.blue() as f32 / 255.0, c.green() as f32 / 255.0, c.red() as f32 / 255.0);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        let sc = sat * (0.35 + mx);
        if mx > 0.25 && sc > score { score = sc; best = Some((r, g, b, sat, mx)); }
    }
    let Some((r, g, b, sat, v)) = best.filter(|b| b.3 >= 0.18) else { return accent };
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
pub fn forget() { BACK.with(|b| *b.borrow_mut() = None); COVER.with(|c| *c.borrow_mut() = None); }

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
fn fmt(s: f64) -> String { let s = s.max(0.0) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Tab(usize), Shuffle, Prev, Play, Next, Repeat, Seek, Output, Player, EqToggle, Preset(usize), Band(usize), OutPick(usize), Volume, VolIcon, Balance, BalIcon, PickLyrics }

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
    pub levels: &'a [f32],
    pub balance: f64,
    pub out_open: bool,
    pub hover: Option<&'a Hit>,
}

/// the page from `top`, its backdrop on the panel `(pw, ph)`; returns its controls
/// `tab_pos`: where the tabs' highlight is now, in tabs (it glides to the one picked)
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, panel: (f32, f32), v: &View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, tab_pos: f32) {
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let tone = v.tone;
    let on_tone = { let l = (tone.red().max(tone.green()).max(tone.blue()) + tone.red().min(tone.green()).min(tone.blue())) / 2.0; if l > 0.6 { crate::draw::c(0x15, 0x16, 0x1a, 255) } else { crate::draw::c(255, 255, 255, 255) } };
    let x0 = 11.0;
    let pw = panel.0 - 22.0;
    // (nothing playing: the message where the song would be; the tabs under it stay, the equaliser
    // and the output don't need a song. They were hidden, and Mod+V had nothing to show)
    let idle = v.media.title.is_empty();
    if idle {
        let lines = crate::netpage::balanced(p, "Play something in any app (a music player, a browser, a video) and it shows up here", 13.0 * s, (pw - 64.0) * s);
        let total = 72.0 + 10.0 + 27.0 + 8.0 + lines.len() as f32 * 17.0;
        let mut y = top + (TOP_H + 8.0 - total) / 2.0;
        let cx = x0 + pw / 2.0;
        // (the Fluid style: the message on a big soft bubble of its own)
        if crate::draw::look().blobs {
            let a = p.colors.accent;
            let bw = pw - 40.0;
            Painter::pill(pm, (cx - bw / 2.0) * s, (y - 16.0) * s, bw * s, (total + 32.0) * s, 40.0 * s, tiny_skia::Color::from_rgba(a.red(), a.green(), a.blue(), 0.07).unwrap_or(a));
        }
        Painter::pill(pm, (cx - 36.0) * s, y * s, 72.0 * s, 72.0 * s, 18.0 * s, container);
        glyph(p, pm, "music_off", cx, y + 36.0, 36.0, sub, s);
        y += 72.0 + 10.0;
        let t = "Nothing is playing";
        let tw = p.width_k(t, 20.0 * s, 5) / s;
        p.text_k(pm, t, (cx - tw / 2.0) * s, (y + 13.5) * s, 20.0 * s, text, 5);
        y += 27.0 + 8.0;
        for l in lines { let lw = p.width_k(&l, 13.0 * s, 0) / s; p.text_k(pm, &l, (cx - lw / 2.0) * s, (y + 8.5) * s, 13.0 * s, sub, 0); y += 17.0; }
    }
    let cut = |p: &mut Painter, t: &str, px: f32, k: u8, room: f32| { let mut x = t.to_string(); if p.width_k(&x, px, k) <= room { return x; } while p.width_k(&format!("{x}…"), px, k) > room && x.chars().count() > 1 { x.pop(); } format!("{x}…") };
    if !idle {
    // the wash: the tone fading down from the top
    // (kept from one picture to the next: both were made anew with every picture, the 24 px
    // cover stretched over the whole menu and a second picture the menu's size for the tone,
    // 8 of the 12 ms a picture of this menu took with a song playing. Now they're made when the
    // cover, the menu's size or the colours change, and laid over the panel as they are)
    let (gx, gy, gw, gh) = (x0 - 4.0, top - 4.0, pw + 8.0, page_h(true) + 8.0);
    let art_id = v.art.map(|a| (a.data().as_ptr() as usize, a.width(), a.height()));
    let key = format!("{art_id:?} {} {} {panel:?} {s} {top} {:?} {:?} {:?}", pm.width(), pm.height(), tone.to_color_u8(), v.media.title, v.media.album);
    BACK.with(|b| {
        let mut b = b.borrow_mut();
        if b.as_ref().is_none_or(|k| k.0 != key) {
            *b = Pixmap::new(pm.width(), pm.height()).map(|mut back| {
                let mut bm = back.as_mut();
                // (no cover stretched behind the menu any more: a 24 px picture made that big always
                // looked pixelated. Only the tone's glow)
                // (the tone's glow: the page's box, rounded, from its top to 55 % down)
                if let Some(mut layer) = Pixmap::new(bm.width(), bm.height()) {
                    let mut lm = layer.as_mut();
                    let fade = gh * 0.55;
                    for i in 0..(fade as i32) { Painter::pill_plain(&mut lm, gx * s, (gy + i as f32) * s, gw * s, s, 0.0, alpha(tone, 0.10 * (1.0 - i as f32 / fade))); }
                    let mut mask = tiny_skia::Mask::new(bm.width(), bm.height());
                    if let Some(m) = &mut mask { crate::draw::pill_mask(m, gx * s, gy * s, gw * s, gh * s, 24.0 * s); }
                    bm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), mask.as_ref());
                }
                (key.clone(), back)
            });
        }
        if let Some((_, back)) = b.as_ref() { over(pm.data_mut(), back.data()); }
    });
    // the cover, the words, the seek line, the controls
    let (tx, ty) = (x0 + 8.0, top + 8.0);
    let cs = TOP_H - 8.0;
    // (its glow in the cover's colour, a little below it)
    for k in (1..=10).rev() {
        let e = k as f32 * 2.0;
        Painter::pill(pm, (tx - e) * s, (ty + 6.0 - e) * s, (cs + 2.0 * e) * s, (cs + 2.0 * e) * s, (20.0 + e) * s, alpha(tone, 0.55 * 0.06));
    }
    Painter::pill(pm, tx * s, ty * s, cs * s, cs * s, 20.0 * s, control);
    match v.art {
        Some(a) => {
            // (the cover at its size here with its round corners: made once for a cover, then
            // only laid down. A mask the whole menu's size was made for it with every picture)
            let side = (cs * s).ceil().max(1.0) as u32;
            let key = format!("{art_id:?} {side} {s}");
            COVER.with(|c| {
                let mut c = c.borrow_mut();
                if c.as_ref().is_none_or(|k| k.0 != key) {
                    *c = Pixmap::new(side, side).map(|mut pic| {
                        let mut mask = tiny_skia::Mask::new(side, side);
                        if let Some(m) = &mut mask { crate::draw::pill_mask(m, 0.0, 0.0, cs * s, cs * s, 20.0 * s); }
                        let k = cs * s / a.width().min(a.height()) as f32;
                        pic.as_mut().draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, 0.0, 0.0), mask.as_ref());
                        (key.clone(), pic)
                    });
                }
                if let Some((_, pic)) = c.as_ref() { pm.draw_pixmap((tx * s).round() as i32, (ty * s).round() as i32, pic.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None); }
            });
        }
        None => glyph(p, pm, "music_note", tx + cs / 2.0, ty + cs / 2.0, 64.0, faint, s),
    }
    let cx = tx + cs + 22.0;
    let cw = x0 + pw - 8.0 - cx;
    let title = cut(p, &v.media.title, 26.0 * s, 3, cw * s);
    p.text_k(pm, &title, cx * s, (ty + 17.0) * s, 26.0 * s, text, 3);
    let artist = [v.media.artist.clone(), v.media.album.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
    let artist = cut(p, if artist.is_empty() { "Unknown artist" } else { &artist }, 15.0 * s, 0, cw * s);
    p.text_k(pm, &artist, cx * s, (ty + 34.0 + 2.0 + 10.0) * s, 15.0 * s, sub, 0);
    // the chips: where it plays, which player
    let mut chx = cx;
    let chy = ty + 34.0 + 2.0 + 20.0 + 2.0 + 8.0;
    let out_name = v.sound.current().map(|d| d.desc.clone()).unwrap_or_else(|| "No output".into());
    for (ic, t, more, hit) in [("speaker", out_name, false, Hit::Output), ("graphic_eq", if v.player.name.is_empty() { "A player".into() } else { v.player.name.clone() }, v.player.count > 1, Hit::Player)] {
        let t = cut(p, &t, 12.0 * s, 0, 190.0 * s);
        let tw = p.width_k(&t, 12.0 * s, 0) / s;
        let w = 15.0 + 6.0 + tw + if more { 6.0 + 14.0 } else { 0.0 } + 20.0;
        Painter::pill(pm, chx * s, chy * s, w * s, 28.0 * s, 10.0 * s, alpha(text, if v.hover == Some(&hit) { 0.12 } else { 0.06 }));
        glyph(p, pm, ic, chx + 10.0 + 7.5, chy + 14.0, 15.0, tone, s);
        p.text_k(pm, &t, (chx + 10.0 + 21.0) * s, (chy + 14.0) * s, 12.0 * s, text, 0);
        if more { glyph(p, pm, "unfold_more", chx + 10.0 + 21.0 + tw + 6.0 + 7.0, chy + 14.0, 14.0, sub, s); }
        hits.push((chx, chy, w, 28.0, hit));
        chx += w + 6.0;
    }
    // (the seek line and the times sit above the controls, at the bottom of the column)
    let ctl_y = ty + cs - 64.0;
    let times_y = ctl_y - 2.0 - 16.0;
    let seek_y = times_y - 2.0 - 18.0;
    let frac = if v.media.len > 0.0 { (v.pos / v.media.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    wavy(pm, cx, seek_y + 9.0, cw, frac, s, tone, alpha(text, 0.2));
    hits.push((cx, seek_y - 6.0, cw, 30.0, Hit::Seek));
    p.text_k(pm, &fmt(v.pos), cx * s, (times_y + 8.0) * s, 12.0 * s, sub, 0);
    if v.media.len > 0.0 { let r = format!("-{}", fmt(v.media.len - v.pos)); let rw = p.width_k(&r, 12.0 * s, 0) / s; p.text_k(pm, &r, (cx + cw - rw) * s, (times_y + 8.0) * s, 12.0 * s, sub, 0); }
    let row_w = 40.0 + 46.0 + 64.0 + 46.0 + 40.0 + 4.0 * 10.0;
    let mut bx = cx + (cw - row_w) / 2.0;
    let mid = ctl_y + 32.0;
    for (ic, w, side, hit, on) in [("shuffle", 40.0, true, Hit::Shuffle, v.player.shuffle == Some(true)), ("skip_previous", 46.0, false, Hit::Prev, false), (if v.media.playing { "pause" } else { "play_arrow" }, 64.0, false, Hit::Play, false),
        ("skip_next", 46.0, false, Hit::Next, false), (if v.player.looping.as_deref() == Some("Track") { "repeat_one" } else { "repeat" }, 40.0, true, Hit::Repeat, v.player.looping.as_deref().is_some_and(|l| l != "None"))] {
        if hit == Hit::Play {
            Painter::pill(pm, bx * s, (mid - 32.0) * s, 64.0 * s, 64.0 * s, 32.0 * s, tone);
            glyph_f(p, pm, ic, bx + 32.0, mid, 34.0, on_tone, s, true);
        } else {
            if v.hover == Some(&hit) { Painter::pill(pm, bx * s, (mid - w / 2.0) * s, w * s, w * s, 10.0 * s, alpha(text, 0.1)); }
            let usable = if side { if hit == Hit::Shuffle { v.player.shuffle.is_some() } else { v.player.looping.is_some() } } else { true };
            glyph_f(p, pm, ic, bx + w / 2.0, mid, if side { 20.0 } else { 28.0 }, if on { tone } else if usable { text } else { faint }, s, !side);
            if side && on { Painter::pill(pm, (bx + w / 2.0 - 2.0) * s, (mid + w / 2.0 - 7.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, tone); }
        }
        hits.push((bx, mid - w / 2.0, w, w, hit));
        bx += w + 10.0;
    }
    }
    // the tabs
    let tby = top + TOP_H + 18.0;
    let (tbx, tbw) = (x0 + 8.0, pw - 16.0);
    Painter::pill(pm, tbx * s, tby * s, tbw * s, 40.0 * s, 10.0 * s, alpha(text, 0.06));
    let seg = (tbw - 8.0) / 3.0;
    let sx = tbx + 4.0 + seg * tab_pos;
    // (the picked tab's highlight: the tone faintly over the panel, a line of it round that. Its
    // inside used to be cleared to nothing before the faint fill, panel and all: a hole in the
    // menu, what's behind it seen through the tab, and sharp, since nothing that faint is blurred)
    Painter::pill_plain(pm, (sx + 1.0) * s, (tby + 5.0) * s, (seg - 2.0) * s, 30.0 * s, 9.0 * s, alpha(tone, 0.22));
    // (its edge with the very corners of the fill inside it: Roundness and continuous corners
    // too. Stroked as a plain rounded rectangle, the two parted at the corners)
    Painter::ring_plain(pm, sx * s, (tby + 4.0) * s, seg * s, 32.0 * s, 10.0 * s, s, alpha(tone, 0.45));
    for (i, (ic, label)) in [("equalizer", "Equaliser"), ("tune", "Audio"), ("lyrics", "Lyrics")].iter().enumerate() {
        let on = i == v.tab;
        let k = if on { 3 } else { 0 };
        let lw = p.width_k(label, 13.0 * s, k) / s;
        let lx = tbx + 4.0 + seg * i as f32 + (seg - (17.0 + 7.0 + lw)) / 2.0;
        glyph_f(p, pm, ic, lx + 8.5, tby + 20.0, 17.0, if on { tone } else { sub }, s, on);
        p.text_k(pm, label, (lx + 24.0) * s, (tby + 20.0) * s, 13.0 * s, if on { text } else { sub }, k);
        hits.push((tbx + 4.0 + seg * i as f32, tby + 4.0, seg, 32.0, Hit::Tab(i)));
    }
    // the tab's body
    let (bx0, by0, bw, bh) = (x0 + 10.0, tby + 40.0 + 14.0, pw - 20.0, TAB_H - 18.0);
    // (a tab picked: its body slides in from that side, drawn by itself and laid in; the body
    // before isn't shown under it, the two ran through each other)
    let off = tab_pos - v.tab as f32;
    let mut side = if off.abs() > 0.004 { tiny_skia::Pixmap::new(pm.width(), pm.height()) } else { None };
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
                Painter::pill(pm, px * s, (by0 + 2.0) * s, w * s, 30.0 * s, 10.0 * s, if on { alpha(tone, 0.22) } else { alpha(text, if v.hover == Some(&Hit::Preset(i)) { 0.12 } else { 0.06 }) });
                p.text_k(pm, name, (px + 12.0) * s, (by0 + 17.0) * s, 12.0 * s, if on { text } else { sub }, if on { 3 } else { 0 });
                hits.push((px, by0 + 2.0, w, 30.0, Hit::Preset(i)));
                px += w + 6.0;
            }
            let ry = by0 + 34.0 + 16.0;
            let rh = bh - 34.0 - 16.0;
            // (the sound behind the bands, faint)
            if v.media.playing && !v.levels.is_empty() {
                let vals = crate::cava::resample(v.levels, 40);
                let w1 = (bw - 4.0 * 39.0) / 40.0;
                for (i, l) in vals.iter().enumerate() {
                    let hh = l * (rh - 42.0) * 0.96;
                    Painter::pill(pm, (bx0 + i as f32 * (w1 + 4.0)) * s, (ry + rh - 42.0 - hh) * s, w1 * s, hh.max(0.5) * s, (w1 / 2.0).min(hh / 2.0) * s, alpha(tone, 0.22));
                }
            }
            let band_w = bw / 10.0;
            let track_h = rh - 42.0;
            let mid = ry + track_h / 2.0;
            let op = if e.enabled { 1.0 } else { 0.45 };
            let reach = eq_reach(track_h);
            for i in 0..10 {
                let (set, g) = (e.gains[i], v.eq_shown[i]);
                let cxb = bx0 + band_w * i as f32 + band_w / 2.0;
                let pos = mid - (g / 12.0).clamp(-1.0, 1.0) * reach;
                Painter::pill(pm, (cxb - 2.0) * s, ry * s, 4.0 * s, track_h * s, 2.0 * s, alpha(text, 0.2 * op));
                if (pos - mid).abs() > 0.5 {
                    // (a wave from the middle to the knob, as the shell's vertical WavyBar)
                    let len = (pos - mid).abs();
                    let dir = if pos < mid { -1.0 } else { 1.0 };
                    let edge = 10.0f32.min(len / 2.0);
                    let mut pb = tiny_skia::PathBuilder::new();
                    let mut t = 0.0f32;
                    loop {
                        let tt = t.min(len);
                        let k = 1.0f32.min(tt / edge.max(0.01)).min((len - tt) / edge.max(0.01));
                        let xw = cxb + 3.2 * k * (tt * std::f32::consts::TAU / 32.0).sin();
                        let yw = mid + dir * tt;
                        if t == 0.0 { pb.move_to(xw * s, yw * s); } else { pb.line_to(xw * s, yw * s); }
                        if tt >= len { break; }
                        t += 2.0;
                    }
                    if let Some(path) = pb.finish() {
                        let mut paint = tiny_skia::Paint::default();
                        paint.anti_alias = true;
                        paint.set_color(alpha(tone, op));
                        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 4.0 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
                    }
                }
                Painter::pill(pm, (cxb - 10.0) * s, (mid - 0.5) * s, 20.0 * s, s, 0.0, alpha(text, 0.25 * op));
                let kd = if v.hover == Some(&Hit::Band(i)) { 24.0 } else { 20.0 };
                Painter::pill(pm, (cxb - kd / 2.0) * s, (pos - kd / 2.0) * s, kd * s, kd * s, kd / 2.0 * s, alpha(tone, op));
                Painter::pill(pm, (cxb - kd / 2.0 + 3.0) * s, (pos - kd / 2.0 + 3.0) * s, (kd - 6.0) * s, (kd - 6.0) * s, (kd / 2.0 - 3.0) * s, p.colors.frame());
                let g = set;
                let gt = format!("{}{}", if g > 0.0 { "+" } else { "" }, if g.fract() == 0.0 { format!("{}", g as i32) } else { format!("{g:.1}") });
                let gw = p.width_k(&gt, 12.0 * s, 3) / s;
                p.text_k(pm, &gt, (cxb - gw / 2.0) * s, (ry + track_h + 8.0 + 7.5) * s, 12.0 * s, alpha(if g == 0.0 { sub } else { text }, op), 3);
                let ft = if FREQS[i] >= 1000 { format!("{}k", FREQS[i] / 1000) } else { FREQS[i].to_string() };
                let fw = p.width_k(&ft, 11.0 * s, 0) / s;
                p.text_k(pm, &ft, (cxb - fw / 2.0) * s, (ry + track_h + 25.0 + 7.0) * s, 11.0 * s, alpha(faint, op), 0);
                hits.push((bx0 + band_w * i as f32, ry, band_w, track_h, Hit::Band(i)));
            }
            // (it can't work here: the reason, over it)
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
            let lx = bx0 + 108.0;
            let lw = bw - 108.0;
            let mut y = by0;
            let line = |p: &mut Painter, pm: &mut PixmapMut, y: f32, h: f32, label: &str| { p.text_k(pm, label, bx0 * s, (y + h / 2.0) * s, 13.0 * s, text, 3); };
            // the output: a box that opens the list
            line(p, pm, y, 36.0, "Output");
            Painter::pill(pm, lx * s, y * s, lw * s, 36.0 * s, 10.0 * s, if v.hover == Some(&Hit::Output) || v.out_open { control } else { p.colors.m("surface_container_high", (26, 26, 26), 1.0) });
            let cur = v.sound.current().map(|d| d.desc.clone()).unwrap_or_else(|| "No output".into());
            let ct = cut(p, &cur, 13.0 * s, 0, (lw - 50.0) * s);
            p.text_k(pm, &ct, (lx + 14.0) * s, (y + 18.0) * s, 13.0 * s, text, 0);
            glyph(p, pm, if v.out_open { "expand_less" } else { "expand_more" }, lx + lw - 22.0, y + 18.0, 20.0, sub, s);
            hits.push((lx, y, lw, 36.0, Hit::Output));
            let list_y = y + 40.0;
            y += 36.0 + 16.0;
            line(p, pm, y, 34.0, "Volume");
            let vol = v.sound.current().map_or(0.0, |d| d.vol);
            let muted = v.sound.current().is_some_and(|d| d.muted);
            let r = crate::cc::slider(p, pm, lx, y, lw, 34.0, s, if muted { "volume_off" } else { "volume_up" }, vol, muted);
            hits.push((r.0, r.1, r.2, r.3, Hit::Volume));
            hits.push((lx, y, 34.0, 34.0, Hit::VolIcon));
            y += 34.0 + 16.0;
            line(p, pm, y, 34.0, "Balance");
            let r = crate::cc::slider(p, pm, lx, y, lw, 34.0, s, "balance", ((v.balance + 1.0) / 2.0) as f32, false);
            hits.push((r.0, r.1, r.2, r.3, Hit::Balance));
            hits.push((lx, y, 34.0, 34.0, Hit::BalIcon));
            let ly = y + 34.0 + 3.0 + 8.0;
            p.text_k(pm, "Left", lx * s, ly * s, 11.0 * s, faint, 0);
            let mid_t = if v.balance.abs() < 0.02 { "Centre".to_string() } else { format!("{}% {}", (v.balance.abs() * 100.0).round(), if v.balance < 0.0 { "left" } else { "right" }) };
            let mw = p.width_k(&mid_t, 11.0 * s, 0) / s;
            p.text_k(pm, &mid_t, (lx + (lw - mw) / 2.0) * s, ly * s, 11.0 * s, sub, 0);
            let rw = p.width_k("Right", 11.0 * s, 0) / s;
            p.text_k(pm, "Right", (lx + lw - rw) * s, ly * s, 11.0 * s, faint, 0);
            // (the outputs' list over what's under it)
            if v.out_open {
                let n = v.sound.sinks.len() as f32;
                let lh = n * 36.0 + 8.0;
                crate::cc::edged(pm, lx, list_y, lw, lh, 12.0, s, p.colors.frame(), alpha(p.colors.accent, 0.5));
                for (i, d) in v.sound.sinks.iter().enumerate() {
                    let ry = list_y + 4.0 + i as f32 * 36.0;
                    let on = Some(&d.name) == v.sound.sink.as_ref();
                    if on || v.hover == Some(&Hit::OutPick(i)) { Painter::pill(pm, (lx + 4.0) * s, ry * s, (lw - 8.0) * s, 36.0 * s, 8.0 * s, if on { p.colors.m("secondary_container", (79, 79, 79), 1.0) } else { control }); }
                    let t = cut(p, &d.desc, 13.0 * s, if on { 5 } else { 0 }, (lw - 30.0) * s);
                    p.text_k(pm, &t, (lx + 14.0) * s, (ry + 18.0) * s, 13.0 * s, text, if on { 5 } else { 0 });
                    hits.insert(0, (lx + 4.0, ry, lw - 8.0, 36.0, Hit::OutPick(i)));
                }
            }
        }
        _ => {
            let l = v.lyrics;
            if !l.lines.is_empty() {
                // (the line playing at 44 % of the height, its neighbours smaller and fainter)
                let cur = v.line.unwrap_or(0);
                let mut rows: Vec<(usize, Vec<String>, f32, f32)> = Vec::new();
                for i in cur.saturating_sub(6)..(cur + 7).min(l.lines.len()) {
                    let d = (i as i64 - cur as i64).unsigned_abs() as f32;
                    let px = if i == cur { 23.0 } else { 16.0 };
                    let t = if l.lines[i].1.is_empty() { "♪".to_string() } else { l.lines[i].1.clone() };
                    let r = crate::netpage::balanced(p, &t, px * s, bw * s);
                    let hh = r.len() as f32 * px * 1.32 + 12.0;
                    rows.push((i, r, hh, d));
                }
                let cy_cur: f32 = rows.iter().take_while(|r| r.0 < cur).map(|r| r.2).sum::<f32>() + rows.iter().find(|r| r.0 == cur).map_or(0.0, |r| r.2 / 2.0);
                let mut y = by0 + bh * 0.44 - cy_cur;
                let mut layer = Pixmap::new(pm.width(), pm.height());
                if let Some(layer) = &mut layer {
                    let mut lm = layer.as_mut();
                    for (i, r, hh, d) in &rows {
                        let on = *i == cur;
                        let px = if on { 23.0 } else { 16.0 };
                        let op = (1.0 - d * 0.2).max(0.22);
                        let mut ly = y + 6.0;
                        for t in r {
                            let tw = p.width_k(t, px * s, if on { 3 } else { 0 }) / s;
                            p.text_k(&mut lm, t, (bx0 + (bw - tw) / 2.0) * s, (ly + px * 0.66) * s, px * s, alpha(if on { text } else { sub }, op), if on { 3 } else { 0 });
                            ly += px * 1.32;
                        }
                        y += hh;
                    }
                    crate::draw::blit_clip(pm, &layer, 0.0, by0 * s, pm.width() as f32, bh * s);
                }
            } else {
                let loading = l.state == crate::lyrics::State::Loading;
                let t = if loading { "Looking for lyrics…".to_string() } else if !l.plain.is_empty() { l.plain.lines().take(8).collect::<Vec<_>>().join(" / ") } else { "No lyrics found for this song".into() };
                let lines = crate::netpage::balanced(p, &t, 15.0 * s, bw * s);
                let show_button = !loading && l.state != crate::lyrics::State::None;
                let total = 40.0 + 10.0 + lines.len() as f32 * 20.0 + if show_button { 10.0 + 40.0 } else { 0.0 };
                let mut y = by0 + (bh - total) / 2.0;
                glyph(p, pm, if loading { "progress_activity" } else { "lyrics" }, bx0 + bw / 2.0, y + 20.0, 40.0, faint, s);
                y += 50.0;
                for line in lines { let lw = p.width_k(&line, 15.0 * s, 0) / s; p.text_k(pm, &line, (bx0 + (bw - lw) / 2.0) * s, (y + 10.0) * s, 15.0 * s, if l.plain.is_empty() { sub } else { text }, 0); y += 20.0; }
                if show_button {
                    y += 10.0;
                    let label = "Pick a lyrics file";
                    let lw = p.width_k(label, 13.0 * s, 5) / s;
                    let bwid = (18.0 + 6.0 + lw + 32.0).max(96.0);
                    let bxx = bx0 + (bw - bwid) / 2.0;
                    Painter::pill(pm, bxx * s, y * s, bwid * s, 40.0 * s, 10.0 * s, control);
                    let ix = bxx + (bwid - (18.0 + 6.0 + lw)) / 2.0;
                    glyph(p, pm, "folder_open", ix + 9.0, y + 20.0, 18.0, text, s);
                    p.text_k(pm, label, (ix + 24.0) * s, (y + 20.0) * s, 13.0 * s, text, 5);
                    hits.push((bxx, y, bwid, 40.0, Hit::PickLyrics));
                }
            }
        }
    }
    };
    match side.as_mut() { Some(t) => body(&mut t.as_mut()), None => body(whole) }
    if let Some(t) = &side { crate::draw::blit_shift(whole, t, (x0 * s, (by0 - 6.0) * s, (x0 + pw) * s, whole.height() as f32), -off * 28.0 * s, 1.0 - off.abs().min(1.0)); }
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
