//! Wellbeing (Mod+G), a hub page as the shell's hub/WellbeingPage.qml: a day's screen time and the
//! day before, your busiest hour, the last week's average, hour by hour, and the apps by time,
//! each with its share. ‹ › go a day back or forward; Today comes back. From the screen time the
//! shell counts (wellbeing.rs: next-wellbeing.json).

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: f32 = 780.0;
pub const H: f32 = 560.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Prev, Next, Today,
    /// (the newer control center:) a day or its week; a day of the week's bars; an hour of a day
    Week(bool), Day(i64), Hour(i64, usize) }

/// where a press goes: how many days back, and whether the week is shown (history is six weeks)
pub fn pressed(hit: Hit, back: i64, week: bool) -> (i64, bool) {
    let step = if week { 7 } else { 1 };
    match hit {
        Hit::Prev => ((back + step).min(41), week),
        Hit::Next => ((back - step).max(0), week),
        Hit::Today => (0, week),
        Hit::Week(w) => (back, w),
        Hit::Day(b) | Hit::Hour(b, _) => (b.clamp(0, 41), false),
    }
}
/// the week the day `back` is in, Monday first: each day by how many days back it is (below 0: to come)
pub fn week_of(back: i64) -> [i64; 7] { let mon = back + (local_day(-back).tm_wday as i64 + 6) % 7; std::array::from_fn(|i| mon - i as i64) }
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// "25 Nov"
pub fn date(back: i64) -> String { let tm = local_day(-back); format!("{} {}", tm.tm_mday, crate::i18n::tr(MONTHS[tm.tm_mon.clamp(0, 11) as usize])) }
/// a week's lines: how far apart (s), and the top one
pub fn lines(most: u64) -> (u64, u64) {
    let most = most.max(1800);
    let step = [900u64, 1800, 3600, 7200, 10800, 14400, 21600].into_iter().find(|t| most.div_ceil(*t) <= 3).unwrap_or(28800);
    (step, most.div_ceil(step) * step)
}

/// the local date `off` days from today (negative: back), by the calendar: midday today, the day
/// of the month moved, put right by mktime. Days of 86 400 s skipped a day or gave today twice
/// around a clock change (#75)
pub fn local_day(off: i64) -> libc::tm {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm.tm_hour = 12;
        tm.tm_min = 0;
        tm.tm_sec = 0;
        tm.tm_isdst = -1;
        tm.tm_mday += off as libc::c_int;
        let t = libc::mktime(&mut tm);
        let mut out: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut out);
        out
    }
}

/// "2026-11-27" for `back` days ago, and how it's said ("Today", "Yesterday", "Wed 25 Nov")
pub fn day(back: i64) -> (String, String) {
    {
        let tm = local_day(-back);
        const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let key = format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
        let said = match back { 0 => "Today".to_string(), 1 => "Yesterday".to_string(), _ => format!("{} {} {}", crate::i18n::tr(D[tm.tm_wday.clamp(0, 6) as usize]), tm.tm_mday, crate::i18n::tr(MONTHS[tm.tm_mon.clamp(0, 11) as usize])) };
        (key, said)
    }
}

/// "3 h 59 min", "12 min", "40 s"
pub fn fmt(s: u64) -> String {
    let (h, m) = (s / 3600, s % 3600 / 60);
    if h > 0 { format!("{h} h {m} min") } else if m > 0 { format!("{m} min") } else { format!("{s} s") }
}


pub fn total(d: &Value, key: &str) -> u64 { d["days"][key].as_object().map_or(0, |o| o.values().filter_map(|x| x.as_u64()).sum()) }

/// a day's screen time on average over `days` (their dates): the days it wasn't used count too.
/// They were left out, and 7 h on one day of seven came to 7 h a day (#796). Only the days before
/// the first one ever counted don't: a computer two days old has no week yet
pub fn average(d: &Value, days: &[String]) -> u64 {
    let first = d["days"].as_object().and_then(|o| o.iter().filter(|(_, v)| v.as_object().is_some_and(|a| !a.is_empty())).map(|(k, _)| k.as_str()).min());
    let Some(first) = first else { return 0 };
    let n = days.iter().filter(|k| k.as_str() >= first).count() as u64;
    days.iter().map(|k| total(d, k)).sum::<u64>() / n.max(1)
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the page, from `top` down, in a panel `wf` wide (logical); its controls
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, wf: f32, d: &Value, back: i64, names: &dyn Fn(&str) -> String, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let x0 = (wf - W) / 2.0;
    let (key, said) = day(back);
    // the day and the arrows, right of the page's name
    let ny = top - 34.0;
    let dw = 150.0;
    let rx = x0 + W;
    let today_w = if back > 0 { 74.0 } else { 0.0 };
    let ax = rx - today_w - (if back > 0 { 8.0 } else { 0.0 }) - 36.0 - dw - 36.0;
    for (bx, g, h, on) in [(ax, "chevron_left", Hit::Prev, true), (ax + 36.0 + dw, "chevron_right", Hit::Next, back > 0)] {
        if hover == Some(h) && on { Painter::pill(pm, bx * s, (ny - 16.0) * s, 32.0 * s, 32.0 * s, 16.0 * s, high); }
        glyph_f(p, pm, g, bx + 16.0, ny, 20.0, if on { text } else { alpha(sub, 0.4) }, s, false);
        if on { hits.push((bx, ny - 16.0, 32.0, 32.0, h)); }
    }
    let tw = p.width(&said, 13.5 * s) / s;
    p.text_k(pm, &said, (ax + 36.0 + (dw - tw) / 2.0) * s, ny * s, 13.5 * s, text, 5);
    if back > 0 {
        let bx = rx - today_w;
        Painter::pill(pm, bx * s, (ny - 16.0) * s, today_w * s, 32.0 * s, 10.0 * s, if hover == Some(Hit::Today) { highest } else { high });
        let t = p.width("Today", 12.5 * s) / s;
        p.text_k(pm, "Today", (bx + (today_w - t) / 2.0) * s, ny * s, 12.5 * s, text, 0);
        hits.push((bx, ny - 16.0, today_w, 32.0, Hit::Today));
    }

    // three cards: the day's time, its busiest hour, the week's average
    let mut y = top;
    let cw = (W - 2.0 * 10.0) / 3.0;
    let ch = 120.0;
    let tot = total(d, &key);
    let prev = total(d, &day(back + 1).0);
    let hours: Vec<u64> = (0..24).map(|h| d["hours"][&key][h].as_u64().unwrap_or(0)).collect();
    let peak = hours.iter().enumerate().max_by_key(|x| x.1).filter(|x| *x.1 > 0).map(|x| x.0);
    let avg = average(d, &(back..back + 7).map(|b| day(b).0).collect::<Vec<_>>());
    let cmp = if prev == 0 { "Nothing the day before to compare with".to_string() } else if tot >= prev { format!("{} more than the day before", fmt(tot - prev)) } else { format!("{} less than the day before", fmt(prev - tot)) };
    for (i, (icon, label, big, small)) in [("hourglass_bottom", "Screen time", fmt(tot), cmp), ("schedule", "Busiest hour", peak.map_or("—".into(), |h| crate::clockfmt::hour(h as u32)), "When you were at the screen most".into()), ("avg_pace", "Daily average", fmt(avg), "Over the last 7 days".into())].into_iter().enumerate() {
        let cx = x0 + i as f32 * (cw + 10.0);
        Painter::pill(pm, cx * s, y * s, cw * s, ch * s, 16.0 * s, high);
        // (in from the corners as far as they need (Roundness): the label, the number, the line
        // under it spread between the room left at the top and the bottom)
        let pad = crate::draw::pad_in(16.0, cw, ch, 18.0);
        let (ly, sy) = (y + pad + 6.0, y + ch - pad - 6.0);
        glyph_f(p, pm, icon, cx + pad + 8.0, ly, 16.0, sub, s, false);
        p.text_k(pm, label, (cx + pad + 22.0) * s, ly * s, 12.0 * s, sub, 0);
        p.text_k(pm, &big, (cx + pad) * s, ((ly + sy) / 2.0 + 2.0) * s, if i == 0 { 30.0 } else { 26.0 } * s, text, 0);
        let small = p.fit(&crate::secure::cap(small, 44), 11.0 * s, 0, (cw - 2.0 * pad) * s);
        p.text_k(pm, &small, (cx + pad) * s, sy * s, 11.0 * s, sub, 0);
    }
    y += ch + 10.0;

    // hour by hour
    let hh = 150.0;
    Painter::pill(pm, x0 * s, y * s, W * s, hh * s, 16.0 * s, high);
    let pad = crate::draw::pad_in(16.0, W, hh, 18.0);
    p.text_k(pm, "Hour by hour", (x0 + pad) * s, (y + pad) * s, 12.0 * s, sub, 0);
    let most = hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    let base = y + hh - pad - 14.0;
    let (bx0, bw_all, bh_max) = (x0 + pad, W - 2.0 * pad, (base - (y + pad + 16.0)).clamp(30.0, 84.0));
    let step = bw_all / 24.0;
    for (h, v) in hours.iter().enumerate() {
        let bh = (*v as f32 / most * bh_max).max(if *v > 0 { 3.0 } else { 2.0 });
        let bx = bx0 + h as f32 * step + 2.0;
        Painter::pill(pm, bx * s, (base - bh) * s, (step - 4.0) * s, bh * s, 3.0 * s, if *v == 0 { alpha(sub, 0.18) } else if Some(h) == peak { accent } else { alpha(accent, 0.55) });
    }
    for h in [0usize, 6, 12, 18, 23] {
        let t = if crate::clockfmt::h12() { crate::clockfmt::hour(h as u32) } else { format!("{h:02}") };
        let tw = p.width(&t, 10.0 * s) / s;
        p.text_k(pm, &t, (bx0 + h as f32 * step + (step - tw) / 2.0) * s, (base + 14.0) * s, 10.0 * s, sub, 0);
    }
    y += hh + 10.0;

    // the apps, by time
    let ah = H - (y - top);
    Painter::pill(pm, x0 * s, y * s, W * s, ah * s, 16.0 * s, high);
    let mut apps: Vec<(String, u64)> = d["days"][&key].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_u64()?))).collect()).unwrap_or_default();
    apps.sort_by(|a, b| b.1.cmp(&a.1));
    let pad = crate::draw::pad_in(16.0, W, ah, 18.0);
    p.text_k(pm, &format!("{} {}", apps.len(), if apps.len() == 1 { "app" } else { "apps" }), (x0 + pad) * s, (y + pad) * s, 12.0 * s, sub, 0);
    if apps.is_empty() { p.text_k(pm, "Nothing tracked on this day", (x0 + pad) * s, (y + pad + 32.0) * s, 13.0 * s, sub, 0); }
    let rows = ((ah - pad - 22.0 - pad) / 34.0).floor().max(0.0) as usize;
    let mut ry = y + pad + 22.0;
    for (id, secs) in apps.iter().take(rows) {
        let share = *secs as f32 / tot.max(1) as f32;
        let name = names(id);
        p.text_k(pm, &crate::i18n::theirs(&crate::secure::cap(name, 28)), (x0 + pad) * s, (ry + 10.0) * s, 13.0 * s, text, 5);
        let (lx, lw) = (x0 + 250.0, W - 250.0 - 190.0);
        Painter::pill(pm, lx * s, (ry + 7.0) * s, lw * s, 6.0 * s, 3.0 * s, alpha(sub, 0.18));
        Painter::pill(pm, lx * s, (ry + 7.0) * s, (lw * share).max(6.0) * s, 6.0 * s, 3.0 * s, accent);
        let pct = format!("{}%", (share * 100.0).round());
        p.text_k(pm, &pct, (x0 + W - 170.0) * s, (ry + 10.0) * s, 12.0 * s, sub, 0);
        let t = fmt(*secs);
        let tw = p.width(&t, 12.5 * s) / s;
        p.text_k(pm, &t, (x0 + W - pad - tw) * s, (ry + 10.0) * s, 12.5 * s, text, 5);
        ry += 34.0;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_week_is_walked_and_its_days_opened() {
        assert_eq!(pressed(Hit::Prev, 0, true), (7, true));
        assert_eq!(pressed(Hit::Next, 3, true), (0, true));
        assert_eq!(pressed(Hit::Prev, 40, true), (41, true));
        assert_eq!(pressed(Hit::Prev, 4, false), (5, false));
        assert_eq!(pressed(Hit::Day(4), 0, true), (4, false));
        assert_eq!(pressed(Hit::Hour(2, 14), 9, true), (2, false));
        // (Monday first, one day after the other, the day itself among them)
        for back in 0..15 {
            let w = week_of(back);
            assert_eq!(local_day(-w[0]).tm_wday, 1);
            assert!(w.contains(&back) && w.windows(2).all(|t| t[0] == t[1] + 1));
        }
    }
    #[test]
    fn a_weeks_lines_are_round_hours() {
        assert_eq!(lines(0), (900, 1800));
        assert_eq!(lines(3 * 3600 + 60), (7200, 14400));
        assert_eq!(lines(9 * 3600 + 17 * 60), (14400, 43200));
        assert_eq!(lines(24 * 3600), (28800, 86400));
        for h in 0..=24 { let (step, top) = lines(h * 3600); assert!(top >= h * 3600 && top / step <= 3); }
    }

    #[test]
    fn the_average_counts_days_without_use() {
        let days: Vec<String> = (11..18).rev().map(|n| format!("2026-12-{n}")).collect();
        // (7 h on one day, nothing on the six others: an hour a day (#796))
        let d = json!({ "days": { "2026-12-01": { "x": 60 }, "2026-12-15": { "a": 7 * 3600 - 600, "b": 600 } } });
        assert_eq!(average(&d, &days), 3600);
        // (counted since yesterday only: over two days, not seven)
        let d = json!({ "days": { "2026-12-16": { "a": 7200 }, "2026-12-17": { "a": 3600 } } });
        assert_eq!(average(&d, &days), 5400);
        assert_eq!(average(&json!({ "days": {} }), &days), 0);
        // (a week before anything was counted)
        assert_eq!(average(&json!({ "days": { "2026-12-30": { "a": 60 } } }), &days), 0);
    }
}
