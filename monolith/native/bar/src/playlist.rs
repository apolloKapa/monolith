//! The wallpaper playlist, run as the shell runs it (core/Wall.qml, wallpaper.playlist = { on, mode:
//! every | times, minutes, from: pictures | live | all | favourites, order: random | order,
//! perScreen, times: [{ at, path }] }): a new wallpaper every few minutes, or the one set for the
//! time of day; each screen its own when perScreen is on. Looked at every 20 s, not in game mode.

use std::time::{Duration, Instant};

pub struct Playlist { next: Instant }

fn settings() -> serde_json::Value {
    (*crate::settings::current()).clone()
}
fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

/// a random other one from the pool (or, in order, the one after `p`)
fn next_from(pool: &[String], p: &str, avoid: &[String], in_order: bool) -> String {
    if pool.is_empty() { return String::new(); }
    // (in order: the next one no other screen has just got, while there's one: two screens on the
    // same picture both went to the same next one (#108))
    if in_order {
        let i = pool.iter().position(|x| x == p).map_or(0, |i| i + 1);
        return (0..pool.len()).map(|k| &pool[(i + k) % pool.len()]).find(|x| !avoid.contains(x)).unwrap_or(&pool[i % pool.len()]).clone();
    }
    let others: Vec<&String> = pool.iter().filter(|x| x.as_str() != p && !avoid.contains(x)).collect();
    // (nothing left but its own: that one stays, rather than the same picture on two screens (#826))
    if others.is_empty() && !avoid.is_empty() && !avoid.iter().any(|x| x == p) && pool.iter().any(|x| x == p) { return p.to_string(); }
    let from: Vec<&String> = if others.is_empty() { pool.iter().filter(|x| x.as_str() != p).collect() } else { others };
    if from.is_empty() { return pool[0].clone(); }
    from[(now_ms() as usize / 7 + avoid.len() * 13) % from.len()].clone()
}

impl Playlist {
    pub fn new() -> Playlist { Playlist { next: Instant::now() } }

    /// due every 20 s; `screens` are the monitors' names, `gaming` game mode
    pub fn tick(&mut self, screens: &[String], gaming: bool) {
        if Instant::now() < self.next { return; }
        self.next = Instant::now() + Duration::from_secs(20);
        let v = settings();
        let pl = &v["wallpaper"]["playlist"];
        if pl["on"].as_bool() != Some(true) || gaming { return; }
        if pl["mode"].as_str() == Some("times") {
            let (h, m, _) = crate::stats::clock_parts().0;
            let day = |off: i64| { let tm = crate::wellpage::local_day(off); format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday) };
            let todo = timed(&v["wallpaper"], (h * 60 + m) as i64, [day(0), day(-1)], there);
            if !todo.is_empty() { crate::settings::write_all(&todo); }
            return;
        }
        let every = pl["minutes"].as_u64().unwrap_or(30).max(1) * 60_000;
        let last = v["wallpaper"]["playlistLast"].as_u64().unwrap_or(0);
        if last == 0 { crate::settings::write("wallpaper.playlistLast", now_ms().into()); return; }
        // (turned while the clock was ahead (Windows sets it to local time): counted from now, not from then)
        if last > now_ms() + 60_000 { crate::settings::write("wallpaper.playlistLast", now_ms().into()); return; }
        if now_ms().saturating_sub(last) < every { return; }
        turn(&v, screens);
    }

    /// the next one now (`monolith wallpaper next`), the playlist on or not
    pub fn next_now(&mut self, screens: &[String]) { turn(&settings(), screens); }
}

/// what the picture set for this time of day needs written: nothing when its turn is done, or when
/// its file isn't there. `days`: today and yesterday
fn timed(w: &serde_json::Value, now: i64, days: [String; 2], there: impl Fn(&str) -> bool) -> Vec<(&'static str, serde_json::Value)> {
    // the latest entry at or before now (else last night's)
    let mins = |e: &serde_json::Value| -> Option<i64> { let mut p = e["at"].as_str()?.split(':'); Some(p.next()?.parse::<i64>().ok()? * 60 + p.next()?.parse::<i64>().ok()?) };
    let mut t: Vec<(i64, String)> = w["playlist"]["times"].as_array().into_iter().flatten().filter_map(|e| Some((mins(e)?, e["path"].as_str()?.to_string()))).filter(|(_, p)| !p.is_empty()).collect();
    // (by time only, the list's order kept: of two at one minute, the one added last wins.
    // Sorted by path too, Z.jpg won over A.jpg whichever came last (#750))
    t.sort_by_key(|x| x.0);
    let Some(cur) = t.iter().rev().find(|(m, _)| *m <= now).or(t.last()).cloned() else { return Vec::new() };
    // (each time's turn once, on its day: the day, the time and the picture kept. Only the
    // picture was, and after one picked by hand the next day's change was skipped (#109).
    // Before its time today, the turn is last night's)
    let at = format!("{} {:02}:{:02} {}", days[(cur.0 > now) as usize], cur.0 / 60, cur.0 % 60, cur.1);
    let applied = w["playlistApplied"].as_str().unwrap_or("");
    if applied == at { return Vec::new(); }
    let mark = ("wallpaper.playlistApplied", at.into());
    // (one kept the old way ("H:MM" and the picture), for this same turn: taken as done,
    // not done again over a picture chosen by hand since)
    let old_same = !applied.get(..4).is_some_and(|y| y.chars().all(|c| c.is_ascii_digit())) && applied.ends_with(&cur.1);
    // (a screen with its own picture counts as not on it yet: the turn puts every screen
    // on it. Only the shared one was looked at, and a screen kept its own (#749))
    let own = w["screens"].as_object().is_some_and(|o| o.values().any(|x| x.as_str().is_some_and(|x| !x.is_empty() && x != cur.1)));
    if old_same || (w["path"].as_str() == Some(cur.1.as_str()) && !own) { return vec![mark]; }
    // (its picture gone, or on a drive that isn't there: what's on stays, and it's looked for
    // again while it's still this one's turn (#827))
    if !there(&cur.1) { return Vec::new(); }
    // (the turn's mark and its picture written in one go: marked first, a picture that then
    // couldn't be written was skipped for good (#828))
    vec![mark, ("wallpaper.path", cur.1.into()), ("wallpaper.screens", serde_json::json!({}))]
}

/// on to the next wallpaper: from the playlist's pool (pictures when it has none), each screen
/// its own when perScreen is on
fn turn(v: &serde_json::Value, screens: &[String]) {
        let pl = &v["wallpaper"]["playlist"];
        let path = v["wallpaper"]["path"].as_str().unwrap_or("").to_string();
        // the pool: pictures, live ones, all, or the favourites that are there
        // (a scene or a web page only while what plays them is here: else it's a small still picture)
        let scenes = crate::wengine::player().is_some();
        let all: Vec<String> = crate::wallpick::list().iter().map(|p| p.to_string_lossy().to_string()).filter(|p| scenes || !crate::wall::is_scene(p)).collect();
        let pool: Vec<String> = match pl["from"].as_str().unwrap_or("pictures") {
            // (GIFs are live, as the picker and the desktop play them: a pictures-only list put one on (#368))
            "live" => all.iter().filter(|p| crate::wall::is_live(p)).cloned().collect(),
            "all" => all.clone(),
            "favourites" => v["wallpaper"]["favourites"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).filter(|f| all.contains(f)).collect(),
            _ => all.iter().filter(|p| !crate::wall::is_live(p)).cloned().collect(),
        };
        if pool.is_empty() { return; }
        let last = ("wallpaper.playlistLast", serde_json::Value::from(now_ms()));
        let order = pl["order"].as_str() == Some("order");
        if pl["perScreen"].as_bool() == Some(true) && screens.len() > 1 {
            let picked = picks(&v["wallpaper"], &pool, screens, order);
            let own: serde_json::Map<String, serde_json::Value> = screens.iter().zip(&picked).skip(1).map(|(s, p)| (s.replace('.', "_"), p.clone().into())).collect();
            crate::settings::write_all(&[last, ("wallpaper.path", picked[0].clone().into()), ("wallpaper.screens", own.into())]);
        } else { crate::settings::write_all(&[last, ("wallpaper.path", next_from(&pool, &path, &[], order).into()), ("wallpaper.screens", serde_json::json!({}))]); }
}

/// each screen's next picture from the pool
fn picks(w: &serde_json::Value, pool: &[String], screens: &[String], order: bool) -> Vec<String> {
    let mut picked: Vec<String> = Vec::new();
    for s in screens {
        // (looked up as the desktop does: an older setting may hold the screen's name with its dot (#829))
        let cur = crate::wall::screen_own(w, s).or(w["path"].as_str()).unwrap_or("").to_string();
        let n = next_from(pool, &cur, &picked, order);
        picked.push(n);
    }
    picked
}

/// a picture (or video) that can be read now
fn there(p: &str) -> bool { std::path::Path::new(p).is_file() && std::fs::File::open(p).is_ok() }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn l(x: &[&str]) -> Vec<String> { x.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn two_screens_never_share_a_picture_while_there_are_two() {
        let pool = l(&["A", "B"]);
        let (mut a, mut b) = ("A".to_string(), "A".to_string());
        for _ in 0..6 {
            let p = picks(&json!({ "path": a, "screens": { "two": b } }), &pool, &l(&["one", "two"]), false);
            assert_ne!(p[0], p[1]);
            (a, b) = (p[0].clone(), p[1].clone());
        }
        // (one picture alone: nothing else to show)
        assert_eq!(picks(&json!({ "path": "A" }), &l(&["A"]), &l(&["one", "two"]), false), l(&["A", "A"]));
        // (a screen's own picture under its name as it is, in order: on from that one)
        let w = json!({ "path": "A", "screens": { "HDMI.1": "B" } });
        assert_eq!(picks(&w, &l(&["A", "B", "C"]), &l(&["HDMI.1", "DP-2"]), true)[0], "C");
    }

    #[test]
    fn a_timed_picture_that_is_not_there_changes_nothing() {
        let w = json!({ "path": "/own.png", "screens": { "DP-1": "/mine.png" }, "playlist": { "times": [{ "at": "08:00", "path": "/day.png" }, { "at": "20:00", "path": "/night.png" }] } });
        let days = || ["2026-12-17".to_string(), "2026-12-16".to_string()];
        assert!(timed(&w, 9 * 60, days(), |_| false).is_empty());
        // (there again while it's still its turn)
        let todo = timed(&w, 9 * 60 + 30, days(), |_| true);
        assert_eq!(todo[0], ("wallpaper.playlistApplied", json!("2026-12-17 08:00 /day.png")));
        assert_eq!(todo[1], ("wallpaper.path", json!("/day.png")));
        assert_eq!(todo[2], ("wallpaper.screens", json!({})));
        // (before the first time of the day: last night's, once)
        assert_eq!(timed(&w, 60, days(), |_| true)[0].1, json!("2026-12-16 20:00 /night.png"));
        let mut done = w.clone();
        done["playlistApplied"] = json!("2026-12-16 20:00 /night.png");
        assert!(timed(&done, 60, days(), |_| true).is_empty());
    }
}
