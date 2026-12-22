//! The GitHub widget (the shell's wall/faces/GithubGrid + core/GitHub): someone's contributions as
//! GitHub's grid of squares, weeks across and weekdays down, each square as bright as the day was
//! busy, and the year's total under it. Whose: Settings → Desktop → GitHub widget. Read from the
//! public github-contributions-api (as the shell did) on a thread, again every half hour.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;

/// a day: its date ("2026-12-02"), how many contributions, how busy (0..4)
#[derive(Clone, Debug, Default)]
pub struct Day { pub date: String, pub count: u64, pub level: u8 }

/// what's known: for whom, the days (oldest first), the total, when to ask again, whether the
/// last ask failed and whether a read for this user has come in at all
#[derive(Default)]
struct Got { user: String, days: Vec<Day>, total: u64, next: Option<Instant>, failed: bool, asking: bool, loaded: bool }

static GOT: Mutex<Got> = Mutex::new(Got { user: String::new(), days: Vec::new(), total: 0, next: None, failed: false, asking: false, loaded: false });

/// whose contributions to show (Settings → Desktop → GitHub widget): GitHub's own rules for a name
fn user() -> String {
    let u = crate::settings::current()["widgets"]["github"]["user"].as_str().unwrap_or("").trim().to_string();
    if !u.is_empty() && u.len() <= 39 && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { u } else { String::new() }
}

/// what the widget shows: the days, the total, whether the last ask failed, for whom, and whether
/// they've been read for them (not: still loading, or failed before any came in)
pub struct Seen { pub days: Vec<Day>, pub total: u64, pub failed: bool, pub user: String, pub loaded: bool }

/// a read that came in: its days and total, None when the answer wasn't GitHub's list at all (an
/// error page, another shape): an empty list is a year with none, not "Loading…" for good (#509)
fn parse(v: &serde_json::Value) -> Option<(Vec<Day>, u64)> {
    let list = v["contributions"].as_array()?;
    let days: Vec<Day> = list.iter().map(|d| Day {
        date: d["date"].as_str().unwrap_or("").to_string(),
        count: d["count"].as_u64().unwrap_or(0),
        level: d["level"].as_u64().unwrap_or(0).min(4) as u8,
    }).collect();
    let total = v["total"]["lastYear"].as_u64().unwrap_or_else(|| days.iter().map(|d| d.count).sum());
    Some((days, total))
}

/// the days known for the user set now (asked for on a thread when there are none yet or they're
/// half an hour old). Something new: GEN goes up, the widget draws again
pub fn days() -> Seen {
    let u = user();
    // (the half-hour's ask is its own: GEN goes up when one is due, so the widget draws and asks.
    // It was only looked at when the widget was drawn, and a desktop nothing else changed on
    // never asked again (#507))
    static TICK: std::sync::Once = std::sync::Once::new();
    TICK.call_once(|| { std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(60));
        let due = GOT.lock().map(|g| !g.asking && !g.user.is_empty() && g.next.is_some_and(|t| Instant::now() >= t)).unwrap_or(false);
        if due { GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    }); });
    let mut g = GOT.lock().unwrap_or_else(|e| e.into_inner());
    let stale = g.user != u || g.next.is_none_or(|t| Instant::now() >= t);
    if !u.is_empty() && stale && !g.asking && !crate::net::off() {
        g.asking = true;
        let who = u.clone();
        std::thread::spawn(move || {
            let url = format!("https://github-contributions-api.jogruber.de/v4/{who}?y=last");
            let out = crate::net::curl().args(["-fsSL", "--proto", "=https", "--max-time", "15", &url]).output();
            let parsed = out.ok().filter(|o| o.status.success()).and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()).and_then(|v| parse(&v));
            let mut g = GOT.lock().unwrap_or_else(|e| e.into_inner());
            g.asking = false;
            // (another user's days are never kept under this name: a failed first ask for a new
            // name showed the old one's chart under it (#506))
            if g.user != who { g.days.clear(); g.total = 0; g.loaded = false; }
            g.user = who;
            match parsed {
                Some((days, total)) => {
                    g.days = days;
                    g.total = total;
                    g.failed = false;
                    g.loaded = true;
                    g.next = Some(Instant::now() + Duration::from_secs(1800));
                }
                // (a failure asks again in two minutes, not half an hour (#508))
                None => { g.failed = true; g.next = Some(Instant::now() + Duration::from_secs(120)); }
            }
            GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
    if g.user != u { return Seen { days: Vec::new(), total: 0, failed: false, user: u, loaded: false }; }
    Seen { days: g.days.clone(), total: g.total, failed: g.failed, user: u, loaded: g.loaded }
}

/// goes up when new days come in (the widget's drawing depends on it)
pub static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// asked for again at the next drawing (Internet lookups switched)
pub fn again() {
    GOT.lock().unwrap_or_else(|e| e.into_inner()).next = None;
    GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the widget: its title, the grid (as many recent weeks as fit), the total
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &crate::faces::Now) {
    crate::faces::plate(p, pm, 0.0, 0.0, w, h, s, n, 22.0);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let Seen { days, total, failed, user: u, loaded } = days();
    let pad = 18.0 * s;
    crate::cc::glyph_f(p, pm, "commit", (pad + 9.0 * s) / s, (pad + 9.0 * s) / s, 18.0, accent, s, true);
    let name = if u.is_empty() { "Set your GitHub name in Settings" } else { u.as_str() };
    p.text_k(pm, name, pad + 26.0 * s, pad + 9.0 * s, 13.0 * s, if u.is_empty() { sub } else { text }, 5);
    let bottom_room = 28.0 * s;
    let (gx, gy) = (pad, pad + 30.0 * s);
    let (gw, gh) = (w - 2.0 * pad, h - gy - pad - bottom_room);
    if days.is_empty() {
        let msg = if u.is_empty() { "" } else if loaded { "No contributions in the last year" } else if crate::net::off() { crate::net::OFF } else if failed { "Couldn't reach GitHub" } else { "Loading…" };
        let mw = p.width(msg, 12.0 * s);
        p.text(pm, msg, (w - mw) / 2.0, gy + gh / 2.0, 12.0 * s, sub, false);
        return;
    }
    // the grid: weeks across (the newest at the right), Sunday at the top as GitHub has it
    // (seven rows and six gaps in the room: a gap is 0.22 of a square)
    let cell = (gh / (7.0 + 6.0 * 0.22)).min(16.0 * s).max(3.0 * s);
    let gap = cell * 0.22;
    let weeks_fit = (((gw + gap) / (cell + gap)).floor() as usize).max(1);
    let cols = weeks(&days);
    let shown = &cols[cols.len().saturating_sub(weeks_fit)..];
    let total_w = shown.len() as f32 * (cell + gap) - gap;
    let x0 = gx + (gw - total_w).max(0.0);
    for (ci, col) in shown.iter().enumerate() {
        for (ri, d) in col.iter().enumerate() {
            let Some(d) = d else { continue };
            let col = if d.level > 0 { alpha(accent, 0.25 + 0.1875 * d.level as f32) } else { alpha(text, 0.1) };
            Painter::pill_plain(pm, x0 + ci as f32 * (cell + gap), gy + ri as f32 * (cell + gap), cell, cell, (cell * 0.22).min(3.0 * s), col);
        }
    }
    let t = format!("{total} contributions in the last year");
    p.text(pm, &t, pad, h - pad - 8.0 * s, 12.0 * s, sub, false);
}

/// the days in calendar weeks, Sunday first, oldest week first (the last one as far as it's got).
/// Each day in its week's column and its weekday's row, by its own date: they were laid one after
/// another from the first one's weekday, and a day missing moved every later one a row (#510).
/// The Cyber face's grid too: it took whole sevens from the end, and the days changed rows every
/// day (#513)
pub fn weeks(days: &[Day]) -> Vec<[Option<&Day>; 7]> {
    let mut cols: Vec<[Option<&Day>; 7]> = Vec::new();
    let Some(d0) = days.first() else { return cols };
    let first = day_number(&d0.date).map(|n| n - weekday(&d0.date) as i64);
    for (k, d) in days.iter().enumerate() {
        let at = match (first, day_number(&d.date)) { (Some(f), Some(n)) if n >= f => (n - f) as usize, _ => k + weekday(&d0.date) };
        let (c, r) = (at / 7, at % 7);
        if c > 800 { continue; }
        while cols.len() <= c { cols.push([None; 7]); }
        cols[c][r] = Some(d);
    }
    cols
}

/// "YYYY-MM-DD" as a count of days (days from 1 March of year 0: only differences matter)
fn day_number(date: &str) -> Option<i64> {
    let p: Vec<i64> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m, d] = p.as_slice() else { return None };
    if !(1..=12).contains(m) || !(1..=31).contains(d) { return None; }
    let (y, m) = if *m < 3 { (y - 1, m + 9) } else { (*y, m - 3) };
    Some(365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1)
}

/// the day of the week of "YYYY-MM-DD" (0 Sunday)
fn weekday(date: &str) -> usize {
    let p: Vec<i64> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let (y, m, d) = match p.as_slice() { [y, m, d] => (*y, *m, *d), _ => return 0 };
    // (Sakamoto's method)
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + d).rem_euclid(7)) as usize
}

#[cfg(test)]
mod tests {
    #[test]
    fn weekdays() {
        assert_eq!(super::weekday("2026-12-02"), 3, "a Wednesday");
        assert_eq!(super::weekday("2024-02-29"), 4, "a Thursday");
        assert_eq!(super::weekday("2000-01-01"), 6, "a Saturday");
        let n = |d: &str| super::day_number(d).unwrap();
        assert_eq!(n("2026-03-01") - n("2026-02-28"), 1);
        assert_eq!(n("2024-03-01") - n("2024-02-28"), 2, "a leap year");
        assert_eq!(n("2027-01-01") - n("2026-12-31"), 1);
    }
}
