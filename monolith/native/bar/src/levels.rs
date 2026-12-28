//! Each output's and microphone's level kept over a log out or a restart (#113). The sound server
//! saves them itself (WirePlumber), but only a second after the last change: a level set right
//! before the end is lost, and it comes back as it was before. So the last one is written down here
//! at once, and put back when the server starts anew, only where it's sure that it went missing:
//! it was too new to be saved, or the server has it saved and didn't put it on. A level changed on
//! another desktop, or by something of yours at login, stays as it is.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// how long the server takes to save one (a second), with room
const SAVED: Duration = Duration::from_secs(3);
/// what's there when a server starts: given this long to get its saved level, first
const OWN: Duration = Duration::from_millis(1500);
/// later than this it isn't the start any more: what's plugged in then has a server that knows it
const START: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
struct Dev { mic: bool, name: String, card: String, port: String, vol: Vec<u32>, mute: bool }
impl Dev {
    fn key(&self) -> String { format!("{}:{}:{}", if self.mic { "mic" } else { "out" }, self.name, self.port) }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept { vol: Vec<u32>, mute: bool, #[serde(default)] fresh: bool }
/// what's written down: which run of the sound server it's from (its cookie), and the levels
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Book { server: String, levels: BTreeMap<String, Kept> }

/// what's only known while it runs
#[derive(Default)]
struct Now {
    /// since when this server is known to be there (None: it was there before the shell started again)
    began: Option<Instant>,
    /// waiting for the server's own saved level: since when, and what that is
    waits: HashMap<String, (Instant, Option<Vec<u32>>)>,
    known: std::collections::HashSet<String>,
    changed: HashMap<String, Instant>,
}

/// (to a hair: a level goes through a cube root and back)
fn same(a: &[u32], b: &[u32]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 330) }

/// one look at what's there: the levels to put back. `saved`: what the server has saved for one
fn look(book: &mut Book, now: &mut Now, server: &str, devs: &[Dev], at: Instant, saved: impl Fn(&Dev) -> Option<Vec<u32>>) -> Vec<(Dev, Kept)> {
    if book.server != server {
        book.server = server.to_string();
        *now = Now { began: Some(at), ..Default::default() };
    }
    let mut back = Vec::new();
    for d in devs {
        let key = d.key();
        let is = Kept { vol: d.vol.clone(), mute: d.mute, fresh: false };
        if !now.known.contains(&key) {
            let start = now.began.is_some_and(|b| at.duration_since(b) < START) || now.waits.contains_key(&key);
            if let (true, Some(was)) = (start, book.levels.get(&key).cloned()) {
                let (since, had) = now.waits.entry(key.clone()).or_insert_with(|| (at, saved(d))).clone();
                if at.duration_since(since) < OWN { continue; }
                now.waits.remove(&key);
                now.known.insert(key.clone());
                let lost = was.fresh || had.is_some_and(|h| same(&h, &was.vol));
                // (never switched on by itself: a microphone or a loudspeaker found off stays off)
                if lost && was.vol.len() == d.vol.len() && (!same(&was.vol, &d.vol) || (was.mute && !d.mute)) {
                    back.push((d.clone(), was.clone()));
                    now.changed.insert(key.clone(), at);
                    book.levels.insert(key, Kept { mute: was.mute || d.mute, fresh: true, ..was });
                    continue;
                }
                book.levels.insert(key, is);
                continue;
            }
            now.known.insert(key.clone());
            // (the shell started again: a change just before that isn't saved for sure yet)
            if let Some(k) = book.levels.get(&key) { if k.fresh { now.changed.insert(key.clone(), at); } }
        }
        let was = book.levels.get(&key);
        if was.is_none_or(|w| w.vol != is.vol || w.mute != is.mute) {
            let new = was.is_some();
            if new { now.changed.insert(key.clone(), at); }
            book.levels.insert(key, Kept { fresh: new, ..is });
        } else if now.changed.get(&key).is_some_and(|c| at.duration_since(*c) >= SAVED) {
            now.changed.remove(&key);
            if let Some(k) = book.levels.get_mut(&key) { k.fresh = false; }
        }
    }
    back
}

fn state(of: &str) -> std::path::PathBuf {
    std::env::var("XDG_STATE_HOME").ok().filter(|x| x.starts_with('/')).map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state")).join(of)
}

fn pactl(args: &[&str]) -> Option<String> {
    let o = Command::new("pactl").env_remove("LC_ALL").env("LC_MESSAGES", "C").env("LC_NUMERIC", "C").env_remove("LANGUAGE").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn read(list: &str, mic: bool) -> Vec<Dev> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(list) else { return Vec::new() };
    v.as_array().into_iter().flatten().filter_map(|d| {
        let name = d["name"].as_str()?;
        // (what an output plays isn't a microphone; a headset keeps its level itself)
        if name.ends_with(".monitor") || name.starts_with("bluez_") || crate::eq::ours(name) { return None; }
        let vol: Vec<u32> = d["channel_map"].as_str()?.split(',').map(|c| d["volume"][c.trim()]["value"].as_u64().map(|v| v as u32)).collect::<Option<_>>()?;
        if vol.is_empty() { return None; }
        Some(Dev { mic, name: name.into(), card: d["properties"]["device.name"].as_str().unwrap_or("").into(), port: d["active_port"].as_str().unwrap_or("").into(), vol, mute: d["mute"].as_bool()? })
    }).collect()
}

/// the level WirePlumber has saved for it: "CARD:output:PORT={…"channelVolumes":[0.34, 0.34]…}", as
/// loudness (the cube of what's shown)
fn saved_in(file: &str, d: &Dev) -> Option<Vec<u32>> {
    if d.card.is_empty() || d.port.is_empty() { return None; }
    let head = format!("{}:{}:{}=", d.card, if d.mic { "input" } else { "output" }, d.port);
    let v: serde_json::Value = serde_json::from_str(file.lines().find_map(|l| l.strip_prefix(&head))?).ok()?;
    Some(v["channelVolumes"].as_array()?.iter().filter_map(|x| x.as_f64()).map(|x| (x.max(0.0).cbrt() * 65536.0).round() as u32).collect())
}

fn put(d: &Dev, k: &Kept) {
    let (kind, vols) = (if d.mic { "source" } else { "sink" }, k.vol.iter().map(u32::to_string).collect::<Vec<_>>());
    let mut a: Vec<&str> = Vec::new();
    let set = format!("set-{kind}-volume");
    a.push(&set); a.push(&d.name); a.extend(vols.iter().map(String::as_str));
    let _ = pactl(&a);
    if k.mute && !d.mute { let _ = pactl(&[&format!("set-{kind}-mute"), &d.name, "1"]); }
    eprintln!("levels: {} put back as it was left (the sound server had lost it)", if d.mic { "a microphone" } else { "an output" });
}

/// for as long as the shell runs
pub fn watch() {
    let lines = crate::pulse::listen();
    std::thread::spawn(move || {
        let file = state("monolith").join("levels.json");
        let mut book: Book = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let (mut now, mut server) = (Now::default(), String::new());
        let mut wait = Duration::ZERO;
        loop {
            match lines.recv_timeout(wait) {
                Ok(l) => {
                    // (a new server says so first: pulse.rs)
                    let mut anew = l.contains(" server ");
                    let mut ours = anew || l.contains(" sink ") || l.contains(" source ");
                    // (a slider dragged says it many times: once it's quiet, or a few times a second)
                    let from = Instant::now();
                    while let Ok(l) = lines.recv_timeout(Duration::from_millis(100)) {
                        anew |= l.contains(" server ");
                        ours |= anew || l.contains(" sink ") || l.contains(" source ");
                        if from.elapsed() > Duration::from_millis(300) { break; }
                    }
                    if anew { server.clear(); }
                    if !ours { continue; }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            wait = Duration::from_secs(3600);
            if !crate::audio::pulse_ok() { continue; }
            if server.is_empty() {
                match pactl(&["info"]).and_then(|t| t.lines().find_map(|l| l.strip_prefix("Cookie:").map(|c| c.trim().to_string()))) { Some(c) => server = c, None => continue }
            }
            let (Some(o), Some(m)) = (pactl(&["-f", "json", "list", "sinks"]), pactl(&["-f", "json", "list", "sources"])) else { server.clear(); continue };
            let mut devs = read(&o, false);
            devs.extend(read(&m, true));
            let was = book.clone();
            let own = std::cell::OnceCell::new();
            let back = look(&mut book, &mut now, &server, &devs, Instant::now(), |d| saved_in(own.get_or_init(|| std::fs::read_to_string(state("wireplumber").join("default-routes")).unwrap_or_default()), d));
            if book != was {
                if let Some(d) = file.parent() { let _ = std::fs::create_dir_all(d); }
                if let Ok(t) = serde_json::to_string(&book) { crate::secure::write_private(&file, t.as_bytes()); }
            }
            for (d, k) in &back { put(d, k); }
            // (one is waited for, or not saved for sure yet: looked at once more)
            if !now.waits.is_empty() { wait = Duration::from_millis(500); } else if !now.changed.is_empty() { wait = SAVED; }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dev(v: u32) -> Dev { Dev { mic: false, name: "alsa_output.a".into(), card: "alsa_card.a".into(), port: "speaker".into(), vol: vec![v, v], mute: false } }
    fn ms(t: Instant, m: u64) -> Instant { t + Duration::from_millis(m) }
    /// a day at 30000, a change to 50000 `before` ms before the end, and the next start at `then`,
    /// with `saved` in the server's file: what's put back
    fn next_day(before: u64, then: Dev, saved: Option<u32>) -> (Vec<(Dev, Kept)>, Book) {
        let t = Instant::now();
        let (mut book, mut now) = (Book::default(), Now::default());
        let none = |_: &Dev| None;
        look(&mut book, &mut now, "a", &[dev(30000)], t, none);
        look(&mut book, &mut now, "a", &[dev(30000)], ms(t, 5000), none);
        look(&mut book, &mut now, "a", &[dev(50000)], ms(t, 9000), none);
        if before > 3000 { look(&mut book, &mut now, "a", &[dev(50000)], ms(t, 9000 + before), none); }
        // (the shell starts too)
        let mut now = Now::default();
        let has = |_: &Dev| saved.map(|v| vec![v, v]);
        assert!(look(&mut book, &mut now, "b", &[then.clone()], ms(t, 60000), has).is_empty());
        let r = look(&mut book, &mut now, "b", &[then], ms(t, 61600), has);
        (r, book)
    }

    #[test]
    fn a_level_set_right_before_the_end_comes_back() {
        let (back, book) = next_day(400, dev(30000), Some(30000));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].1.vol, vec![50000, 50000]);
        assert_eq!(book.levels.values().next().unwrap().vol, vec![50000, 50000]);
        // (saved by the server after all: nothing to do)
        assert!(next_day(400, dev(50000), Some(50000)).0.is_empty());
    }

    #[test]
    fn one_the_server_has_saved_and_did_not_put_on_comes_back_and_one_changed_elsewhere_stays() {
        assert_eq!(next_day(5000, dev(26000), Some(50100)).0.len(), 1);
        let (back, book) = next_day(5000, dev(20000), Some(20000));
        assert!(back.is_empty());
        assert_eq!(book.levels.values().next().unwrap().vol, vec![20000, 20000]);
        assert!(next_day(5000, dev(20000), None).0.is_empty());
    }

    #[test]
    fn nothing_is_switched_on_and_what_is_plugged_in_later_is_left_alone() {
        // (found off: its level comes back, and it stays off)
        let off = Dev { mute: true, ..dev(30000) };
        let (back, book) = next_day(400, off, None);
        assert_eq!(back.len(), 1);
        assert!(book.levels.values().next().unwrap().mute);
        let t = Instant::now();
        let mut book = Book { server: "a".into(), levels: [(dev(1).key(), Kept { vol: vec![50000, 50000], mute: false, fresh: true })].into() };
        let mut now = Now::default();
        look(&mut book, &mut now, "b", &[], t, |_| None);
        assert!(look(&mut book, &mut now, "b", &[dev(30000)], ms(t, 40000), |_| None).is_empty());
        assert!(look(&mut book, &mut now, "b", &[dev(30000)], ms(t, 42000), |_| None).is_empty());
        // (the shell started again in the same login: nothing is touched)
        let mut book = Book { server: "a".into(), levels: [(dev(1).key(), Kept { vol: vec![50000, 50000], mute: false, fresh: true })].into() };
        let mut now = Now::default();
        for m in [0, 2000, 6000] { assert!(look(&mut book, &mut now, "a", &[dev(30000)], ms(t, m), |_| Some(vec![50000, 50000])).is_empty()); }
    }

    /// (by hand, with a sound server of its own: h-harness/sound/live.sh)
    #[test]
    #[ignore]
    fn live() { watch(); std::thread::sleep(Duration::from_secs_f32(std::env::var("SECS").unwrap().parse().unwrap())); }

    #[test]
    fn the_sound_servers_words_are_read() {
        let l = r#"[{"name":"alsa_output.a","channel_map":"front-left,front-right","mute":false,"active_port":"speaker","properties":{"device.name":"alsa_card.a"},"volume":{"front-right":{"value":3},"front-left":{"value":2}}},
          {"name":"alsa_output.a.monitor","channel_map":"mono","mute":false,"active_port":null,"properties":{},"volume":{"mono":{"value":2}}},{"name":"bluez_output.x","channel_map":"mono","mute":false,"volume":{"mono":{"value":2}}}]"#;
        let d = read(l, false);
        assert_eq!((d.len(), d[0].vol.clone(), d[0].card.as_str()), (1, vec![2, 3], "alsa_card.a"));
        let f = "[default-routes]\nalsa_card.a:output:speaker={\"channelVolumes\":[0.343, 0.343], \"mute\":false}\nalsa_card.a:profile:x=[\"speaker\"]\n";
        assert!(same(&saved_in(f, &d[0]).unwrap(), &[45875, 45875]));
        assert_eq!(saved_in("", &d[0]), None);
    }
}
