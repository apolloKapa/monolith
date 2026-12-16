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
        let path = v["wallpaper"]["path"].as_str().unwrap_or("").to_string();
        if pl["mode"].as_str() == Some("times") {
            // the latest entry at or before now (else last night's)
            let (h, m, _) = crate::stats::clock_parts().0;
            let now = (h * 60 + m) as i64;
            let mins = |e: &serde_json::Value| -> Option<i64> { let mut p = e["at"].as_str()?.split(':'); Some(p.next()?.parse::<i64>().ok()? * 60 + p.next()?.parse::<i64>().ok()?) };
            let mut t: Vec<(i64, String)> = pl["times"].as_array().into_iter().flatten().filter_map(|e| Some((mins(e)?, e["path"].as_str()?.to_string()))).filter(|(_, p)| !p.is_empty()).collect();
            if t.is_empty() { return; }
            // (by time only, the list's order kept: of two at one minute, the one added last wins.
            // Sorted by path too, Z.jpg won over A.jpg whichever came last (#750))
            t.sort_by_key(|x| x.0);
            let cur = t.iter().rev().find(|(m, _)| *m <= now).unwrap_or(t.last().unwrap()).clone();
            // (each time's turn once, on its day: the day, the time and the picture kept. Only the
            // picture was, and after one picked by hand the next day's change was skipped (#109).
            // Before its time today, the turn is last night's)
            let tm = crate::wellpage::local_day(if cur.0 <= now { 0 } else { -1 });
            let at = format!("{:04}-{:02}-{:02} {:02}:{:02} {}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, cur.0 / 60, cur.0 % 60, cur.1);
            let applied = v["wallpaper"]["playlistApplied"].as_str().unwrap_or("");
            if applied != at {
                // (one kept the old way ("H:MM" and the picture), for this same turn: taken as done,
                // not done again over a picture chosen by hand since)
                let old_same = !applied.get(..4).is_some_and(|y| y.chars().all(|c| c.is_ascii_digit())) && applied.ends_with(&cur.1);
                crate::settings::write("wallpaper.playlistApplied", at.into());
                // (a screen with its own picture counts as not on it yet: the turn puts every screen
                // on it. Only the shared one was looked at, and a screen kept its own (#749))
                let own = v["wallpaper"]["screens"].as_object().is_some_and(|o| o.values().any(|x| x.as_str().is_some_and(|x| !x.is_empty() && x != cur.1)));
                if (path != cur.1 || own) && !old_same { set(&cur.1); }
            }
            return;
        }
        let every = pl["minutes"].as_u64().unwrap_or(30).max(1) * 60_000;
        let last = v["wallpaper"]["playlistLast"].as_u64().unwrap_or(0);
        if last == 0 { crate::settings::write("wallpaper.playlistLast", now_ms().into()); return; }
        if now_ms().saturating_sub(last) < every { return; }
        turn(&v, screens);
    }

    /// the next one now (`monolith wallpaper next`), the playlist on or not
    pub fn next_now(&mut self, screens: &[String]) { turn(&settings(), screens); }
}

/// on to the next wallpaper: from the playlist's pool (pictures when it has none), each screen
/// its own when perScreen is on
fn turn(v: &serde_json::Value, screens: &[String]) {
        let pl = &v["wallpaper"]["playlist"];
        let path = v["wallpaper"]["path"].as_str().unwrap_or("").to_string();
        // the pool: pictures, live ones, all, or the favourites that are there
        let all: Vec<String> = crate::wallpick::list().iter().map(|p| p.to_string_lossy().to_string()).collect();
        let pool: Vec<String> = match pl["from"].as_str().unwrap_or("pictures") {
            // (GIFs are live, as the picker and the desktop play them: a pictures-only list put one on (#368))
            "live" => all.iter().filter(|p| crate::wall::is_live(p)).cloned().collect(),
            "all" => all.clone(),
            "favourites" => v["wallpaper"]["favourites"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).filter(|f| all.contains(f)).collect(),
            _ => all.iter().filter(|p| !crate::wall::is_live(p)).cloned().collect(),
        };
        if pool.is_empty() { return; }
        crate::settings::write("wallpaper.playlistLast", now_ms().into());
        let order = pl["order"].as_str() == Some("order");
        if pl["perScreen"].as_bool() == Some(true) && screens.len() > 1 {
            let mut picked: Vec<String> = Vec::new();
            for s in screens {
                let cur = v["wallpaper"]["screens"][s.replace('.', "_")].as_str().filter(|x| !x.is_empty()).unwrap_or(&path).to_string();
                let n = next_from(&pool, &cur, &picked, order);
                picked.push(n);
            }
            set(&picked[0]);
            for (s, p) in screens.iter().zip(&picked).skip(1) { crate::settings::write(&format!("wallpaper.screens.{}", s.replace('.', "_")), p.clone().into()); }
        } else { set(&next_from(&pool, &path, &[], order)); }
}

/// the wallpaper for every screen (each screen's own choice cleared), as the shell's Wall.set
fn set(p: &str) {
    crate::settings::write("wallpaper.path", p.into());
    crate::settings::write("wallpaper.screens", serde_json::json!({}));
}
