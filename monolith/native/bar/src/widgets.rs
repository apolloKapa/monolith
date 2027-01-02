//! The desktop's widgets, where the widget editor put them (widgets.items in the settings: a
//! type, its monitor, where on it as a share of its size, how big): a clock, the greeting, your
//! card, the media playing, today's screen time. One design each (the Quickshell shell has many
//! looks per type; the clock's "stretched" one is kept). Each its own little surface just above the
//! wallpaper, on the compositor's frosted glass; drawn again only when what it shows changes.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::{Pixmap, PixmapMut};

use crate::draw::Painter;

#[derive(Clone, Debug)]
pub struct Spec { pub id: String, pub kind: String, pub face: String, pub screen: String, pub x: f64, pub y: f64, pub w: u32, pub h: u32, pub opts: serde_json::Value, pub dh: f64 }

/// which widgets' surfaces can stay as the list's order changes: a new surface goes over the ones
/// there, so from the first one out of order on, a screen's are made again. (Desktops differ in
/// where a surface goes that comes back from another layer: Hyprland over the others, Bedrock and
/// niri where it was; one put down again is made anew too.)
#[derive(Default)]
pub struct Stack { last: std::collections::HashMap<String, usize>, fresh: std::collections::HashSet<String> }
impl Stack {
    /// the next widget of the list, on this screen: `was` its place in the old order (None: none
    /// there, or not to be kept); whether its surface stays
    pub fn keeps(&mut self, screen: &str, was: Option<usize>) -> bool {
        let stays = !self.fresh.contains(screen) && was.is_some_and(|k| self.last.get(screen).is_none_or(|l| k > *l));
        match was { Some(k) if stays => { self.last.insert(screen.into(), k); } _ => { self.fresh.insert(screen.into()); } }
        stays
    }
}

/// the widgets as placed (the desktop's)
pub fn load() -> Vec<Spec> {
    let v: serde_json::Value = std::fs::read_to_string(crate::settings::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    parse(&v["widgets"]["items"], false)
}

/// the lock screen's widgets, where its password box goes (a share of the screen) and on which screen
/// (`design`: with it shown, the widgets put on that one, and your own only when asked for there too)
pub fn load_lock(design: Option<crate::lockdesign::Design>) -> (Vec<Spec>, Option<(f64, f64)>, String) {
    let v: serde_json::Value = std::fs::read_to_string(crate::settings::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let l = &v["lock"];
    let at = l["password"]["x"].as_f64().zip(l["password"]["y"].as_f64());
    // ("Media on the lock screen" off: its media widgets left off; the switch did nothing)
    let own = design.is_none() || l["designWidgets"].as_bool() == Some(true);
    let mut items = if own { parse(&l["items"], true) } else { Vec::new() };
    if let Some(d) = design { items.extend(parse(&l["designItems"][crate::lockdesign::word(d)], true)); }
    if l["media"].as_bool() == Some(false) { items.retain(|i| i.kind != "media"); }
    (items, at, l["passwordScreen"].as_str().unwrap_or("").to_string())
}

/// a part of the lock screen's design, or what's behind it: they're widgets only while they're
/// arranged in the widget editor
pub fn of_lock(kind: &str) -> bool { matches!(kind, LOCK_PART | LOCK_BACK) }
pub const LOCK_PART: &str = "lock-part";
pub const LOCK_BACK: &str = "lock-back";

/// a look this shell draws
pub fn drawn(kind: &str, face: &str) -> bool {
    if of_lock(kind) { return true; }
    if face == "paper" { return !matches!(kind, "apps" | "convert" | "download" | "terminal"); }
    if face == "dot" && matches!(kind, "clock" | "date" | "weather" | "media" | "cpu" | "ram" | "temp" | "disk" | "battery" | "wellbeing") { return true; }
    if face == "cyber" || kind == "fingerprint" { return true; }
    if kind == crate::wcustom::KIND { return true; }
    if matches!(face, "manga" | "aero" | "aqua" | "darkaero") { return !matches!(kind, "apps" | "convert" | "download" | "terminal"); }
    matches!((kind, face), ("clock", "stretched" | "lumen" | "words" | "flip" | "orbit" | "binary" | "day" | "digital" | "minimal" | "stacked" | "lockscreen" | "analog" | "material" | "materialAnalog" | "segments" | "tuner" | "outline")
        | ("date", "full" | "compact") | ("greeting", "text") | ("user", "default" | "segments") | ("media", "round" | "controls" | "simpleLyrics" | "lyrics" | "karaoke" | "cassette")
        | ("media", "full" | "cover" | "card") | ("visualizer", "bars" | "continuous" | "mirror" | "dots") | ("wellbeing", "card" | "ring" | "week" | "apps") | ("github", "default") | ("usage", "rings" | "bars" | "segments") | ("weather", "full" | "compact" | "round")
        | ("apps", "grid" | "staggered" | "honeycomb" | "circle" | "diamond" | "pyramid" | "wave" | "zigzag")
        | ("cpu" | "ram" | "temp" | "disk", "default" | "circle") | ("battery", "default" | "circle" | "cell" | "tall" | "minimal")
        | ("calendar", "month") | ("convert", "default") | ("download", "default") | ("terminal", "default") | ("notes", "default") | ("text", "default") | ("image", "rounded" | "rect" | "round") | ("notifications", "list"))
}
/// a kind the lock screen can show: every one (they're only looked at there: nothing on them is pressed)
/// (the Apps widget starts apps, the Convert widget takes files, the Terminal runs what you say: not
/// on the lock screen)
pub fn on_lock(kind: &str) -> bool { kind != "apps" && kind != "convert" && kind != "download" && kind != crate::wterm::KIND }
/// ...or has something to do with it: the Visualiser's bars sink when the song is paused
pub fn minds(spec: &Spec) -> bool { hears(spec) || spec.kind == "visualizer" }
/// it shows the song or plays one: the players are listened to while it's there
pub fn hears(spec: &Spec) -> bool { spec.kind == "media" || spec.kind == crate::wcustom::KIND && crate::wcustom::wants_song(&spec.opts, &spec.face) }
/// a kind the desktop shows
pub fn on_desktop(kind: &str) -> bool { kind != "fingerprint" }

/// widgets from a list of items as the settings keep them (the widget editor's, being arranged: the
/// desktop's, or the lock screen's)
pub fn from_items(items: &serde_json::Value, lock: bool) -> Vec<Spec> { parse(items, lock) }

fn parse(items: &serde_json::Value, lock: bool) -> Vec<Spec> {
    items.as_array().into_iter().flatten().filter_map(|i| {
        let kind = i["type"].as_str()?.to_string();
        if !(if lock { on_lock(&kind) } else { on_desktop(&kind) }) { return None; }
        // (its look by the name it has now; one this shell doesn't draw: the kind's first that it does)
        let face = crate::wspec::face_id(&kind, i["face"].as_str().unwrap_or(""));
        if !drawn(&kind, face) { return None; }
        let (w, h) = crate::wspec::size(i);
        Some(Spec { id: i["id"].as_str().unwrap_or("").into(), kind, face: face.into(), screen: i["screen"].as_str().unwrap_or("").into(),
            x: i["x"].as_f64().unwrap_or(0.0), y: i["y"].as_f64().unwrap_or(0.0),
            w: w as u32, h: h as u32, opts: i["opts"].clone(), dh: i["dh"].as_f64().unwrap_or(0.0) })
    }).collect()
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Media { pub playing: bool, pub title: String, pub artist: String, pub art: Option<String>, pub pos: f64, pub len: f64, pub album: String, pub url: String,
    /// how fast it plays (1: as sung; 0: not said, the same), and how far the clock here is from the
    /// player's last word (s), made up over the next FIX_FOR (glide)
    pub rate: f64, pub fix: f64,
    /// another player plays, though this one (the one shown) doesn't: Not while playing goes by it too
    pub other: bool }

/// the seconds a small difference to the player's clock is made up in
const FIX_FOR: f64 = 1.5;
impl Media {
    pub fn speed(&self) -> f64 { if self.rate > 0.05 { self.rate } else { 1.0 } }
    /// where the song is `since` seconds after this was so
    pub fn at(&self, since: f64) -> f64 {
        if !self.playing { return self.pos; }
        let at = (self.pos + since * self.speed() + self.fix * (since / FIX_FOR).min(1.0)).max(0.0);
        if self.len > 0.0 { at.min(self.len) } else { at }
    }
}

/// The player's new word `m` on the song shown (`was`, by now at `ours`): (place, what's still to be
/// made up). Taken as it came, every 2 s, the clock jumped by what the question had taken, or by the
/// quarter second a web player tells its place in: a word of the lyrics just in went again and came
/// back, another came late. A small difference is run in; a big one is somebody moving the song
pub fn glide(was: &Media, m: &Media, ours: f64) -> (f64, f64) {
    let same = was.playing && m.playing && !m.title.is_empty() && was.title == m.title && was.artist == m.artist && was.url == m.url;
    let d = m.pos - ours;
    if !same || d.abs() >= 1.2 { return (m.pos, 0.0); }
    // (behind by a little: most often a place told in steps, so it's half believed)
    (ours, if d < 0.0 && d > -0.3 { d * 0.4 } else { d })
}

/// where a cover is, by the address the player gives for it
#[derive(Debug, PartialEq)]
enum Cover { None, File(String), Web(std::path::PathBuf) }

/// A song's cover as the player names it: a file on this computer as it is; one on the web (Spotify
/// and others give an https address) kept under ~/.cache/monolith/covers once fetched. Only
/// files were taken: with Spotify playing no widget, nor the bar, nor the Media menu had a cover
fn cover_of(url: &str) -> Cover {
    // (its %20s and the like undone: "Album%20Art.jpg" is the file "Album Art.jpg" (#158))
    if let Some(p) = url.strip_prefix("file://") { return if p.starts_with('/') { Cover::File(crate::lyrics::percent_decode(p)) } else { Cover::None }; }
    // (https only: nothing asked for in the clear, nothing that isn't an address)
    if !url.starts_with("https://") || url.len() > 2048 || url.chars().any(|c| c.is_whitespace() || c.is_control()) { return Cover::None; }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let home = std::env::var("HOME").unwrap_or_default();
    Cover::Web(std::path::PathBuf::from(format!("{home}/.cache/monolith/covers/{:016x}", h.finish())))
}

/// a cover fetched from the web into `to` (8 MB and 10 s at most; the 60 newest kept)
fn fetch_cover(url: &str, to: &std::path::Path) -> bool {
    let Some(dir) = to.parent() else { return false };
    crate::secure::private_dir(dir);
    let part = to.with_extension("part");
    let ok = crate::net::curl().args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--max-time", "10", "--max-filesize", "8388608", "-o"]).arg(&part).arg("--").arg(url)
        .stdin(std::process::Stdio::null()).status().is_ok_and(|st| st.success())
        && std::fs::metadata(&part).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= 8 * 1024 * 1024)
        && std::fs::rename(&part, to).is_ok();
    if !ok { let _ = std::fs::remove_file(&part); return false; }
    // (the oldest let go)
    let mut all: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort();
    for (_, old) in all.iter().rev().skip(60) { let _ = std::fs::remove_file(old); }
    true
}

/// the fields read for a song (playerctl's --format), after the player's two names when every
/// player is read
const FIELDS: &str = "{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}\t{{position}}\t{{mpris:length}}\t{{xesam:album}}\t{{xesam:url}}";

/// a song from its fields (FIELDS, tab apart); the cover to fetch when it's on the web and not here yet
fn media_of(p: &[&str]) -> (Media, Option<(String, std::path::PathBuf)>) {
    let g = |i: usize| p.get(i).copied().unwrap_or("").to_string();
    let mut want = None;
    let art = match cover_of(&g(3)) {
        Cover::File(f) => Some(f),
        Cover::Web(f) if f.is_file() => Some(f.to_string_lossy().to_string()),
        // (not here yet: the song is shown now, its cover when it has come)
        Cover::Web(f) => { want = Some((g(3), f)); None }
        Cover::None => None,
    };
    let theirs = |i: usize| crate::i18n::theirs(&g(i));
    (Media { other: false, playing: g(0) == "Playing", title: theirs(1), artist: theirs(2), art,
        pos: g(4).parse::<f64>().unwrap_or(0.0) / 1e6, len: g(5).parse::<f64>().unwrap_or(0.0) / 1e6, album: theirs(6), url: g(7), rate: 0.0, fix: 0.0 }, want)
}

/// the player the dock's player and the bar's Now playing show (#62): its playerctl instance
/// ("firefox.instance123"), its name ("firefox"), its song; its volume (0..1, None: it has none),
/// shuffle (None: it can't) and repeat ("None", "Track", "Playlist"; empty: it can't)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct DockPlay { pub inst: String, pub name: String, pub m: Media, pub vol: Option<f32>, pub shuffle: Option<bool>, pub looping: String }

/// what the dock's player and the bar's Now playing follow (#62): None neither shows (every player
/// isn't read), "" whatever is playing, else a player's name (media.follow). Set by the shell
pub static FOLLOW: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// the player followed (#62, media.follow; Dock → Which player and Bar → Now playing → Which player
/// set it): "" whatever is playing, else a player's name. (dock.playerApp was its first name)
pub fn follow_of(v: &serde_json::Value) -> String {
    v["media"]["follow"].as_str().or(v["dock"]["playerApp"].as_str()).unwrap_or("").trim().to_string()
}

/// a player's extras as playerctl says them (#62): volume, shuffle, repeat ("" where it has none)
fn extras_of(vol: &str, shuffle: &str, looping: &str) -> (Option<f32>, Option<bool>, String) {
    (vol.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0)),
     match shuffle.trim() { "true" => Some(true), "false" => Some(false), _ => None },
     looping.trim().to_string())
}

/// the players' names seen while the dock's player was on, for Settings' list (#62)
pub static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// whether a playerctl instance is the player named `pick` (playerctl's --player: the name, or one
/// of its instances)
fn is_player(inst: &str, name: &str, pick: &str) -> bool {
    inst == pick || name.eq_ignore_ascii_case(pick) || inst.strip_prefix(pick).is_some_and(|r| r.starts_with('.'))
}

/// which of the players the dock's player shows (#62): (instance, name, playing, has a song).
/// "Whatever is playing" (`pick` empty): one playing, the one shown before first; none playing,
/// the one shown before stays (paused) while it's there with a song, else the first with one; none
/// with a song: none. A player picked: that one (a playing instance of it first), song or not
pub fn choose(all: &[(String, String, bool, bool)], last: Option<&str>, pick: &str) -> Option<usize> {
    let was = |i: &usize| last.is_some_and(|l| all[*i].0 == l);
    let pool: Vec<usize> = (0..all.len()).filter(|i| pick.is_empty() || is_player(&all[*i].0, &all[*i].1, pick)).collect();
    let playing: Vec<usize> = pool.iter().copied().filter(|i| all[*i].2).collect();
    if let Some(i) = playing.iter().copied().find(was).or(playing.first().copied()) { return Some(i); }
    if pick.is_empty() {
        let with_song: Vec<usize> = pool.into_iter().filter(|i| all[*i].3).collect();
        return with_song.iter().copied().find(was).or(with_song.first().copied());
    }
    pool.iter().copied().find(was).or(pool.first().copied())
}

/// A player's place in its song, answer by answer. Some players say "paused" while their clock runs
/// on: the time under the song and its lyrics went on, a step with every look. Paused, the song
/// stays where it was; a jump that isn't the clock's (the song moved by hand) is believed
#[derive(Clone, Default, Debug)]
struct Place { song: (String, String, String), playing: bool, said: f64, shown: f64, ahead: f64, at: Option<std::time::Instant> }

impl Place {
    /// the player's answer `m`, `since` seconds after the one before: where the song really is
    fn tell(&mut self, m: &Media, since: f64) -> f64 {
        let song = (m.title.clone(), m.artist.clone(), m.url.clone());
        if self.at.is_none() || song != self.song || m.title.is_empty() { self.ahead = 0.0; }
        else {
            // (as far as a clock goes in that time, at half to twice the speed)
            let step = m.pos - self.said;
            let ran = since > 0.0 && step >= since * 0.45 && step <= since * 2.15;
            // (its clock ran to the song's end and stands there)
            let end = m.len > 0.0 && m.pos >= m.len - 0.5 && self.ahead > 0.0;
            self.ahead = match (self.playing, m.playing) {
                (false, false) if ran || end => m.pos - self.shown,
                // (on again, the clock still ahead by the pause: until it says a place of its own)
                (_, true) if self.ahead > 0.0 && ran => self.ahead,
                (_, true) if end => (m.pos - self.shown - if self.playing { since } else { 0.0 }).max(0.0),
                // (paused just now, or standing still, or moved by hand: its own word)
                (true, false) if self.ahead > 0.0 && step > -0.3 && step <= since * 2.15 => self.ahead,
                _ => 0.0,
            };
        }
        (self.song, self.playing, self.said, self.shown) = (song, m.playing, m.pos, (m.pos - self.ahead).max(0.0));
        self.shown
    }
    fn now(&mut self, m: &mut Media) {
        let t = std::time::Instant::now();
        let since = self.at.map_or(0.0, |a| t.duration_since(a).as_secs_f64());
        m.pos = self.tell(m, since);
        self.at = Some(t);
    }
}

/// the first word of a player paused here, `since` seconds ago at `ours`: its clock ran on (Place),
/// so where it was paused stays
pub fn paused_place(was: &Media, m: &Media, ours: f64, since: f64) -> bool {
    !was.playing && !m.playing && !m.title.is_empty() && was.title == m.title && was.artist == m.artist && was.url == m.url
        && (0.4..4.5).contains(&since) && ((m.pos - ours) - since).abs() < 0.35
}

#[cfg(test)]
mod place_test {
    use super::*;
    /// a player that tells its place in quarter seconds: the song here never goes back, never far off
    #[test]
    fn small_differences_are_run_in() {
        let song = |pos: f64, rate: f64| Media { playing: true, title: "a".into(), pos, rate, ..Default::default() };
        for (step, rate) in [(0.0, 1.0), (0.25, 1.0), (1.0, 1.0), (0.0, 1.25), (0.25, 0.8)] {
            // (asked every 2.03 s; its speed told, and not told)
            for told in [rate, 0.0] {
                let (mut m, mut since, mut last) = (song(0.0, told), 0.0, 0.0);
                for i in 1..4000 {
                    let t = i as f64 * 0.01;
                    since += 0.01;
                    let now = m.at(since);
                    assert!(now >= last - 1e-9, "went back at {t}: {last} to {now} (steps of {step}, {rate}x)");
                    assert!((now - t * rate).abs() < step + if told > 0.0 { 0.05 } else { 0.6 }, "at {t}: {now} (steps of {step}, {rate}x)");
                    last = now;
                    if since >= 2.03 {
                        let real = t * rate;
                        let mut n = song(if step > 0.0 { real - real % step } else { real }, told);
                        (n.pos, n.fix) = glide(&m, &n, now);
                        (m, since) = (n, 0.0);
                    }
                }
            }
        }
        // (moved by hand, another song, a pause: at once)
        assert_eq!(glide(&song(10.0, 1.0), &song(40.0, 1.0), 12.0), (40.0, 0.0));
        assert_eq!(glide(&song(10.0, 1.0), &Media { title: "b".into(), ..song(11.9, 1.0) }, 12.0), (11.9, 0.0));
        assert_eq!(glide(&song(10.0, 1.0), &Media { playing: false, ..song(11.9, 1.0) }, 12.0), (11.9, 0.0));
        assert_eq!(Media { playing: false, ..song(10.0, 1.0) }.at(5.0), 10.0);
    }
    fn m(playing: bool, title: &str, pos: f64) -> Media { Media { playing, title: title.into(), pos, len: 140.0, ..Default::default() } }
    fn run(steps: &[(bool, &str, f64, f64)]) {
        let mut p = Place::default();
        for (i, (playing, title, said, want)) in steps.iter().enumerate() {
            let got = p.tell(&m(*playing, title, *said), if i == 0 { 0.0 } else { 2.0 });
            p.at = Some(std::time::Instant::now());
            assert!((got - want).abs() < 0.01, "answer {i}: {got}, not {want}");
        }
    }
    #[test]
    fn paused_stays_where_it_was() {
        // (a proper player: believed throughout, a pause, a place picked while paused, on again)
        run(&[(true, "a", 10.0, 10.0), (true, "a", 12.0, 12.0), (false, "a", 13.0, 13.0), (false, "a", 13.0, 13.0), (false, "a", 60.0, 60.0), (false, "a", 60.0, 60.0), (true, "a", 61.0, 61.0)]);
        // (its clock runs on while paused, then says the right place again)
        run(&[(true, "a", 104.0, 104.0), (false, "a", 106.0, 106.0), (false, "a", 108.1, 106.0), (false, "a", 110.2, 106.0), (true, "a", 107.0, 107.0), (true, "a", 109.0, 109.0)]);
        // (…or never does: the pause is taken off, through the next pause too)
        run(&[(false, "a", 20.0, 20.0), (false, "a", 22.0, 20.0), (false, "a", 24.0, 20.0), (true, "a", 26.0, 22.0), (true, "a", 28.0, 24.0), (false, "a", 30.0, 26.0), (false, "a", 32.0, 26.0)]);
        // (moved by hand while paused, back and forth, its clock running)
        run(&[(false, "a", 20.0, 20.0), (false, "a", 22.0, 20.0), (false, "a", 5.0, 5.0), (false, "a", 7.0, 5.0), (false, "a", 90.0, 90.0), (false, "a", 92.0, 90.0)]);
        // (moved by just as much as the clock would have: put right with the next answer)
        run(&[(false, "a", 20.0, 20.0), (false, "a", 22.0, 20.0), (false, "a", 22.0, 22.0)]);
        // (paused until its clock is at the end)
        run(&[(false, "a", 136.0, 136.0), (false, "a", 138.0, 136.0), (false, "a", 140.0, 136.0), (false, "a", 140.0, 136.0), (false, "a", 140.0, 136.0)]);
        // (the next song)
        run(&[(false, "a", 20.0, 20.0), (false, "a", 22.0, 20.0), (false, "b", 24.0, 24.0), (true, "b", 25.0, 25.0)]);
    }
    #[test]
    fn paused_here_keeps_our_place() {
        assert!(paused_place(&m(false, "a", 50.0), &m(false, "a", 51.4), 50.0, 1.4));
        assert!(!paused_place(&m(false, "a", 50.0), &m(false, "a", 50.1), 50.0, 1.4), "a proper player: its own word");
        assert!(!paused_place(&m(false, "a", 50.0), &m(false, "a", 80.0), 50.0, 1.4), "moved by hand");
        assert!(!paused_place(&m(true, "a", 50.0), &m(false, "a", 51.4), 51.4, 1.4), "paused in the player");
    }
}

/// the Media page's pick let go of, unless another was picked meanwhile
fn unpick(was: &str) { if let Ok(mut p) = crate::hub::PLAYER.lock() { if *p == was { p.clear(); } } }

/// the media playing (playerctl), every 2 s while `on`; and the dock's player's (`dock`, while it's
/// on: one playerctl run reads every player then, instead of the one)
pub fn watch_media(tx: Sender<Media>, dock: Sender<Option<DockPlay>>, on: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut last = None;
        let mut last_dock: Option<Option<DockPlay>> = None;
        // (a cover that couldn't be fetched: not asked for again for a minute)
        let missed: Arc<std::sync::Mutex<Option<(String, std::time::Instant)>>> = Arc::new(std::sync::Mutex::new(None));
        // (a cover being fetched, on a thread of its own: up to 10 s, and the song's changes, a
        // pause, waited behind it (#160))
        let fetching = Arc::new(AtomicBool::new(false));
        // (each player's place, by its instance; the one read alone: "")
        let mut places: std::collections::HashMap<String, Place> = std::collections::HashMap::new();
        // (no player on the session bus: nothing playing, without running playerctl to say so.
        // It was run every 2 s all day, a player there or not)
        let none_there = || crate::bus::players_there() == Some(false);
        let mut again = false;
        while on.load(Ordering::Relaxed) {
            let mut want: Option<(String, std::path::PathBuf)> = None;
            let pick = FOLLOW.lock().ok().and_then(|p| p.clone());
            let mut dk: Option<DockPlay> = None;
            let m = if none_there() { Media::default() } else if let Some(pick) = &pick {
                // (every player at once, its names first: the one the shell shows (the Media page's
                // pick, else playerctl's own: the first) and the dock's from the same run)
                let out = Command::new("playerctl").args(["-a", "metadata", "--format", &format!("{{{{playerInstance}}}}\t{{{{playerName}}}}\t{FIELDS}\t{{{{volume}}}}\t{{{{shuffle}}}}\t{{{{loop}}}}")]).output().ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
                let mut all: Vec<(String, String, Media, Option<(String, std::path::PathBuf)>, (Option<f32>, Option<bool>, String))> = Vec::new();
                for l in out.lines() {
                    let p: Vec<&str> = l.split('\t').collect();
                    if p.len() < 3 || p[0].is_empty() || p[1] == "playerctld" { continue; }
                    let (mut m, w) = media_of(&p[2..p.len().min(10)]);
                    if m.playing { m.rate = crate::bus::player_rate(p[0]); }
                    places.entry(p[0].to_string()).or_default().now(&mut m);
                    let g = |i: usize| p.get(i).copied().unwrap_or("");
                    all.push((p[0].to_string(), p[1].to_string(), m, w, extras_of(g(10), g(11), g(12))));
                }
                places.retain(|k, _| all.iter().any(|a| a.0 == *k));
                if let Ok(mut seen) = SEEN.lock() {
                    for a in &all { if !seen.iter().any(|x| x.eq_ignore_ascii_case(&a.1)) { seen.push(a.1.clone()); } }
                    if seen.len() > 16 { let n = seen.len() - 16; seen.drain(..n); }
                }
                let picked = crate::hub::PLAYER.lock().ok().map(|p| p.clone()).unwrap_or_default();
                let mut main = if picked.is_empty() { all.first() } else { all.iter().find(|a| is_player(&a.0, &a.1, &picked)) };
                // (the one picked was closed: playerctl's own pick again, as the Media page does. Everything
                // looked for it alone, and showed and controlled nothing, till that page was opened)
                if main.is_none() && !all.is_empty() { unpick(&picked); main = all.first(); }
                let other = all.iter().any(|a| a.2.playing);
                let keys: Vec<(String, String, bool, bool)> = all.iter().map(|a| (a.0.clone(), a.1.clone(), a.2.playing, !a.2.title.is_empty())).collect();
                let was = last_dock.as_ref().and_then(|d| d.as_ref().map(|d| d.inst.clone()));
                if let Some(i) = choose(&keys, was.as_deref(), pick) {
                    let a = &all[i];
                    dk = Some(DockPlay { inst: a.0.clone(), name: a.1.clone(), m: a.2.clone(), vol: a.4.0, shuffle: a.4.1, looping: a.4.2.clone() });
                    if want.is_none() { want = a.3.clone(); }
                }
                match main { Some(a) => { if a.3.is_some() { want = a.3.clone(); } Media { other: other && !a.2.playing, ..a.2.clone() } } None => Media::default() }
            } else { let mut m = (|| { crate::hub::playerctl().args(["metadata", "--format", &format!("{FIELDS}\t{{{{playerInstance}}}}")]).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).map(|s| {
                    let p: Vec<&str> = s.split('\t').collect();
                    let (mut m, w) = media_of(&p);
                    if let Some(inst) = p.get(8).filter(|i| m.playing && !i.is_empty()) { m.rate = crate::bus::player_rate(inst); }
                    places.entry(String::new()).or_default().now(&mut m);
                    want = w;
                    m
                }) })().unwrap_or_default();
                if m.title.is_empty() && !m.playing {
                    let picked = crate::hub::PLAYER.lock().ok().map(|p| p.clone()).unwrap_or_default();
                    if !picked.is_empty() && crate::bus::player_gone(&picked) { unpick(&picked); again = true; }
                }
                if !m.playing { m.other = crate::bus::any_playing(); }
                m };
            if last.as_ref() != Some(&m) { last = Some(m.clone()); if tx.send(m).is_err() { return; } }
            if pick.is_some() && last_dock.as_ref() != Some(&dk) { last_dock = Some(dk.clone()); if dock.send(dk).is_err() { return; } }
            if pick.is_none() { last_dock = None; }
            if let Some((url, to)) = want {
                let due = missed.lock().map(|m| m.as_ref().is_none_or(|(u, t)| *u != url || t.elapsed() >= Duration::from_secs(60))).unwrap_or(true);
                if due && !fetching.swap(true, Ordering::Relaxed) {
                    let (missed, fetching) = (missed.clone(), fetching.clone());
                    // (fetched: the next look, 2 s on at most, finds it there and shows it)
                    std::thread::spawn(move || {
                        let ok = fetch_cover(&url, &to);
                        if let Ok(mut m) = missed.lock() { *m = if ok { None } else { Some((url, std::time::Instant::now())) }; }
                        fetching.store(false, Ordering::Relaxed);
                    });
                }
            }
            // (every 2 s; at once when a player says something changed, and once more a moment after:
            // some say the new song first and its place later. The next song, a pause, a jump were
            // only seen up to 2 s on, the last song's lyrics running into the new one)
            let told = crate::bus::player_said(if again { Duration::from_millis(500) } else { Duration::from_secs(2) });
            if told { std::thread::sleep(Duration::from_millis(60)); }
            again = told;
        }
    });
}

/// the fingerprint reader as its widget shows it: 0 not listening (no reader, nobody enrolled, not
/// locked), 1 waiting for a finger, 2 a wrong one, 3 the right one; how long it's been so (s);
/// whether there's a reader with a finger of yours
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Fp { pub st: u8, pub t: f32, pub there: bool }

/// the computer's use as the system widgets show it (0..1; bytes; °C)
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sys { pub cpu: f32, pub mem: f32, pub gpu: f32, pub temp: f32, pub gpu_temp: f32, pub mem_used: u64, pub mem_total: u64, pub cpu_avg: f32 }

pub struct Ctx<'a> {
    pub sys: Sys,
    pub weather: Option<&'a crate::desk::Weather>,
    /// the notifications kept (newest last)
    pub feed: &'a [crate::notify::Note],
    /// drawn in the widget editor
    pub editing: bool,
    /// what's behind its card is frosted by the compositor (the desktop, blur on); the editor: false
    pub frost: bool,
    pub media: &'a Media, pub art: Option<&'a Pixmap>, pub hover: Option<u8>, pub notes: usize, pub volume: f32, pub avatar: Option<&'a Pixmap>,
    /// the song's lyrics and the line playing
    pub lyrics: Option<(&'a crate::lyrics::Lyrics, Option<usize>)>,
    /// the sound's bars (cava)
    pub levels: &'a [f32],
    /// the user card's power button held: which, how full, the flash
    pub hold: Option<(u8, f32, f32)>,
    pub fp: Fp }

/// the colour an option names (FaceBase.colorOpt)
/// a widget's picture; returns its buttons' boxes (logical: x, y, w, h, which)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    let user = std::env::var("USER").unwrap_or_else(|_| crate::lock::user());
    paint_as(p, canvas, w, h, s, spec, c, &user)
}

pub(crate) fn paint_as(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx, user: &str) -> Vec<(f32, f32, f32, f32, u8)> {
    if of_lock(&spec.kind) {
        canvas.fill(0);
        if spec.kind == LOCK_BACK { crate::lockdesign::paint_back(p, canvas, w, h, &spec.screen); }
        else if let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) { crate::lockdesign::paint_part(p, &mut pm, s, &spec.opts, c); }
        return Vec::new();
    }
    let hits = paint_face(p, canvas, w, h, s, spec, c, user);
    // (its opacity, set in the widget editor: the whole picture, premultiplied, times it)
    // (game mode stripping the shell down: solid)
    let a = if crate::settings::lean() { 1.0 } else { spec.opts["opacity"].as_f64().unwrap_or(1.0).clamp(0.05, 1.0) };
    if a < 0.999 { let k = (a * 256.0) as u16; for b in canvas.iter_mut() { *b = ((*b as u16 * k) >> 8) as u8; } }
    hits
}

/// your own widget on the workbench, kept in parts (wcustom::layers)
pub fn custom_layers(p: &mut Painter, keep: &mut Option<crate::wcustom::Layers>, w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx, key: u64, from: u64) -> Vec<[i32; 4]> {
    let user = std::env::var("USER").unwrap_or_else(|_| crate::lock::user());
    let user = user.as_str();
    let _no_ink_shadow = crate::draw::TextShadowOff::set(shadow_look(p, spec).is_some());
    let hms = crate::stats::clock_parts().0;
    let now = crate::faces::Now { hms, user, notes: c.notes, media: c.media, art: c.art, hover: c.hover, avatar: c.avatar, volume: c.volume, levels: c.levels , hold: c.hold, o: &spec.opts, frost: c.frost, sys: c.sys, weather: c.weather, feed: c.feed, editing: c.editing, fp: c.fp };
    crate::wcustom::layers(p, keep, w, h, s, &now, &spec.face, key, from)
}

fn paint_face(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx, user: &str) -> Vec<(f32, f32, f32, f32, u8)> {
    // (its own shadow on: the text's in-picture shadow left out, cut at the widget's edges and
    // doubling the shadow into a dark smudge)
    let _no_ink_shadow = crate::draw::TextShadowOff::set(shadow_look(p, spec).is_some());
    // (a Rounding rounder than the look's: the card at full size, what's on it drawn a little in
    // from its edges, so it stays inside the rounder corners)
    if let Some((e, base)) = rounding_inset(spec) {
        let ep = (e * s).round();
        let (iw, ih) = ((w as f32 - 2.0 * ep).max(1.0) as u32, (h as f32 - 2.0 * ep).max(1.0) as u32);
        let mut inner = spec.clone();
        inner.w = ((spec.w as f32 - 2.0 * e).max(1.0)) as u32;
        inner.h = ((spec.h as f32 - 2.0 * e).max(1.0)) as u32;
        if let Some(o) = inner.opts.as_object_mut() { o.insert("background".into(), "clear".into()); o.remove("radius"); o.insert("_inset".into(), true.into()); }
        else { inner.opts = serde_json::json!({"background": "clear", "_inset": true}); }
        let mut buf = vec![0u8; (iw * ih * 4) as usize];
        let hits = paint_face(p, &mut buf, iw, ih, s, &inner, c, user);
        canvas.fill(0);
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        let now = crate::faces::Now { hms: crate::stats::clock_parts().0, user, notes: c.notes, media: c.media, art: c.art, hover: c.hover, avatar: c.avatar, volume: c.volume, levels: c.levels , hold: c.hold, o: &spec.opts, frost: c.frost, sys: c.sys, weather: c.weather, feed: c.feed, editing: c.editing, fp: c.fp };
        // (its card at full size: the Dot looks' own, the rest the widgets' card)
        if spec.face == "dot" { crate::wdot::card(p, &mut pm, w as f32, h as f32, s, &now); } else { crate::faces::plate(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s, &now, base); }
        if let Some(pic) = tiny_skia::PixmapRef::from_bytes(&buf, iw, ih) {
            pm.draw_pixmap(ep as i32, ep as i32, pic, &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
        return hits.into_iter().map(|(x, y, bw, bh, k)| (x + e, y + e, bw, bh, k)).collect();
    }
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    // (a clock set to 12-hour: its hours 1 to 12; the Dot and Cyberpunk looks do their own)
    let mut hms = crate::stats::clock_parts().0;
    if spec.kind == "clock" && !matches!(spec.face.as_str(), "dot" | "cyber" | "day" | "tuner") && crate::faces::hour12(&spec.opts) { hms.0 = match hms.0 % 12 { 0 => 12, x => x }; }
    let now = crate::faces::Now { hms, user, notes: c.notes, media: c.media, art: c.art, hover: c.hover, avatar: c.avatar, volume: c.volume, levels: c.levels , hold: c.hold, o: &spec.opts, frost: c.frost, sys: c.sys, weather: c.weather, feed: c.feed, editing: c.editing, fp: c.fp };
    let o = &spec.opts;
    use crate::wfaces as wf_;
    // (Simple lyrics, Karaoke: the song's cover behind the words, when asked for)
    if spec.kind == "media" && matches!(spec.face.as_str(), "simpleLyrics" | "karaoke") { wf_::lyric_cover(&mut pm, wf, hf, s, &now, o["lyricsCover"].as_str().unwrap_or("off"), false); }
    match (spec.kind.as_str(), spec.face.as_str()) {
        ("clock", "lumen") => crate::faces::lumen(p, &mut pm, wf, hf, &now),
        ("clock", "manga") => crate::wmanga::clock(p, &mut pm, s, &now),
        ("date", "manga") => crate::wmanga::date(p, &mut pm, wf, hf, s, &now),
        ("weather", "manga") => crate::wmanga::weather(p, &mut pm, s, &now),
        ("media", "manga") => return crate::wmanga::music(p, &mut pm, s, &now),
        ("visualizer", "manga") => crate::wmanga::visualizer(p, &mut pm, s, &now),
        ("calendar", "manga") => crate::wmanga::calendar(p, &mut pm, s, &now),
        ("usage", "manga") => crate::wmanga::usage(p, &mut pm, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk" | "battery"), "manga") => crate::wmanga::metric(p, &mut pm, s, &now, k),
        ("github", "manga") => crate::wmanga::github(p, &mut pm, s, &now, &crate::github::days()),
        ("notes", "manga") => crate::wmanga::notes(p, &mut pm, wf, hf, s, &now),
        ("text", "manga") => crate::wmanga::words(p, &mut pm, s, &now),
        ("image", "manga") => crate::wmanga::picture(p, &mut pm, s, &now),
        ("user", "manga") => return crate::wmanga::user(p, &mut pm, s, &now),
        ("greeting", "manga") => crate::wmanga::greeting(p, &mut pm, s, &now),
        ("notifications", "manga") => crate::wmanga::notifications(p, &mut pm, s, &now),
        ("wellbeing", "manga") => { let d = well(); crate::wmanga::wellbeing(p, &mut pm, s, &d, &now) }
        ("fingerprint", "manga") => crate::wmanga::fingerprint(p, &mut pm, s, &now),
        (k, f @ ("aero" | "aqua" | "darkaero")) => { let d = (k == "wellbeing").then(|| well()); return crate::waero::paint(p, &mut pm, s, &now, k, f, d.as_ref()); }
        (k, "paper") => { let d = (k == "wellbeing").then(|| well()); return crate::wpaper::paint(p, &mut pm, s, &now, k, d.as_ref()); }
        ("clock", "cyber") => crate::wcyber::clock(p, &mut pm, wf, hf, s, &now),
        ("date", "cyber") => crate::wcyber::date(p, &mut pm, wf, hf, s, &now),
        ("weather", "cyber") => crate::wcyber::weather(p, &mut pm, wf, hf, s, &now),
        ("media", "cyber") => return crate::wcyber::music(p, &mut pm, wf, hf, s, &now),
        ("visualizer", "cyber") => crate::wcyber::visualizer(p, &mut pm, wf, hf, s, &now),
        ("calendar", "cyber") => crate::wcyber::calendar(p, &mut pm, wf, hf, s, &now),
        ("usage", "cyber") => crate::wcyber::usage(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk" | "battery"), "cyber") => crate::wcyber::metric(p, &mut pm, wf, hf, s, &now, k),
        ("github", "cyber") => crate::wcyber::github(p, &mut pm, wf, hf, s, &now),
        ("notes", "cyber") => crate::wcyber::notes(p, &mut pm, wf, hf, s, &now),
        ("text", "cyber") => crate::wcyber::words(p, &mut pm, wf, hf, s, &now),
        ("image", "cyber") => crate::wcyber::picture(p, &mut pm, wf, hf, s, &now),
        ("user", "cyber") => crate::wcyber::user(p, &mut pm, wf, hf, s, &now),
        ("greeting", "cyber") => crate::wcyber::greeting(p, &mut pm, wf, hf, s, &now),
        ("notifications", "cyber") => crate::wcyber::notifications(p, &mut pm, wf, hf, s, &now),
        ("wellbeing", "cyber") => { let d = well(); crate::wcyber::wellbeing(p, &mut pm, wf, hf, s, &d, &now) }
        ("fingerprint", "dot") => crate::wdot::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("fingerprint", "cyber") => crate::wcyber::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("fingerprint", _) => wf_::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("clock", "dot") => crate::wdot::clock(p, &mut pm, wf, hf, s, &now),
        ("clock", "words") => crate::wclocks::words(p, &mut pm, wf, hf, s, &now),
        ("clock", "flip") => crate::wclocks::flip(p, &mut pm, wf, hf, s, &now),
        ("clock", "orbit") => crate::wclocks::orbit(p, &mut pm, wf, hf, s, &now),
        ("clock", "binary") => crate::wclocks::binary(p, &mut pm, wf, hf, s, &now),
        ("clock", "day") => crate::wclocks::day(p, &mut pm, wf, hf, s, &now),
        ("clock", "tuner") => crate::wclocks::tuner(p, &mut pm, wf, hf, s, &now),
        ("clock", "outline") => crate::wclocks::outline(p, &mut pm, wf, hf, s, &now),
        ("clock", "segments") => crate::wsegs::clock(p, &mut pm, wf, hf, s, &now),
        ("usage", "segments") => crate::wsegs::usage(p, &mut pm, wf, hf, s, &now),
        ("user", "segments") => return crate::wsegs::user(p, &mut pm, wf, hf, s, &now),
        ("media", "cassette") => return crate::wcassette::paint(p, &mut pm, wf, hf, s, &now),
        ("date", "dot") => crate::wdot::date(p, &mut pm, wf, hf, s, &now),
        ("weather", "dot") => crate::wdot::weather(p, &mut pm, wf, hf, s, &now),
        ("media", "dot") => return crate::wdot::music(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk" | "battery"), "dot") => crate::wdot::metric(p, &mut pm, wf, hf, s, &now, k),
        ("clock", "digital") => wf_::clock_digital(p, &mut pm, wf, hf, s, &now),
        ("clock", "minimal") => wf_::clock_minimal(p, &mut pm, wf, hf, s, &now),
        ("clock", "stacked") => wf_::clock_stacked(p, &mut pm, wf, hf, s, &now),
        ("clock", "lockscreen") => wf_::clock_lockscreen(p, &mut pm, wf, hf, s, &now),
        ("clock", "analog") => wf_::clock_analog(p, &mut pm, wf, hf, s, &now),
        ("clock", "material") => wf_::clock_material(p, &mut pm, wf, hf, s, &now),
        ("clock", "materialAnalog") => wf_::clock_material_analog(p, &mut pm, wf, hf, s, &now),
        ("date", "compact") => wf_::date_compact(p, &mut pm, wf, hf, s, &now),
        ("date", _) => wf_::date_full(p, &mut pm, wf, hf, s, &now),
        ("usage", "bars") => wf_::usage_bars(p, &mut pm, wf, hf, s, &now),
        ("usage", _) => wf_::usage_rings(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk"), "circle") => wf_::metric_circle(p, &mut pm, wf, hf, s, &now, k),
        (k @ ("cpu" | "ram" | "temp" | "disk"), _) => wf_::metric_card(p, &mut pm, wf, hf, s, &now, k),
        ("battery", "circle") => wf_::battery_circle(p, &mut pm, wf, hf, s, &now),
        ("battery", "cell") => wf_::battery_cell(p, &mut pm, wf, hf, s, &now),
        ("battery", "tall") => wf_::battery_tall(p, &mut pm, wf, hf, s, &now),
        ("battery", "minimal") => wf_::battery_minimal(p, &mut pm, wf, hf, s, &now),
        ("battery", _) => wf_::battery_bar(p, &mut pm, wf, hf, s, &now),
        ("weather", "compact") => wf_::weather_compact(p, &mut pm, wf, hf, s, &now),
        ("weather", "round") => wf_::weather_round(p, &mut pm, wf, hf, s, &now),
        ("weather", _) => wf_::weather_full(p, &mut pm, wf, hf, s, &now),
        ("calendar", _) => wf_::calendar_month(p, &mut pm, wf, hf, s, &now),
        ("notes", _) => wf_::notes_card(p, &mut pm, wf, hf, s, &now),
        ("text", _) => wf_::text_plain(p, &mut pm, wf, hf, s, &now),
        ("image", f) => wf_::picture(p, &mut pm, wf, hf, s, &now, match f { "round" => 2, "rect" => 1, _ => 0 }),
        ("notifications", _) => wf_::notifications_list(p, &mut pm, wf, hf, s, &now),
        ("clock", _) => { let (main, accent, _) = crate::faces::inks(p, &now); crate::faces::stretched(p, &mut pm, wf, hf, &now, main, accent) }
        ("greeting", _) => crate::faces::greeting(p, &mut pm, wf, hf, &now),
        ("user", _) => return crate::faces::user(p, &mut pm, wf, hf, s, &now),
        ("media", "round") => return crate::faces::record(p, &mut pm, wf, hf, s, &now),
        ("media", "full") => return wf_::music_full(p, &mut pm, wf, hf, s, &now),
        ("media", "card") => return wf_::music_card(p, &mut pm, wf, hf, s, &now),
        ("media", "cover") => return wf_::music_cover(p, &mut pm, wf, hf, s, &now),
        ("media", "lyrics") => return wf_::music_lyrics(p, &mut pm, wf, hf, s, &now, c.lyrics),
        ("visualizer", f) => wf_::visualizer(p, &mut pm, wf, hf, s, &now, f),
        ("media", "karaoke") if !crate::lyrmask::picked("karaoke", o) && c.lyrics.is_some_and(|(l, _)| !l.lines.is_empty()) && !now.media.title.is_empty() => {
            let (l, cur) = c.lyrics.unwrap();
            crate::faces::lyric_karaoke(p, &mut pm, wf, hf, s, &now, l, cur, o["lyricsAlignment"].as_str().unwrap_or("center"));
        }
        ("media", "simpleLyrics" | "karaoke") => return crate::faces::lyric_lines(p, &mut pm, wf, hf, s, &now, c.lyrics, o["lyricsAlignment"].as_str().unwrap_or("left"), o["lyricsLines"].as_u64().unwrap_or(1) as usize),
        ("media", _) => return crate::faces::controls(p, &mut pm, wf, hf, s, &now),
        ("wellbeing", _) => {
            let d = well();
            let mut icons = |name: &str, px: u32| ICONS.with(|ic| {
                let mut ic = ic.borrow_mut();
                if ic.is_none() { *ic = Some(crate::icons::Icons::new("#ffffff")); }
                ic.as_mut()?.get(name, px).cloned()
            });
            match spec.face.as_str() {
                "ring" => wf_::wellbeing_ring(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
                "week" => wf_::wellbeing_week(p, &mut pm, wf, hf, s, &d, &now),
                "apps" => wf_::wellbeing_apps(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
                "dot" => crate::wdot::wellbeing(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
                _ => crate::faces::wellbeing(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
            }
        }
        ("github", _) => crate::github::paint(p, &mut pm, wf, hf, s, &now),
        (crate::wcustom::KIND, f) => return crate::wcustom::paint(p, &mut pm, wf, hf, s, &now, f, &spec.id),
        ("apps", f) => return crate::wapps::paint(p, &mut pm, wf, hf, s, &now, f),
        ("convert", _) => return crate::wconvert::paint(p, &mut pm, wf, hf, s, &now, &spec.id),
        ("download", _) => return crate::wdownload::paint(p, &mut pm, wf, hf, s, &now, &spec.id),
        (crate::wterm::KIND, _) => return crate::wterm::paint(p, &mut pm, wf, hf, s, &now, &spec.id),
        _ => {}
    }
    Vec::new()
}

/// an app's icon `px` across (an icon theme's name or a path), from the widgets' cache
pub fn app_icon(name: &str, px: u32) -> Option<Pixmap> {
    ICONS.with(|ic| {
        let mut ic = ic.borrow_mut();
        if ic.is_none() { *ic = Some(crate::icons::Icons::new("#ffffff")); }
        ic.as_mut()?.get(name, px).cloned()
    })
}

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// the widget gets frosted glass behind it (its Background "blur", when Effects has blur on)
pub fn glass(spec: &Spec) -> bool {
    if !crate::draw::blur_on() { return false; }
    // (a Dot look's card is solid unless its Background says otherwise)
    if spec.face == "dot" { return spec.opts["background"].as_str().unwrap_or(if spec.opts["dotTone"].as_str() == Some("glass") { "blur" } else { "normal" }) == "blur"; }
    crate::wspec::carded(&spec.kind, &spec.face) && spec.opts["background"].as_str().unwrap_or("blur") == "blur"
}
/// the shadow (or glow) a widget casts: its own Shadow setting, else Settings → Desktop's; None
/// when off. Its colour: its own Shadow colour, else the theme's shadow (a glow: the accent)
pub fn shadow_look(p: &crate::draw::Painter, spec: &Spec) -> Option<crate::shadow::Look> {
    // (the Manga look draws its own, whatever the settings say; the lock screen's design casts none)
    if spec.face == "manga" || of_lock(&spec.kind) { return None; }
    let opts = &spec.opts;
    let mode = opts["shadow"].as_str().filter(|m| ["off", "soft", "strong", "glow"].contains(m)).map(String::from)
        .unwrap_or_else(|| crate::settings::get("widgets.shadow").as_str().unwrap_or("off").to_string());
    let far = opts["shadowDistance"].as_f64().map(|d| d.clamp(0.0, 30.0) as f32);
    // (the shell's colours are kept blue first, as the screen's buffers want: turned back, as
    // look_in does, or a red accent's glow came out blue)
    let un = |c: tiny_skia::Color| { let c = c.to_color_u8(); (c.blue(), c.green(), c.red()) };
    crate::shadow::look_in(&p.colors).filter(|_| mode != "off").map(|mut l| {
        if !l.hard { l.alpha = (l.alpha * if mode == "strong" { 1.35 } else { 0.7 }).min(1.0); if mode == "strong" { l.blur *= 1.25; l.dy += 3.0; } }
        // (its own distance; a glow all round it)
        if let Some(d) = far { l.dy = d; }
        if mode == "glow" { l.rgb = un(p.colors.accent); l.alpha = 0.85; l.dy = 0.0; l.dx = 0.0; l.blur = l.blur.max(18.0); l.hard = false; }
        if opts["shadowColor"].as_str().is_some_and(|c| !c.is_empty()) { l.rgb = un(crate::faces::opt_col(p, opts, "shadowColor", p.colors.text)); }
        l
    })
}
/// a widget's picture (`pw` wide, premultiplied) has a card: solid at its four sides' middles
/// (two weren't enough: a line of text from edge to edge was taken for one, and glowed as a box)
pub fn has_card(canvas: &[u8], pw: i32, ph: i32, sc: i32) -> bool {
    let solid = |x: i32, y: i32| canvas.get(((y * pw + x) * 4 + 3) as usize).is_some_and(|a| *a > 24);
    pw > 8 && ph > 8 && solid(2 * sc, ph / 2) && solid(pw - 3 * sc, ph / 2) && solid(pw / 2, 2 * sc) && solid(pw / 2, ph - 3 * sc)
}

/// How long between two pictures of a song's straight line `wide` pixels across, `len` s long: as
/// often as its knob moves 0.3 of a pixel, four a second at least, 60 at most. A three-minute song's
/// knob goes 3 pixels a second, and the line was drawn 60 times for them
pub fn knob_step(len: f64, wide: f32) -> Duration {
    if len <= 0.0 { return Duration::from_millis(250); }
    Duration::from_secs_f64((len * 0.3 / wide.max(1.0) as f64).clamp(0.0145, 0.25))
}

/// How long between two pictures of a clock whose second hand sweeps (the clock `side` pixels
/// across): often enough that the hand's tip moves 0.6 of a pixel a picture at most, between 30
/// and 60 a second. It was 60 whatever the size: a 512 px clock's hand moved a third of a pixel a
/// picture, most of the drawing for nothing anyone could see
pub fn sweep_step(side: f32) -> Duration {
    let tip = std::f32::consts::TAU * side * 0.41 / 60.0;
    Duration::from_secs_f32(1.0 / (tip / 0.6).clamp(30.0, 60.0)) - Duration::from_micros(450)
}

thread_local! {
    /// the shadows of cards as last made for with_shadow (what says which, the picture): a card's
    /// shadow is its box's, the same whatever the card shows, and was worked out again with every
    /// second of a clock or a meter on the lock screen
    static CARD_SHADOWS: std::cell::RefCell<Vec<(String, std::rc::Rc<Vec<u8>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// the kept card shadows let go (the lock screen gone, the widget editor closed)
pub fn forget_shadows() { CARD_SHADOWS.with(|c| c.borrow_mut().clear()); }

/// a widget's picture (`face`, drawn `s` times its logical size) with its shadow or glow round it,
/// for where it's drawn in one with what's behind it (the lock screen, the widget editor): the
/// bigger picture and how far it reaches past the widget on each side (in its pixels). None: it
/// casts none
pub fn with_shadow(p: &crate::draw::Painter, face: &tiny_skia::Pixmap, spec: &Spec, s: f32) -> Option<(tiny_skia::Pixmap, i32)> {
    let l = shadow_look(p, spec)?;
    let (pw, ph) = (face.width(), face.height());
    let (lw, lh) = (pw as f32 / s, ph as f32 / s);
    let pad = crate::shadow::pad(&l);
    let room = (pad * s).ceil() as i32;
    let (bw, bh) = (pw + 2 * room as u32, ph + 2 * room as u32);
    let mut big = tiny_skia::Pixmap::new(bw, bh)?;
    let off = |d: f32| room - (pad * s).round() as i32 + (d * s).round() as i32;
    let whole = (s - s.round()).abs() < 0.01 && s >= 1.0;
    if has_card(face.data(), pw as i32, ph as i32, s.round() as i32) {
        // (its box's shadow: made once for a box this size with this look, then kept)
        let r = radius(spec) as f32;
        let key = format!("{pw} {ph} {s} {r} {l:?}");
        let kept = CARD_SHADOWS.with(|c| c.borrow().iter().find(|e| e.0 == key).map(|e| e.1.clone()));
        let pic = match kept {
            Some(pic) => pic,
            None => {
                let (spw, sph) = ((((lw + 2.0 * pad) * s).ceil() as u32).max(1), (((lh + 2.0 * pad) * s).ceil() as u32).max(1));
                let mut sp = vec![0u8; (spw * sph * 4) as usize];
                crate::shadow::paint(&mut sp, spw, sph, 1.0 / s, lw, lh, r, pad, &l, 1.0);
                // (set where it lies in the bigger picture; what would fall outside is left out)
                let mut pic = vec![0u8; (bw * bh * 4) as usize];
                let (ox, oy) = (off(l.dx), off(l.dy));
                let (x0, x1) = (ox.max(0), (ox + spw as i32).min(bw as i32));
                if x0 < x1 {
                    for y in oy.max(0)..(oy + sph as i32).min(bh as i32) {
                        let from = ((y - oy) * spw as i32 + (x0 - ox)) as usize * 4;
                        let to = (y * bw as i32 + x0) as usize * 4;
                        let n = (x1 - x0) as usize * 4;
                        pic[to..to + n].copy_from_slice(&sp[from..from + n]);
                    }
                }
                let pic = std::rc::Rc::new(pic);
                CARD_SHADOWS.with(|c| { let mut c = c.borrow_mut(); if c.len() >= 12 { c.remove(0); } c.push((key, pic.clone())); });
                pic
            }
        };
        if pic.len() == big.data().len() { big.data_mut().copy_from_slice(&pic); }
    } else if !l.hard && whole {
        // (what it draws casts it, its text, its rings, a hand that moves every frame: the quick way)
        crate::shadow::paint_under(big.data_mut(), bw as usize, bh as usize, room, face.data(), pw as usize, ph as usize, s.round() as usize, &l);
    } else {
        // (a hard shadow, a solid copy with sharp edges: a logical pixel a cell, then stretched to the picture's)
        let (spw, sph) = (((lw + 2.0 * pad) * s).ceil() as u32, ((lh + 2.0 * pad) * s).ceil() as u32);
        let m = crate::shadow::mask_of(face.data(), pw as usize, ph as usize, (s.round() as usize).max(1));
        let (mw, mh) = (((lw + 2.0 * pad).ceil() as u32).max(1), ((lh + 2.0 * pad).ceil() as u32).max(1));
        let mut small = tiny_skia::Pixmap::new(mw, mh)?;
        crate::shadow::paint_mask(small.data_mut(), mw, mh, 1.0, pad, &l, 1.0, &m);
        big.draw_pixmap(off(l.dx), off(l.dy), small.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(spw.max(1) as f32 / mw as f32, sph.max(1) as f32 / mh as f32), None);
    }
    crate::lock::blit(big.data_mut(), bw as usize, bh as usize, face, room, room);
    Some((big, room))
}

/// its corners as drawn (for the blur behind it and its shadow: its Rounding, else the look's own,
/// then Roundness and the style on its corner)
pub fn radius(spec: &Spec) -> i32 {
    match radius_base(spec) {
        Ok(base) => crate::faces::plate_r(&spec.opts, base, spec.w as f32, spec.h as f32).round() as i32,
        Err(r) => r,
    }
}

/// the look's own corner for its card (logical, Roundness in it), or Err(the corner as drawn) for
/// those whose shape is their own (round ones, the Dot look)
fn radius_base(spec: &Spec) -> Result<f32, i32> {
    let small = (spec.h as f32) < 100.0 || (spec.w as f32) < 140.0;
    if spec.face == "manga" { return Err(crate::wmanga::corner(&spec.opts, spec.w as f32, spec.h as f32, matches!(spec.kind.as_str(), "text" | "greeting")).round() as i32); }
    if matches!(spec.face.as_str(), "aero" | "aqua" | "darkaero") { return Err(crate::waero::corner(&spec.opts, spec.w as f32, spec.h as f32).round() as i32); }
    if spec.face == "paper" { return Err(crate::wpaper::corner(&spec.opts, spec.w as f32, spec.h as f32).round() as i32); }
    if spec.face == "dot" { return Err(crate::wdot::radius(spec.w as f32, spec.h as f32).round() as i32); }
    let base = match (spec.kind.as_str(), spec.face.as_str()) {
        ("user", _) => crate::draw::themed(24.0), ("media", "controls") => crate::draw::themed(26f32.min((spec.h as f32).min(120.0) / 2.0)),
        // (the round ones: their shadow, glow and blur round too, not a rounded square about them)
        ("clock", "analog" | "orbit") | ("cpu" | "ram" | "temp" | "disk" | "battery", "circle") | ("media", "round") | ("wellbeing", "ring") => return Err((spec.w.min(spec.h) as f32 / 2.0).round() as i32),
        ("cpu" | "ram" | "temp" | "disk", _) => crate::draw::theme_corner(80.0, if small { 10.0 } else { 12.0 }),
        ("battery", _) => crate::draw::theme_corner(80.0, 12.0),
        ("weather", "compact") => crate::draw::theme_corner(80.0, 14.0),
        ("usage" | "calendar" | "notes" | "apps" | "convert" | "download" | "terminal" | "custom", _) | ("wellbeing", "week" | "apps") | ("media", "lyrics" | "card") => crate::draw::theme_corner(80.0, 16.0),
        ("media", "full" | "cassette") => crate::draw::theme_corner(80.0, 14.0),
        ("notifications", _) => crate::draw::theme_corner(54.0, 8.0),
        _ => crate::draw::themed(26.0) };
    // (as the card is drawn: Roundness once, in `base`, or the widget's own Rounding exactly)
    Ok(base)
}

/// how far a card's content moves in from its edges (logical px), for a Rounding rounder than the
/// look's own: the faces place their text for that corner, and a rounder one cuts deeper into the
/// card (by 0.29 of the radius at the corner), so text near a corner stood outside the card
fn rounding_inset(spec: &Spec) -> Option<(f32, f32)> {
    let id = crate::wspec::face_id(&spec.kind, &spec.face);
    // (the notifications list draws a card per notification: its own rows; the battery's and the
    // meters' cards are filled by their level, right to the edge, their words well inside; the
    // leaning weather pill isn't a box; drawn already moved in: not again)
    let dot = spec.face == "dot";
    if !(crate::wspec::carded(&spec.kind, id) || dot) || matches!(spec.kind.as_str(), "notifications" | crate::wcustom::KIND) || (matches!(spec.kind.as_str(), "battery" | "cpu" | "ram" | "temp" | "disk") && id == "default") || (spec.kind == "weather" && id == "round") || crate::draw::look().square || spec.opts["_inset"].as_bool() == Some(true) { return None; }
    let (lw, lh) = (spec.w as f32, spec.h as f32);
    // (the corner it has against the one its look was laid out for: Roundness at its default, 12,
    // and no Rounding of its own. Both rounder ones, the global Roundness and its own Rounding, move
    // what's on it in; a squarer one leaves it where it is)
    let setting = crate::settings::current()["theme"]["radius"].as_f64().unwrap_or(12.0) as f32;
    let extra = if setting > 12.0 { crate::draw::radius() * (1.0 - 12.0 / setting) } else { 0.0 };
    let half = lw.min(lh) / 2.0;
    let (r, r0, base) = if dot {
        // (the Dot looks' card: a sixth of the widget, Roundness on it as the shell's boxes)
        let rd = crate::wdot::radius(lw, lh);
        let r = crate::draw::drawn_corner(rd, lw, lh);
        (r, (r - extra).max(rd.min(half)), 0.0)
    } else {
        let base = radius_base(spec).ok()?;
        (crate::faces::plate_r(&spec.opts, base, lw, lh), (base - extra).max(0.0).min(half), base)
    };
    // (smoothed corners reach further along the sides than round ones: a little more for them, and
    // two pixels so nothing just touches the curve)
    if r <= r0 + 0.5 { return None; }
    let e = ((r - r0) * (1.0 - std::f32::consts::FRAC_1_SQRT_2) * (1.0 + 0.6 * crate::draw::look().smooth) + 2.0).min(lw.min(lh) / 4.0);
    (e >= 1.0).then_some((e, base))
}

/// what's frosted behind the widget, as boxes on its surface: its card, with its corners. Some
/// cards aren't the whole widget: a dial in the middle, a leaning pill, a card for each notification
pub fn blur_shape(spec: &Spec, feed: usize) -> Vec<(i32, i32, i32, i32)> {
    let (w, h) = (spec.w as i32, spec.h as i32);
    match (spec.kind.as_str(), spec.face.as_str()) {
        ("clock", "analog" | "orbit") => { let side = w.min(h); let (ox, oy) = ((w - side) / 2, (h - side) / 2); crate::hub::round_rects(side, side, side / 2).into_iter().map(|(x, y, ww, hh)| (x + ox, y + oy, ww, hh)).collect() }
        ("notifications", _) => {
            let r = radius(&Spec { h: 54, ..spec.clone() });
            crate::wfaces::notification_rows(w as f32, h as f32, feed).into_iter().flat_map(|(_, ry, _, rh)| crate::hub::blur_rects(w, rh as i32, r).into_iter().map(move |(x, y, ww, hh)| (x, y + ry as i32, ww, hh))).collect()
        }
        ("weather", "round") => {
            // (a row at a time: what of it is inside the leaning pill)
            let (a, b, pw) = crate::wfaces::weather_pill(w as f32, h as f32);
            let r = pw / 2.0 - 1.0;
            (0..h).filter_map(|y| {
                let inside = |x: f32| { let (px, py) = (x + 0.5, y as f32 + 0.5); let (dx, dy) = (b.0 - a.0, b.1 - a.1); let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy).max(0.001)).clamp(0.0, 1.0);
                    let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py); qx * qx + qy * qy <= r * r };
                let x0 = (0..w).find(|x| inside(*x as f32))?;
                let x1 = (x0..w).rev().find(|x| inside(*x as f32))?;
                Some((x0, y, x1 - x0 + 1, 1))
            }).collect()
        }
        // (those whose shape is their own, round ones too, in any style)
        _ if radius_base(spec).is_err() => crate::hub::round_rects(w, h, radius(spec)),
        _ => crate::hub::blur_rects(w, h, radius(spec)),
    }
}

/// today's screen time as the card shows it: the total, yesterday's, the three apps used most
/// (name, icon), this week a day each (the shell's wellbeing record)
pub fn well() -> crate::faces::Well {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.local/state/monolith/next-wellbeing.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let day_of = |off: i64| {
        let tm = crate::wellpage::local_day(off);
        (format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday), tm.tm_wday)
    };
    let total = |k: &str| v["days"][k].as_object().map(|o| o.values().filter_map(|x| x.as_u64()).sum()).unwrap_or(0u64);
    let (today, wday) = day_of(0);
    let mut apps: Vec<(String, u64)> = v["days"][&today].as_object().map(|o| o.iter().map(|(k, s)| (k.clone(), s.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
    apps.sort_by(|a, b| b.1.cmp(&a.1));
    apps.truncate(5);
    let entries = crate::launcher::apps();
    let top = apps.into_iter().map(|(id, secs)| {
        let e = { let own = crate::appmatch::home(&id); entries.iter().find(|e| e.id.eq_ignore_ascii_case(&own)) };
        (crate::i18n::theirs(&e.map(|e| e.name.clone()).unwrap_or(id.clone())), e.map(|e| e.icon.clone()).filter(|i| !i.is_empty()).unwrap_or(id.clone()), secs)
    }).collect();
    let back = (wday as i64 + 6) % 7;
    let labels = crate::cc::day_heads().map(|d| d.chars().next().unwrap_or(' '));
    let week = (0..7).map(|i| { let (k, _) = day_of(i - back); crate::faces::Day { label: labels[i as usize], secs: total(&k), today: i == back, future: i > back } }).collect();
    let goal = {
        let n: serde_json::Value = std::fs::read_to_string(crate::settings::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        crate::settings::whole(&n["wellbeing"]["goal"]).unwrap_or(0) * 60
    };
    crate::faces::Well { total: total(&today), yesterday: total(&day_of(-1).0), top, week, goal }
}

/// the cover art (a local file), `px` square
pub fn art(path: &str, px: u32) -> Option<Pixmap> {
    let v = crate::wall::render(&std::path::PathBuf::from(path), px, px)?;
    Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(px, px)?)
}

#[cfg(test)]
mod cover_test {
    use super::*;

    /// a song's knob on a straight line: seldom for a long song, often for a short one, never more
    /// than 60 a second nor less than 4
    #[test]
    fn a_knob_is_drawn_as_often_as_it_moves() {
        let ms = |len: f64, wide: f32| knob_step(len, wide).as_millis();
        assert!((90..110).contains(&ms(180.0, 540.0)));
        assert_eq!((ms(3600.0, 540.0), ms(0.0, 540.0), ms(5.0, 900.0)), (250, 250, 14));
    }
    /// a small clock's hand is drawn 30 times a second, a big one's up to 60: never more than
    /// 0.6 of a pixel between two pictures
    #[test]
    fn a_sweeping_hand_is_drawn_as_often_as_shows() {
        let fps = |side: f32| 1.0 / (sweep_step(side).as_secs_f32() + 0.00045);
        assert!((fps(200.0) - 30.0).abs() < 0.1);
        assert!((fps(512.0) - 36.6).abs() < 0.5, "{}", fps(512.0));
        assert!((fps(1024.0) - 60.0).abs() < 0.1);
        for side in [300.0f32, 512.0, 700.0, 838.0] {
            let step = std::f32::consts::TAU * side * 0.41 / 60.0 / fps(side);
            assert!(step <= 0.61, "{side} px: {step} px a picture");
        }
    }

    /// a cover is a file here, or an https address kept in the cache; nothing else is taken
    #[test]
    fn a_cover_is_a_file_or_an_https_address() {
        assert_eq!(cover_of("file:///home/me/.cache/art/1.jpg"), Cover::File("/home/me/.cache/art/1.jpg".into()));
        assert_eq!(cover_of(""), Cover::None);
        assert_eq!(cover_of("file://relative.jpg"), Cover::None);
        assert_eq!(cover_of("http://example.com/a.jpg"), Cover::None);
        assert_eq!(cover_of("https://example.com/a b.jpg"), Cover::None);
        assert_eq!(cover_of("-o/tmp/x"), Cover::None);
        let (a, b) = (cover_of("https://i.scdn.co/image/abc"), cover_of("https://i.scdn.co/image/abd"));
        let Cover::Web(pa) = &a else { panic!("{a:?}") };
        assert!(pa.to_string_lossy().contains("/.cache/monolith/covers/"));
        // (the same address, the same file; another address, another)
        assert_eq!(a, cover_of("https://i.scdn.co/image/abc"));
        assert_ne!(a, b);
    }

    /// (a look at them: every widget and look drawn to $WIDGETS_DIR at the Roundness in $HOME's settings)
    #[test]
    #[ignore]
    fn draw_every_widget() {
        let Ok(dir) = std::env::var("WIDGETS_DIR") else { return };
        let media = Media { playing: true, title: "A song with a long name".into(), artist: "Someone".into(), pos: 40.0, len: 200.0, ..Default::default() };
        let sys = Sys { cpu: 34.0, mem: 52.0, gpu: 20.0, temp: 51.0, gpu_temp: 48.0, mem_used: 8 << 30, mem_total: 16 << 30, cpu_avg: 30.0 };
        let levels = [0.3f32; 32];
        let c = Ctx { sys, weather: None, feed: &[], editing: false, frost: false, media: &media, art: None, hover: None, notes: 2, volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold: None, fp: Fp::default() };
        let mut p = Painter::new();
        for k in crate::wspec::kinds(false) {
            for (face, _) in crate::wspec::faces(k.id) {
                let (w, h) = crate::wspec::default_size(k.id, face);
                eprintln!("drawing {} {}", k.id, face);
                if std::env::var("WIDGETS_SKIP").unwrap_or_default().split(',').any(|x| x == format!("{}-{}", k.id, face)) { continue; }
                let spec = Spec { id: "t".into(), kind: k.id.into(), face: face.into(), screen: String::new(), x: 0.0, y: 0.0, w: w as u32, h: h as u32, opts: serde_json::json!({"background": "normal"}), dh: 0.0 };
                let (pw, ph) = (w as u32, h as u32);
                let mut buf = vec![0u8; (pw * ph * 4) as usize];
                paint(&mut p, &mut buf, pw, ph, 1.0, &spec, &c);
                if let Some(pm) = tiny_skia::PixmapRef::from_bytes(&buf, pw, ph) { let _ = pm.to_owned().save_png(format!("{dir}/{}-{}.png", k.id, face)); }
            }
        }
    }
}

#[cfg(test)]
mod dock_player_test {
    use super::*;

    fn p(inst: &str, playing: bool, song: bool) -> (String, String, bool, bool) {
        (inst.to_string(), inst.split('.').next().unwrap_or("").to_string(), playing, song)
    }

    // (#62: Whatever is playing follows the one playing, stays on it paused, none with no song)
    #[test]
    fn whatever_is_playing() {
        let all = [p("firefox.instance9", false, true), p("spotify", true, true), p("mpv", true, true)];
        assert_eq!(choose(&all, None, ""), Some(1), "the first playing");
        assert_eq!(choose(&all, Some("mpv"), ""), Some(2), "the one shown before, while it plays");
        let paused = [p("firefox.instance9", false, true), p("spotify", false, true)];
        assert_eq!(choose(&paused, Some("spotify"), ""), Some(1), "kept while paused");
        assert_eq!(choose(&paused, Some("gone"), ""), Some(0), "gone: the first with a song");
        assert_eq!(choose(&[p("vlc", false, false)], None, ""), None, "no song: nothing");
        assert_eq!(choose(&[], Some("spotify"), ""), None);
    }

    // (#62: a player picked: that one only, by its name or an instance of it, song or not)
    #[test]
    fn a_player_picked() {
        let all = [p("spotify", true, true), p("firefox.instance1", false, true), p("firefox.instance2", true, true)];
        assert_eq!(choose(&all, None, "firefox"), Some(2), "its playing instance");
        assert_eq!(choose(&all, Some("firefox.instance1"), "Firefox"), Some(2), "playing first, any case");
        let quiet = [p("spotify", true, true), p("vlc", false, false)];
        assert_eq!(choose(&quiet, None, "vlc"), Some(1), "there without a song");
        assert_eq!(choose(&quiet, None, "mpv"), None, "not open");
        assert!(!is_player("firefoxdev", "firefoxdev", "firefox"));
        assert!(is_player("firefox.instance_1_2", "firefox", "firefox"));
    }
}

#[cfg(test)]
mod player_extras_test {
    // (#62: playerctl's volume, shuffle and repeat words; nothing where a player has none)
    #[test]
    fn extras() {
        assert_eq!(super::extras_of("0.5", "true", "Track"), (Some(0.5), Some(true), "Track".to_string()));
        assert_eq!(super::extras_of("1.7", "false", "None"), (Some(1.0), Some(false), "None".to_string()));
        assert_eq!(super::extras_of("", "", ""), (None, None, String::new()));
        assert_eq!(super::extras_of("NaN", "maybe", " Playlist "), (None, None, "Playlist".to_string()));
        let v = serde_json::json!({"dock": {"playerApp": "mpv"}});
        assert_eq!(super::follow_of(&v), "mpv", "its first name still read");
        let v = serde_json::json!({"media": {"follow": "spotify"}, "dock": {"playerApp": "mpv"}});
        assert_eq!(super::follow_of(&v), "spotify");
    }
}

#[cfg(test)]
mod stack_test {
    use super::Stack;
    fn run(l: &[(&str, Option<usize>)]) -> Vec<bool> { let mut s = Stack::default(); l.iter().map(|x| s.keeps(x.0, x.1)).collect() }
    #[test]
    fn surfaces_follow_the_lists_order() {
        // the same order, one gone from the middle, one added at the end: nothing made again
        assert_eq!(run(&[("A", Some(0)), ("A", Some(2)), ("A", None)]), [true, true, false]);
        // the first one moved to the front: only that one; the last one put behind: those over it
        assert_eq!(run(&[("A", Some(1)), ("A", Some(2)), ("A", Some(0))]), [true, true, false]);
        assert_eq!(run(&[("A", Some(2)), ("A", Some(0)), ("A", Some(1))]), [true, false, false]);
        // one made anew in the middle: what's over it too, on that screen only
        assert_eq!(run(&[("A", Some(0)), ("A", None), ("B", Some(1)), ("A", Some(3)), ("B", Some(4))]), [true, false, true, false, true]);
    }
}
