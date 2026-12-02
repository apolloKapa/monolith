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

/// what's known: for whom, the days (oldest first), the total, when it was read, and whether it failed
#[derive(Default)]
struct Got { user: String, days: Vec<Day>, total: u64, at: Option<Instant>, failed: bool, asking: bool }

static GOT: Mutex<Got> = Mutex::new(Got { user: String::new(), days: Vec::new(), total: 0, at: None, failed: false, asking: false });

/// whose contributions to show (Settings → Desktop → GitHub widget): GitHub's own rules for a name
fn user() -> String {
    let u = crate::settings::current()["widgets"]["github"]["user"].as_str().unwrap_or("").trim().to_string();
    if !u.is_empty() && u.len() <= 39 && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { u } else { String::new() }
}

/// the days known for the user set now (asked for on a thread when there are none yet or they're
/// half an hour old); (days, total, failed). Something new: GEN goes up, the widget draws again
pub fn days() -> (Vec<Day>, u64, bool, String) {
    let u = user();
    let mut g = GOT.lock().unwrap_or_else(|e| e.into_inner());
    let stale = g.user != u || g.at.is_none_or(|t| t.elapsed() > Duration::from_secs(1800));
    if !u.is_empty() && stale && !g.asking {
        g.asking = true;
        let who = u.clone();
        std::thread::spawn(move || {
            let url = format!("https://github-contributions-api.jogruber.de/v4/{who}?y=last");
            let out = std::process::Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "15", &url]).output();
            let parsed = out.ok().filter(|o| o.status.success()).and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
            let mut g = GOT.lock().unwrap_or_else(|e| e.into_inner());
            g.asking = false;
            g.at = Some(Instant::now());
            g.user = who;
            match parsed {
                Some(v) => {
                    g.days = v["contributions"].as_array().into_iter().flatten().map(|d| Day {
                        date: d["date"].as_str().unwrap_or("").to_string(),
                        count: d["count"].as_u64().unwrap_or(0),
                        level: d["level"].as_u64().unwrap_or(0).min(4) as u8,
                    }).collect();
                    g.total = v["total"]["lastYear"].as_u64().unwrap_or_else(|| g.days.iter().map(|d| d.count).sum());
                    g.failed = false;
                }
                None => { g.failed = true; }
            }
            GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
    if g.user != u { return (Vec::new(), 0, false, u); }
    (g.days.clone(), g.total, g.failed, u)
}

/// goes up when new days come in (the widget's drawing depends on it)
pub static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the widget: its title, the grid (as many recent weeks as fit), the total
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32) {
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    crate::faces::card_pub(pm, s, s, w - 2.0 * s, h - 2.0 * s, 22.0 * s, alpha(c.frame(), 0.92), Some((c.hair, s)));
    let (days, total, failed, u) = days();
    let pad = 18.0 * s;
    crate::cc::glyph_f(p, pm, "commit", (pad + 9.0 * s) / s, (pad + 9.0 * s) / s, 18.0, accent, s, true);
    let name = if u.is_empty() { "Set your GitHub name in Settings" } else { u.as_str() };
    p.text_k(pm, name, pad + 26.0 * s, pad + 9.0 * s, 13.0 * s, if u.is_empty() { sub } else { text }, 5);
    let bottom_room = 28.0 * s;
    let (gx, gy) = (pad, pad + 30.0 * s);
    let (gw, gh) = (w - 2.0 * pad, h - gy - pad - bottom_room);
    if days.is_empty() {
        let msg = if u.is_empty() { "" } else if failed { "Couldn't reach GitHub" } else { "Loading…" };
        let mw = p.width(msg, 12.0 * s);
        p.text(pm, msg, (w - mw) / 2.0, gy + gh / 2.0, 12.0 * s, sub, false);
        return;
    }
    // the grid: weeks across (the newest at the right), Sunday at the top as GitHub has it
    // (seven rows and six gaps in the room: a gap is 0.22 of a square)
    let cell = (gh / (7.0 + 6.0 * 0.22)).min(16.0 * s).max(3.0 * s);
    let gap = cell * 0.22;
    let weeks_fit = (((gw + gap) / (cell + gap)).floor() as usize).max(1);
    // (the days from the first Sunday of the weeks that fit)
    let first_dow = weekday(&days[0].date);
    let mut cols: Vec<[Option<&Day>; 7]> = Vec::new();
    let mut col = [None; 7];
    let mut dow = first_dow;
    for d in &days {
        col[dow] = Some(d);
        dow += 1;
        if dow == 7 { cols.push(col); col = [None; 7]; dow = 0; }
    }
    if dow > 0 { cols.push(col); }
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
    }
}
