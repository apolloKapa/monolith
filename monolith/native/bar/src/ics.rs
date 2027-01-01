//! The Calendar page's events (#78): the .ics files put in ~/.config/monolith/calendars (and one folder
//! down), read only and never sent anywhere. Read on a thread while the page shows, and again when a file
//! changes. What's understood: all-day and timed events, events over several days, their time zones (from
//! the system's zoneinfo, else from what the file itself says about the zone), and the usual repeats
//! (daily, weekly, monthly, yearly with COUNT, UNTIL, INTERVAL, BYDAY…, EXDATE, one time moved). A file
//! that's broken gives what can be read of it; sizes, numbers of events and the work of repeats all
//! have a limit, so no file can hang the shell.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// the most that's read: a file, all of them, how many files, how many events
const FILE_MAX: u64 = 16 << 20;
const ALL_MAX: u64 = 64 << 20;
const FILES_MAX: usize = 2000;
const EVENTS_MAX: usize = 40_000;
/// the most steps repeats may take for one month shown: one event, and all of them
const STEPS_ONE: usize = 40_000;
const STEPS_ALL: usize = 600_000;

// ── days (counted from 1 January 1970) ──

pub type Day = i64;
pub fn day_of(y: i32, m: u32, d: u32) -> Day {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m as i64 + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
pub fn civil(day: Day) -> (i32, u32, u32) {
    let z = day + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}
/// Monday 0 … Sunday 6
pub fn weekday(day: Day) -> u32 { (day + 3).rem_euclid(7) as u32 }
pub fn month_len(y: i32, m: u32) -> u32 {
    match m { 2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 }
}
/// the ISO week a day is in
pub fn iso_week(day: Day) -> u32 {
    let thursday = day - weekday(day) as i64 + 3;
    ((thursday - day_of(civil(thursday).0, 1, 1)) / 7 + 1) as u32
}

// ── time zones ──

/// when daylight saving starts or ends in a year: which day of it, and when (seconds of the wall clock)
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn { Nth(u32, u32, u32), Julian(i64), Day(i64) }
/// a zone's rule for the years past its table: standard and daylight offsets (seconds east)
#[derive(Clone, Debug, PartialEq)]
struct Rules { std: i64, dst: Option<(i64, (Turn, i64), (Turn, i64))> }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tz { at: Vec<(i64, i64)>, first: i64, after: Option<Rules> }

impl Turn {
    /// the day of year `y` it falls on
    fn on(self, y: i32) -> Day {
        match self {
            // (week 1..5 of month, 5 the last; weekday Sunday 0)
            Turn::Nth(m, w, wd) => {
                let first = day_of(y, m, 1);
                let wd = (wd + 6) % 7;
                let d = first + (wd as i64 - weekday(first) as i64).rem_euclid(7) + 7 * (w as i64 - 1);
                if d >= first + month_len(y, m) as i64 { d - 7 } else { d }
            }
            // (1..365, 29 February never counted)
            Turn::Julian(n) => day_of(y, 1, 1) + n - 1 + (month_len(y, 2) == 29 && n >= 60) as i64,
            Turn::Day(n) => day_of(y, 1, 1) + n,
        }
    }
}
impl Rules {
    fn off(&self, utc: i64) -> i64 {
        let Some((dst, (a, at), (b, bt))) = self.dst else { return self.std };
        let y = civil((utc + self.std).div_euclid(86400)).0;
        let from = a.on(y) * 86400 + at - self.std;
        let to = b.on(y) * 86400 + bt - dst;
        let summer = if from <= to { utc >= from && utc < to } else { utc >= from || utc < to };
        if summer { dst } else { self.std }
    }
    /// "CET-1CEST,M3.5.0,M10.5.0/3", as a zoneinfo file ends
    fn read(t: &str) -> Option<Rules> {
        fn name(t: &str) -> Option<&str> {
            if let Some(r) = t.strip_prefix('<') { return r.split_once('>').map(|x| x.1); }
            let n = t.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
            (n >= 3).then(|| &t[n..])
        }
        // (h, h:m or h:m:s, with a sign)
        fn hms(t: &str) -> Option<(i64, &str)> {
            let (neg, t) = match t.as_bytes().first()? { b'-' => (true, &t[1..]), b'+' => (false, &t[1..]), _ => (false, t) };
            let n = t.bytes().take_while(|b| b.is_ascii_digit() || *b == b':').count();
            let mut s = 0i64;
            for (i, x) in t[..n].split(':').enumerate() { if i > 2 { return None; } let v: i64 = x.parse().ok()?; if v > 167 { return None; } s += v * [3600, 60, 1][i]; }
            Some((if neg { -s } else { s }, &t[n..]))
        }
        fn turn(t: &str) -> Option<(Turn, i64)> {
            let (d, at) = match t.split_once('/') { Some((d, at)) => (d, hms(at)?.0), None => (t, 7200) };
            let turn = if let Some(m) = d.strip_prefix('M') {
                let v: Vec<u32> = m.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
                if v.len() != 3 || !(1..=12).contains(&v[0]) || !(1..=5).contains(&v[1]) || v[2] > 6 { return None; }
                Turn::Nth(v[0], v[1], v[2])
            } else if let Some(j) = d.strip_prefix('J') { Turn::Julian(j.parse().ok().filter(|n| (1..=365).contains(n))?) }
            else { Turn::Day(d.parse().ok().filter(|n| (0..=365).contains(n))?) };
            Some((turn, at))
        }
        let (off, rest) = hms(name(t)?)?;
        let std = -off;
        if rest.is_empty() { return Some(Rules { std, dst: None }); }
        let rest = name(rest)?;
        let (dst, rest) = if rest.starts_with(',') { (std + 3600, rest) } else { let (o, r) = hms(rest)?; (-o, r) };
        let mut p = rest.strip_prefix(',')?.split(',');
        Some(Rules { std, dst: Some((dst, turn(p.next()?)?, turn(p.next()?)?)) })
    }
}
impl Tz {
    /// how far east of UTC its clocks are (seconds) at a moment
    fn off(&self, utc: i64) -> i64 {
        let n = self.at.partition_point(|t| t.0 <= utc);
        if n == 0 { return if self.at.is_empty() { self.after.as_ref().map_or(self.first, |r| r.off(utc)) } else { self.first }; }
        if n == self.at.len() { if let Some(r) = &self.after { return r.off(utc); } }
        self.at[n - 1].1
    }
    /// a wall clock's time there, as a moment. The hour that comes twice: its first time; the one
    /// skipped: as if the clocks hadn't changed yet
    fn utc(&self, wall: i64) -> i64 {
        let (a, b) = (self.off(wall - 86400), self.off(wall + 86400));
        if a == b || self.off(wall - a) == a || self.off(wall - b) != b { wall - a } else { wall - b }
    }
    /// a zoneinfo file (RFC 8536)
    fn read(d: &[u8]) -> Option<Tz> {
        fn head(d: &[u8]) -> Option<(u8, [usize; 6])> {
            if d.get(..4)? != b"TZif" { return None; }
            let mut n = [0usize; 6];
            for (i, x) in n.iter_mut().enumerate() { *x = u32::from_be_bytes(d.get(20 + i * 4..24 + i * 4)?.try_into().ok()?) as usize; if *x > 100_000 { return None; } }
            Some((d[4], n))
        }
        let (ver, n) = head(d)?;
        let (d, n, wide) = if ver >= b'2' {
            let skip = 44 + n[3] * 5 + n[4] * 6 + n[5] + n[2] * 8 + n[1] + n[0];
            let d = d.get(skip..)?;
            (d, head(d)?.1, 8)
        } else { (d, n, 4) };
        let [_, _, _, times, types, _] = n;
        let b = d.get(44..)?;
        let kinds = b.get(times * wide..)?;
        let ty = kinds.get(times..)?;
        let off = |k: usize| -> Option<i64> { if k >= types { return None; } Some(i32::from_be_bytes(ty.get(k * 6..k * 6 + 4)?.try_into().ok()?) as i64) };
        let mut at = Vec::with_capacity(times);
        for i in 0..times {
            let t = b.get(i * wide..(i + 1) * wide)?;
            let t = if wide == 8 { i64::from_be_bytes(t.try_into().ok()?) } else { i32::from_be_bytes(t.try_into().ok()?) as i64 };
            at.push((t, off(kinds[i] as usize)?));
        }
        at.sort_by_key(|x| x.0);
        let after = if wide == 8 {
            let end = 44 + times * 9 + types * 6 + n[5] + n[2] * 12 + n[1] + n[0];
            d.get(end..).and_then(|f| f.strip_prefix(b"\n")).and_then(|f| f.split(|b| *b == b'\n').next()).and_then(|f| std::str::from_utf8(f).ok()).and_then(Rules::read)
        } else { None };
        Some(Tz { at, first: off(0)?, after })
    }
}

/// the zones a file names, each looked up once
#[derive(Default)]
struct Zones { own: HashMap<String, Arc<Tz>>, seen: HashMap<String, Option<Arc<Tz>>> }
impl Zones {
    fn get(&mut self, id: &str) -> Option<Arc<Tz>> {
        if let Some(z) = self.seen.get(id) { return z.clone(); }
        if self.seen.len() > 500 { return None; }
        let z = Self::system(id).map(Arc::new).or_else(|| self.own.get(id).cloned());
        self.seen.insert(id.to_string(), z.clone());
        z
    }
    /// the system's own data on it ("Europe/Madrid"; some programs write "/their.site/Europe/Madrid")
    fn system(id: &str) -> Option<Tz> {
        if id.len() > 100 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-/.".contains(&b)) || id.contains("..") { return None; }
        let parts: Vec<&str> = id.split('/').filter(|p| !p.is_empty()).collect();
        let dirs = std::env::var("TZDIR").into_iter().chain(["/usr/share/zoneinfo", "/etc/zoneinfo", "/usr/share/lib/zoneinfo", "/usr/lib/zoneinfo"].map(String::from));
        for dir in dirs.filter(|d| d.starts_with('/')) {
            for n in (1..=parts.len().min(3)).rev() {
                let p = Path::new(&dir).join(parts[parts.len() - n..].join("/"));
                if !p.is_file() { continue; }
                if let Some(z) = read_some(&p, 1 << 20).and_then(|d| Tz::read(&d)) { return Some(z); }
            }
        }
        None
    }
}

// ── the files ──

/// a date or a time as a file writes it: a day; a time of whatever zone the event is in; a moment
#[derive(Clone, Copy, Debug, PartialEq)]
enum When { Day(Day), Wall(Day, i64), At(i64) }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Freq { Daily, Weekly, Monthly, Yearly }
#[derive(Clone, Debug)]
struct Rule { freq: Freq, every: i64, count: Option<usize>, until: Option<When>, day: Vec<(i64, u32)>, mday: Vec<i64>, month: Vec<u32>, pos: Vec<i64>, wkst: u32 }

#[derive(Clone, Debug)]
pub struct Event {
    pub title: String,
    day: Day,
    /// its time of day (none: all day), its zone (none: whatever the clock here says)
    sec: Option<i64>,
    zone: Option<Arc<Tz>>,
    /// how long: days for an all-day one, else seconds
    len: i64,
    rule: Option<Rule>,
    not: Vec<When>,
    also: Vec<When>,
}

/// what's on a day: from when (seconds of the day; none: all of it) and what
#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub sec: Option<u32>, pub title: String }

fn read_some(p: &Path, most: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    // (a real file only: a pipe would be waited on for good)
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() > most { return None; }
    let mut v = Vec::with_capacity(m.len() as usize);
    std::fs::File::open(p).ok()?.take(most).read_to_end(&mut v).ok()?;
    Some(v)
}

/// "20261221" or "20261221T100000" (a Z after it: UTC)
fn when(t: &str, zone: Option<&Tz>) -> Option<When> {
    let t = t.trim();
    let b = t.as_bytes();
    let n = |a: usize, z: usize| -> Option<u32> { let x = b.get(a..z)?; if !x.iter().all(u8::is_ascii_digit) { return None; } std::str::from_utf8(x).ok()?.parse().ok() };
    let (y, m, d) = (n(0, 4)? as i32, n(4, 6)?, n(6, 8)?);
    if !(1583..=4000).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > month_len(y, m) { return None; }
    let day = day_of(y, m, d);
    if b.len() == 8 { return Some(When::Day(day)); }
    if b.get(8) != Some(&b'T') { return None; }
    let (h, mi, s) = (n(9, 11)?, n(11, 13)?, n(13, 15).unwrap_or(0));
    if h > 23 || mi > 59 || s > 60 { return None; }
    let sec = (h * 3600 + mi * 60 + s.min(59)) as i64;
    if b.last() == Some(&b'Z') { return Some(When::At(day * 86400 + sec)); }
    Some(match zone { Some(z) => When::At(z.utc(day * 86400 + sec)), None => When::Wall(day, sec) })
}

/// "P1DT2H" in seconds
fn length(t: &str) -> Option<i64> {
    let (neg, t) = match t.trim().strip_prefix('-') { Some(r) => (true, r), None => (false, t.trim().trim_start_matches('+')) };
    let mut s = 0i64;
    let mut n: Option<i64> = None;
    for c in t.strip_prefix('P')?.chars() {
        match c {
            '0'..='9' => n = Some((n.unwrap_or(0) * 10 + c as i64 - 48).min(100_000_000)),
            'T' => {}
            _ => s += n.take()? * match c { 'W' => 604800, 'D' => 86400, 'H' => 3600, 'M' => 60, 'S' => 1, _ => return None },
        }
    }
    (!neg).then_some(s)
}

fn day_name(t: &str) -> Option<u32> { ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| t.eq_ignore_ascii_case(d)).map(|i| i as u32) }

impl Rule {
    /// none when it repeats in a way that isn't understood (the event is then shown once)
    fn read(t: &str, zone: Option<&Tz>) -> Option<Rule> {
        let mut r = Rule { freq: Freq::Daily, every: 1, count: None, until: None, day: Vec::new(), mday: Vec::new(), month: Vec::new(), pos: Vec::new(), wkst: 0 };
        let mut freq = None;
        fn list<T>(v: &str, f: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> { let l: Vec<T> = v.split(',').take(400).map(|x| f(x.trim())).collect::<Option<_>>()?; (!l.is_empty()).then_some(l) }
        for part in t.split(';').filter(|p| !p.trim().is_empty()) {
            let (k, v) = part.split_once('=')?;
            let v = v.trim();
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => freq = Some(match v.to_ascii_uppercase().as_str() { "DAILY" => Freq::Daily, "WEEKLY" => Freq::Weekly, "MONTHLY" => Freq::Monthly, "YEARLY" => Freq::Yearly, _ => return None }),
                "INTERVAL" => r.every = v.parse::<i64>().ok()?.clamp(1, 100_000),
                "COUNT" => r.count = Some(v.parse::<usize>().ok()?.max(1)),
                "UNTIL" => r.until = Some(when(v, zone)?),
                "WKST" => r.wkst = day_name(v)?,
                "BYDAY" => r.day = list(v, |x| { if !x.is_ascii() || x.len() < 2 { return None; } let (n, d) = x.split_at(x.len() - 2); Some((if n.is_empty() { 0 } else { n.parse::<i64>().ok().filter(|n| *n != 0 && n.abs() <= 53)? }, day_name(d)?)) })?,
                "BYMONTHDAY" => r.mday = list(v, |x| x.parse::<i64>().ok().filter(|n| *n != 0 && n.abs() <= 31))?,
                "BYMONTH" => r.month = list(v, |x| x.parse::<u32>().ok().filter(|n| (1..=12).contains(n)))?,
                "BYSETPOS" => r.pos = list(v, |x| x.parse::<i64>().ok().filter(|n| *n != 0 && n.abs() <= 366))?,
                _ => return None,
            }
        }
        r.freq = freq?;
        Some(r)
    }

    /// the period (day, week, month, year) it's `n` steps after the start's: where it begins, and the days in it
    fn period(&self, start: Day, n: i64) -> (Day, Vec<Day>) {
        let (sy, sm, sd) = civil(start);
        let step = n * self.every;
        let in_month = |y: i32, m: u32, plain: bool, out: &mut Vec<Day>| {
            let (first, len) = (day_of(y, m, 1), month_len(y, m) as i64);
            let mdays = |out: &mut Vec<Day>| for k in &self.mday { let d = if *k > 0 { *k } else { len + 1 + *k }; if (1..=len).contains(&d) { out.push(first + d - 1); } };
            if !self.mday.is_empty() {
                let mut l = Vec::new();
                mdays(&mut l);
                out.extend(l.into_iter().filter(|d| self.day.is_empty() || self.day.iter().any(|w| w.1 == weekday(*d))));
            } else if !self.day.is_empty() { nth_in(first, len, &self.day, out); }
            else if plain && sd as i64 <= len { out.push(first + sd as i64 - 1); }
        };
        let mut out = Vec::new();
        let begin = match self.freq {
            Freq::Daily => {
                let d = start + step;
                let (_, m, dom) = civil(d);
                let left = month_len(civil(d).0, m) as i64 + 1 - dom as i64;
                if (self.month.is_empty() || self.month.contains(&m)) && (self.day.is_empty() || self.day.iter().any(|w| w.1 == weekday(d))) && (self.mday.is_empty() || self.mday.iter().any(|k| *k == dom as i64 || -*k == left)) { out.push(d); }
                d
            }
            Freq::Weekly => {
                let w = start - (weekday(start) as i64 - self.wkst as i64).rem_euclid(7) + 7 * step;
                if self.day.is_empty() { out.push(w + (weekday(start) as i64 - self.wkst as i64).rem_euclid(7)); }
                else { out.extend(self.day.iter().map(|d| w + (d.1 as i64 - self.wkst as i64).rem_euclid(7))); }
                if !self.month.is_empty() { out.retain(|d| self.month.contains(&civil(*d).1)); }
                w
            }
            Freq::Monthly => {
                let mi = sy as i64 * 12 + sm as i64 - 1 + step;
                let (y, m) = (mi.div_euclid(12) as i32, mi.rem_euclid(12) as u32 + 1);
                if self.month.is_empty() || self.month.contains(&m) { in_month(y, m, true, &mut out); }
                day_of(y, m, 1)
            }
            Freq::Yearly => {
                let y = (sy as i64 + step) as i32;
                let first = day_of(y, 1, 1);
                if !self.month.is_empty() { for m in &self.month { in_month(y, *m, true, &mut out); } }
                else if !self.mday.is_empty() { for m in 1..=12 { in_month(y, m, false, &mut out); } }
                else if !self.day.is_empty() { nth_in(first, 337 + month_len(y, 2) as i64, &self.day, &mut out); }
                else { in_month(y, sm, true, &mut out); }
                first
            }
        };
        out.sort_unstable();
        out.dedup();
        if !self.pos.is_empty() {
            let n = out.len() as i64;
            out = out.iter().enumerate().filter(|(i, _)| self.pos.iter().any(|p| if *p > 0 { *i as i64 == p - 1 } else { *i as i64 == n + p })).map(|(_, d)| *d).collect();
        }
        (begin, out)
    }

    /// the first step worth looking at for days from `from` on (it's not counted there: none with COUNT)
    fn skip(&self, start: Day, from: Day) -> i64 {
        if self.count.is_some() || from <= start { return 0; }
        let (a, b) = (civil(start), civil(from));
        let n = match self.freq { Freq::Daily => from - start, Freq::Weekly => (from - start) / 7, Freq::Monthly => (b.0 as i64 - a.0 as i64) * 12 + b.1 as i64 - a.1 as i64, Freq::Yearly => b.0 as i64 - a.0 as i64 };
        (n / self.every - 1).max(0)
    }
}

/// the weekdays of a stretch: every one of them, or the nth from its start or its end
fn nth_in(first: Day, len: i64, days: &[(i64, u32)], out: &mut Vec<Day>) {
    for (n, wd) in days {
        let a = first + (*wd as i64 - weekday(first) as i64).rem_euclid(7);
        let all = (first + len - 1 - a).div_euclid(7) + 1;
        match *n { 0 => out.extend((0..all).map(|i| a + 7 * i)), n if n > 0 && n <= all => out.push(a + 7 * (n - 1)), n if n < 0 && -n <= all => out.push(a + 7 * (all + n)), _ => {} }
    }
}

/// a title fit to show: its escapes undone, on one line, not endless
fn words(t: &str) -> String {
    let mut out = String::new();
    let mut it = t.chars();
    while let Some(c) = it.next() {
        let c = if c == '\\' { match it.next() { Some('n' | 'N') => ' ', Some(c) => c, None => break } } else { c };
        // (nor marks that turn the writing around)
        if matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { continue; }
        let c = if c.is_control() { ' ' } else { c };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) { continue; }
        if out.len() > 200 { out.push('…'); break; }
        out.push(c);
    }
    out.trim_end().to_string()
}

/// a line's name, its TZID and VALUE=DATE, its value (a : in quotes isn't the end of the name)
fn split(l: &str) -> Option<(String, Option<String>, bool, &str)> {
    let mut quoted = false;
    let at = l.char_indices().find(|(_, c)| { if *c == '"' { quoted = !quoted; } *c == ':' && !quoted })?.0;
    let (head, v) = (&l[..at], &l[at + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    let (mut tz, mut date) = (None, false);
    for p in parts {
        let Some((k, x)) = p.split_once('=') else { continue };
        if k.eq_ignore_ascii_case("TZID") { tz = Some(x.trim().trim_matches('"').to_string()); }
        if k.eq_ignore_ascii_case("VALUE") { date = x.eq_ignore_ascii_case("DATE"); }
    }
    Some((name, tz, date, v))
}

/// the file's lines whole again (long ones are cut and go on after a space)
fn lines(text: &str, mut f: impl FnMut(&str)) {
    let mut cur = String::new();
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if let Some(more) = l.strip_prefix([' ', '\t']) { if cur.len() < 65536 { cur.push_str(more); } continue; }
        if !cur.is_empty() { f(&cur); }
        cur.clear();
        cur.push_str(&l[..l.char_indices().map(|x| x.0).find(|i| *i >= 65536).unwrap_or(l.len())]);
    }
    if !cur.is_empty() { f(&cur); }
}

type Raw = (Option<String>, bool, String);
#[derive(Default)]
struct Draft { title: String, uid: String, start: Option<Raw>, end: Option<Raw>, len: Option<i64>, rule: Option<String>, not: Vec<Raw>, also: Vec<Raw>, moved: Option<Raw>, gone: bool }

/// the events of one file; `room`: how many more may come
pub fn parse(text: &str, room: usize) -> Vec<Event> {
    let mut zones = Zones::default();
    // (a zone the file describes itself: Outlook's own names, which no system knows)
    let mut z: Option<(String, Rules, i64)> = None;
    let mut part: Option<(bool, i64, i64, String)> = None;
    let mut stack: Vec<String> = Vec::new();
    let mut cur: Option<Draft> = None;
    let mut drafts: Vec<Draft> = Vec::new();
    lines(text, |l| {
        let Some((name, tz, date, v)) = split(l) else { return };
        match name.as_str() {
            "BEGIN" => {
                let what = v.trim().to_ascii_uppercase();
                match what.as_str() {
                    // (one that never ended: let go)
                    "VEVENT" => { stack.clear(); cur = Some(Draft::default()); }
                    "VTIMEZONE" => { stack.clear(); cur = None; z = Some((String::new(), Rules { std: 0, dst: None }, 0)); }
                    "STANDARD" | "DAYLIGHT" if z.is_some() => part = Some((what == "DAYLIGHT", 0, 0, String::new())),
                    _ => if stack.len() < 32 { stack.push(what) },
                }
                return;
            }
            "END" => {
                match v.trim().to_ascii_uppercase().as_str() {
                    "VEVENT" => if let Some(d) = cur.take() { if drafts.len() < room { drafts.push(d); } },
                    "VTIMEZONE" => if let Some((id, r, n)) = z.take() { if n > 0 && !id.is_empty() && zones.own.len() < 500 { zones.own.insert(id, Arc::new(Tz { at: Vec::new(), first: r.std, after: Some(r) })); } },
                    "STANDARD" | "DAYLIGHT" => if let (Some((day, off, at, rule)), Some((_, r, n))) = (part.take(), z.as_mut()) {
                        // (the last one written wins: files list the old rules first)
                        *n += 1;
                        let turn = Rule::read(&rule, None).filter(|r| r.freq == Freq::Yearly && r.month.len() == 1 && r.day.len() == 1).and_then(|r| { let (w, wd) = r.day[0]; Some(Turn::Nth(r.month[0], if w == -1 { 5 } else { u32::try_from(w).ok().filter(|w| (1..=5).contains(w))? }, (wd + 1) % 7)) });
                        let keep = r.dst;
                        let none = (Turn::Day(0), 0);
                        if day { r.dst = turn.map(|t| (off, (t, at), keep.map_or(none, |k| k.2))); }
                        else { r.std = off; r.dst = match (turn, keep) { (Some(t), k) => Some((k.map_or(off, |k| k.0), k.map_or(none, |k| k.1), (t, at))), (None, k) => k.filter(|_| *n == 1) }; }
                    },
                    other => if let Some(i) = stack.iter().rposition(|s| s == other) { stack.truncate(i); },
                }
                return;
            }
            _ => {}
        }
        if let Some((day, off, at, rule)) = part.as_mut() {
            let _ = day;
            match name.as_str() {
                "TZOFFSETTO" => { let v = v.trim(); let (neg, d) = (v.starts_with('-'), v.trim_start_matches(['+', '-'])); if let (true, Ok(n)) = (d.len() == 4 && d.is_ascii(), d.parse::<i64>()) { let s = n / 100 * 3600 + n % 100 * 60; *off = if neg { -s } else { s }; } }
                "DTSTART" => if let Some(When::Wall(_, s)) = when(v, None) { *at = s; },
                "RRULE" => *rule = v.split(';').filter(|p| !p.trim_start().to_ascii_uppercase().starts_with("UNTIL")).collect::<Vec<_>>().join(";"),
                _ => {}
            }
            return;
        }
        if let Some(z) = z.as_mut() { if name == "TZID" { z.0 = v.trim().to_string(); } return; }
        // (an alarm inside it has a summary of its own)
        if stack.iter().any(|s| s == "VALARM") { return; }
        let Some(d) = cur.as_mut() else { return };
        let raw = || (tz.clone(), date, v.trim().to_string());
        match name.as_str() {
            "SUMMARY" => d.title = words(v),
            "UID" => d.uid = v.trim().chars().take(300).collect(),
            "DTSTART" => d.start = Some(raw()),
            "DTEND" => d.end = Some(raw()),
            "DURATION" => d.len = length(v),
            "RRULE" => d.rule = Some(v.to_string()),
            "EXDATE" => if d.not.len() < 5000 { d.not.extend(v.split(',').take(5000).map(|x| (tz.clone(), date, x.trim().to_string()))) },
            "RDATE" => if d.also.len() < 5000 { d.also.extend(v.split(',').take(5000).map(|x| (tz.clone(), date, x.trim().split('/').next().unwrap_or("").to_string()))) },
            "RECURRENCE-ID" => d.moved = Some(raw()),
            "STATUS" => d.gone = v.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    });
    let mut read = |r: &Raw| -> Option<(When, Option<Arc<Tz>>)> { let z = r.0.as_deref().and_then(|id| zones.get(id)); Some((when(&r.2, z.as_deref())?, z)) };
    // (one time of a repeated event moved or called off: not where it was any more)
    let mut moved: HashMap<String, Vec<When>> = HashMap::new();
    for d in &drafts { if let Some((w, _)) = d.moved.as_ref().and_then(&mut read) { moved.entry(d.uid.clone()).or_default().push(w); } }
    let mut out = Vec::new();
    for d in &drafts {
        if d.gone { continue; }
        let Some((start, zone)) = d.start.as_ref().and_then(&mut read) else { continue };
        let utc = Arc::new(Tz::default());
        // (its start on its own zone's clock: that's what repeats)
        let (day, sec, zone) = match start {
            When::Day(d) => (d, None, None),
            When::Wall(d, s) => (d, Some(s), None),
            When::At(u) => { let z = zone.unwrap_or(utc); let w = u + z.off(u); (w.div_euclid(86400), Some(w.rem_euclid(86400)), Some(z)) }
        };
        let end = d.end.as_ref().and_then(&mut read).map(|e| e.0);
        let len = match (start, end) {
            (When::Day(a), Some(When::Day(b))) => b - a,
            (When::Day(_), _) => d.len.map_or(1, |s| s / 86400),
            (When::Wall(a, s), Some(When::Wall(b, e))) => (b - a) * 86400 + e - s,
            (When::At(a), Some(When::At(b))) => b - a,
            _ => d.len.unwrap_or(0),
        }.clamp(sec.is_none() as i64, if sec.is_none() { 3660 } else { 3660 * 86400 });
        let mut not: Vec<When> = d.not.iter().filter_map(|r| read(r).map(|x| x.0)).collect();
        let rule = d.rule.as_deref().filter(|_| d.moved.is_none()).and_then(|r| Rule::read(r, zone.as_deref()));
        if d.moved.is_none() && !d.uid.is_empty() { if let Some(m) = moved.get(&d.uid) { not.extend(m); } }
        let also = if d.moved.is_some() { Vec::new() } else { d.also.iter().filter_map(|r| read(r).map(|x| x.0)).collect() };
        out.push(Event { title: if d.title.is_empty() { "—".into() } else { d.title.clone() }, day, sec, zone, len, rule, not, also });
    }
    out
}

/// a moment on this computer's clock: its day, and the second of it
pub fn here(utc: i64) -> (Day, u32) {
    unsafe {
        let t = utc as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() { return (utc.div_euclid(86400), utc.rem_euclid(86400) as u32); }
        (day_of(tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32), (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec.min(59)) as u32)
    }
}

/// what's on each day from `from` to `to`: all-day ones first, then by time. `here`: this computer's clock
pub fn days(evs: &[Event], from: Day, to: Day, here: &dyn Fn(i64) -> (Day, u32)) -> HashMap<Day, Vec<Item>> {
    let mut out: HashMap<Day, Vec<Item>> = HashMap::new();
    let mut left = STEPS_ALL;
    for e in evs {
        if left == 0 { break; }
        // (one that began before still shows on the days it lasts into; zones move it a day at most)
        let back = if e.sec.is_none() { e.len } else { e.len / 86400 + 1 } + 1;
        let (lo, hi) = (from - back, to + 1);
        let mut put = |day: Day, sec: Option<i64>, left: &mut usize| {
            let utc = match (&e.zone, sec) { (Some(z), Some(s)) => Some(z.utc(day * 86400 + s)), _ => None };
            // (an all-day one's days off are often written with a time all the same, midnight here or in
            // UTC: by the day. They never matched, and a day taken out of a series still showed)
            if e.not.iter().any(|n| match (n, sec) { (When::Day(d), _) => *d == day, (When::Wall(d, _), None) => *d == day, (When::Wall(d, s), Some(x)) => *d == day && *s == x,
                (When::At(u), None) => day == if u.rem_euclid(86400) == 0 { u.div_euclid(86400) } else { here(*u).0 }, (When::At(u), Some(_)) => utc == Some(*u) }) { return; }
            let (first, at, last) = match (utc, sec) {
                (_, None) => (day, None, day + e.len.max(1) - 1),
                (None, Some(s)) => (day, Some(s as u32), day + (s + (e.len - 1).max(0)) / 86400),
                (Some(u), Some(_)) => { let a = here(u); (a.0, Some(a.1), here(u + (e.len - 1).max(0)).0) }
            };
            for d in first.max(from)..=last.min(to) {
                *left = left.saturating_sub(1);
                let l = out.entry(d).or_default();
                if l.len() < 200 { l.push(Item { sec: if d == first { at } else { None }, title: e.title.clone() }); }
            }
        };
        let mut done: Vec<Day> = Vec::new();
        if let Some(r) = &e.rule {
            let mut n = r.skip(e.day, lo);
            let (mut count, mut steps) = (0usize, STEPS_ONE);
            'all: loop {
                let (begin, mut l) = r.period(e.day, n);
                if begin > hi { break; }
                // (its first time always counts, whatever the rule says)
                if n == 0 && !l.contains(&e.day) { l.push(e.day); l.sort_unstable(); }
                let cost = 1 + l.len();
                if steps < cost || left < cost { break; }
                steps -= cost;
                left -= cost;
                for d in l {
                    if d < e.day { continue; }
                    let over = r.until.is_some_and(|u| match u { When::Day(u) => d > u, When::Wall(ud, us) => (d, e.sec.unwrap_or(0)) > (ud, us),
                        When::At(u) => match (&e.zone, e.sec) { (Some(z), Some(s)) => z.utc(d * 86400 + s) > u, 
                            // (no zone of its own: this computer's clock. A day more was let through)
                            (None, Some(s)) => { let h = here(u); (d, s) > (h.0, h.1 as i64) }
                            // (all day: the day it says; the very start or end of one in UTC is that day)
                            (_, None) => d > if matches!(u.rem_euclid(86400), 0 | 86399) { u.div_euclid(86400) } else { here(u).0 } } });
                    if over { break 'all; }
                    count += 1;
                    if d >= lo && d <= hi { put(d, e.sec, &mut left); done.push(d); }
                    if r.count.is_some_and(|c| count >= c) { break 'all; }
                }
                n += 1;
            }
        } else if e.day >= lo && e.day <= hi { put(e.day, e.sec, &mut left); done.push(e.day); left = left.saturating_sub(1); } else { left = left.saturating_sub(1); }
        for w in &e.also {
            let (d, s) = match (*w, &e.zone) { (When::Day(d), _) => (d, e.sec), (When::Wall(d, s), _) => (d, e.sec.map(|_| s)), (When::At(u), Some(z)) => { let w = u + z.off(u); (w.div_euclid(86400), Some(w.rem_euclid(86400))) } (When::At(u), None) => { let h = here(u); (h.0, e.sec.map(|_| h.1 as i64)) } };
            if d >= lo && d <= hi && !(done.contains(&d) && s == e.sec) { put(d, s, &mut left); }
        }
    }
    for l in out.values_mut() { l.sort_by(|a, b| a.sec.cmp(&b.sec).then_with(|| a.title.cmp(&b.title))); }
    out
}

// ── kept, and read again when a file changes ──

/// what was read: the events, and how many files there are
#[derive(Default)]
pub struct Book { pub events: Vec<Event>, pub files: usize }
static BOOK: Mutex<Option<Arc<Book>>> = Mutex::new(None);
/// goes up with each reading
pub static GEN: AtomicU64 = AtomicU64::new(0);
/// asks the Calendar page to be drawn again (main.rs)
pub static REDRAW: std::sync::OnceLock<calloop::channel::Sender<()>> = std::sync::OnceLock::new();

/// where the files go
pub fn dir() -> PathBuf { crate::settings::path().parent().map(|p| p.join("calendars")).unwrap_or_default() }
/// the same as people write it: "~/.config/monolith/calendars"
pub fn dir_words() -> String {
    let d = dir();
    match std::env::var_os("HOME").and_then(|h| d.strip_prefix(h).ok().map(|p| p.to_path_buf())) { Some(p) => format!("~/{}", p.display()), None => d.display().to_string() }
}
/// what was read last (none: not read yet)
pub fn book() -> Option<Arc<Book>> { BOOK.lock().unwrap_or_else(|e| e.into_inner()).clone() }

type Stamp = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;
/// the .ics files there, one folder down too, and what says they changed
fn files(dir: &Path) -> Stamp {
    let mut out = Vec::new();
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    while let Some((d, deep)) = dirs.pop() {
        let Ok(l) = std::fs::read_dir(&d) else { continue };
        for f in l.flatten().take(FILES_MAX * 2) {
            let p = f.path();
            if f.file_name().to_string_lossy().starts_with('.') { continue; }
            let Ok(m) = std::fs::metadata(&p) else { continue };
            if m.is_dir() { if deep == 0 && dirs.len() < 100 { dirs.push((p, 1)); } }
            else if m.is_file() && out.len() < FILES_MAX && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics")) { out.push((p, m.len(), m.modified().ok())); }
        }
    }
    out.sort();
    out
}
fn load(list: &Stamp) -> Book {
    let mut b = Book { events: Vec::new(), files: list.len() };
    let mut room = ALL_MAX;
    for (p, len, _) in list {
        if *len > room || b.events.len() >= EVENTS_MAX { continue; }
        let Some(d) = read_some(p, FILE_MAX) else { continue };
        room = room.saturating_sub(d.len() as u64);
        b.events.extend(parse(&String::from_utf8_lossy(&d), EVENTS_MAX - b.events.len()));
    }
    b
}

/// the files read, and looked at again every few seconds, while `feed` says the page shows
pub fn watch(feed: Arc<AtomicBool>) {
    static SEEN: Mutex<Option<Stamp>> = Mutex::new(None);
    std::thread::spawn(move || while feed.load(Ordering::Relaxed) {
        {
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            let now = files(&dir());
            if seen.as_ref() != Some(&now) {
                let b = load(&now);
                *BOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(b));
                *seen = Some(now);
                GEN.fetch_add(1, Ordering::Relaxed);
                if let Some(tx) = REDRAW.get() { let _ = tx.send(()); }
            }
        }
        for _ in 0..12 { if !feed.load(Ordering::Relaxed) { return; } std::thread::sleep(std::time::Duration::from_millis(250)); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> Day { day_of(y, m, dd) }
    fn utc(u: i64) -> (Day, u32) { (u.div_euclid(86400), u.rem_euclid(86400) as u32) }
    fn cal(body: &str) -> Vec<Event> { parse(&format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}\r\nEND:VCALENDAR\r\n", body.trim().replace('\n', "\r\n")), 1000) }
    fn ev(body: &str) -> Vec<Event> { cal(&format!("BEGIN:VEVENT\nUID:1\nSUMMARY:x\n{}\nEND:VEVENT", body.trim())) }
    /// the days (month.day) an event is on, over a stretch
    fn on(e: &[Event], from: Day, to: Day) -> Vec<String> {
        let mut v: Vec<Day> = days(e, from, to, &utc).into_keys().collect();
        v.sort();
        v.into_iter().map(|x| { let c = civil(x); format!("{}.{}", c.1, c.2) }).collect()
    }
    fn at(e: &[Event], day: Day) -> Vec<(Option<u32>, String)> { days(e, day, day, &utc).remove(&day).unwrap_or_default().into_iter().map(|i| (i.sec, i.title)).collect() }

    #[test]
    fn days_and_weeks_are_right() {
        assert_eq!(d(1970, 1, 1), 0);
        for x in (-200_000..400_000).step_by(37) { let c = civil(x); assert_eq!(day_of(c.0, c.1, c.2), x); }
        assert_eq!(weekday(d(2026, 12, 21)), 0);
        for (y, m, dd, w) in [(2026, 12, 21, 52), (2026, 12, 28, 53), (2027, 1, 3, 53), (2027, 1, 4, 1), (2021, 1, 1, 53), (2024, 12, 30, 1), (2026, 1, 1, 1)] { assert_eq!(iso_week(d(y, m, dd)), w, "{y}-{m}-{dd}"); }
    }

    #[test]
    fn plain_events() {
        let e = ev("DTSTART;VALUE=DATE:20261225\nDTEND;VALUE=DATE:20261226");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.25"]);
        assert_eq!(at(&e, d(2026, 12, 25)), [(None, "x".to_string())]);
        // (several days, and one that lasts into the stretch; its end day isn't part of it)
        let e = ev("DTSTART;VALUE=DATE:20261129\nDTEND;VALUE=DATE:20261203");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.1", "12.2"]);
        let e = ev("DTSTART:20261224T210000\nDTEND:20261225T010000");
        assert_eq!(at(&e, d(2026, 12, 24)), [(Some(75600), "x".to_string())]);
        assert_eq!(at(&e, d(2026, 12, 25)), [(None, "x".to_string())]);
        // (to midnight: only its own day; no end at all)
        assert_eq!(on(&ev("DTSTART:20261224T210000\nDTEND:20261225T000000"), d(2026, 12, 1), d(2026, 12, 31)), ["12.24"]);
        assert_eq!(on(&ev("DTSTART:20261224T210000"), d(2026, 12, 1), d(2026, 12, 31)), ["12.24"]);
        assert_eq!(on(&ev("DTSTART:20261224T210000\nDURATION:P1DT4H"), d(2026, 12, 1), d(2026, 12, 31)), ["12.24", "12.25", "12.26"]);
        // (called off, or no start)
        assert!(ev("DTSTART:20261224T210000\nSTATUS:CANCELLED").is_empty());
        assert!(ev("DESCRIPTION:none").is_empty());
    }

    #[test]
    fn titles_and_folded_lines() {
        let e = cal("BEGIN:VEVENT\nSUMMARY:A long\n  one\\, with\\nescapes\\; a\n  \\\\ and é\nDTSTART;X=\"a:b;c\":20261224T210000\nBEGIN:VALARM\nSUMMARY:not this\nDTSTART:20200101T000000\nEND:VALARM\nEND:VEVENT");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].title, "A long one, with escapes; a \\ and é");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.24"]);
        assert!(words(&"é".repeat(5000)).chars().count() < 210);
        assert_eq!(words("a\u{202e}b\u{7}c"), "ab c");
    }

    #[test]
    fn repeats() {
        let all = |r: &str| on(&ev(&format!("DTSTART:20261201T090000\nRRULE:{r}")), d(2026, 11, 20), d(2027, 1, 15));
        assert_eq!(all("FREQ=DAILY;COUNT=3"), ["12.1", "12.2", "12.3"]);
        assert_eq!(all("FREQ=DAILY;INTERVAL=10;UNTIL=20261221T090000Z"), ["12.1", "12.11", "12.21"]);
        assert_eq!(all("FREQ=DAILY;INTERVAL=10;UNTIL=20261221"), ["12.1", "12.11", "12.21"]);
        // (an end in UTC for one with no zone: this clock's, two hours ahead here; all day: its own day)
        let east = |u: i64| utc(u + 7200);
        let n = |e: &[Event]| days(e, d(2026, 11, 20), d(2027, 1, 15), &east).len();
        assert_eq!(n(&ev("DTSTART:20261201T090000\nRRULE:FREQ=DAILY;UNTIL=20261203T065900Z")), 2);
        assert_eq!(n(&ev("DTSTART:20261201T090000\nRRULE:FREQ=DAILY;UNTIL=20261203T070000Z")), 3);
        for u in ["20261202T220000Z", "20261203T000000Z", "20261203T235959Z"] { assert_eq!(n(&ev(&format!("DTSTART;VALUE=DATE:20261201\nRRULE:FREQ=DAILY;UNTIL={u}"))), 3, "{u}"); }
        assert_eq!(all("FREQ=WEEKLY;COUNT=3"), ["12.1", "12.8", "12.15"]);
        assert_eq!(all("FREQ=WEEKLY;BYDAY=TU,TH;COUNT=4"), ["12.1", "12.3", "12.8", "12.10"]);
        assert_eq!(all("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;WKST=MO;COUNT=4"), ["12.1", "12.6", "12.15", "12.20"]);
        assert_eq!(all("FREQ=MONTHLY"), ["12.1", "1.1"]);
        assert_eq!(all("FREQ=MONTHLY;BYDAY=1TU,-1FR;COUNT=3"), ["12.1", "12.25", "1.5"]);
        assert_eq!(all("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2"), ["12.1", "12.31"]);
        assert_eq!(all("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=2"), ["12.1", "12.31"]);
        // (not understood: once)
        assert_eq!(all("FREQ=HOURLY"), ["12.1"]);
        assert_eq!(all("FREQ=DAILY;BYHOUR=9,12"), ["12.1"]);
        assert_eq!(all("nonsense"), ["12.1"]);
        // (yearly, from long ago; the 29th of February only in leap years; the 31st only where there is one)
        let old = ev("DTSTART;VALUE=DATE:19841228\nRRULE:FREQ=YEARLY");
        assert_eq!(on(&old, d(2026, 12, 1), d(2027, 1, 10)), ["12.28"]);
        let leap = ev("DTSTART;VALUE=DATE:20240229\nRRULE:FREQ=YEARLY");
        assert!(on(&leap, d(2027, 2, 1), d(2027, 3, 31)).is_empty());
        assert_eq!(on(&leap, d(2028, 2, 1), d(2028, 3, 31)), ["2.29"]);
        let end = ev("DTSTART;VALUE=DATE:20260131\nRRULE:FREQ=MONTHLY");
        assert_eq!(on(&end, d(2026, 2, 1), d(2026, 5, 31)), ["3.31", "5.31"]);
        let thanks = ev("DTSTART;VALUE=DATE:20201126\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=4TH");
        assert_eq!(on(&thanks, d(2026, 11, 1), d(2026, 11, 30)), ["11.26"]);
        // (every other year keeps its step, however far on it's looked at)
        let two = ev("DTSTART;VALUE=DATE:20001215\nRRULE:FREQ=YEARLY;INTERVAL=2");
        assert_eq!(on(&two, d(2026, 12, 1), d(2026, 12, 31)), ["12.15"]);
        assert!(on(&two, d(2027, 12, 1), d(2027, 12, 31)).is_empty());
        let three = ev("DTSTART;VALUE=DATE:20000101\nRRULE:FREQ=DAILY;INTERVAL=3");
        for x in d(2026, 12, 1)..d(2026, 12, 31) { assert_eq!(!on(&three, x, x).is_empty(), (x - d(2000, 1, 1)) % 3 == 0); }
    }

    #[test]
    fn times_left_out_or_moved() {
        let e = ev("DTSTART:20261201T090000\nRRULE:FREQ=DAILY;COUNT=6\nEXDATE:20261202T090000,20261204T090000");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.1", "12.3", "12.5", "12.6"]);
        let e = ev("DTSTART;TZID=Europe/Madrid:20261201T090000\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE:20261202T080000Z\nEXDATE;TZID=Europe/Madrid:20261203T090000");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.1", "12.4"]);
        let e = cal("BEGIN:VEVENT\nUID:a\nSUMMARY:x\nDTSTART:20261201T090000\nRRULE:FREQ=WEEKLY;COUNT=3\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nSUMMARY:moved\nRECURRENCE-ID:20261208T090000\nDTSTART:20261209T110000\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261215T090000\nDTSTART:20261215T090000\nSTATUS:CANCELLED\nEND:VEVENT");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.1", "12.9"]);
        assert_eq!(at(&e, d(2026, 12, 9)), [(Some(39600), "moved".to_string())]);
        // (all day, and left out by a time: midnight in UTC, midnight there)
        let e = ev("DTSTART;VALUE=DATE:20261201\nRRULE:FREQ=DAILY;COUNT=5\nEXDATE:20261202T000000Z\nEXDATE;TZID=Europe/Madrid:20261204T000000");
        assert!(!on(&e, d(2026, 12, 1), d(2026, 12, 31)).contains(&"12.2".to_string()), "{:?}", on(&e, d(2026, 12, 1), d(2026, 12, 31)));
        let e = ev("DTSTART:20261201T090000\nRDATE:20261205T100000,20261207T090000");
        assert_eq!(on(&e, d(2026, 12, 1), d(2026, 12, 31)), ["12.1", "12.5", "12.7"]);
        assert_eq!(at(&e, d(2026, 12, 5))[0].0, Some(36000));
    }

    #[test]
    fn zones() {
        // (10:00 in Madrid is 9:00 UTC in winter, 8:00 in summer; a daily one keeps its own clock)
        let e = ev("DTSTART;TZID=Europe/Madrid:20260101T100000\nRRULE:FREQ=DAILY");
        assert_eq!(at(&e, d(2026, 12, 21))[0].0, Some(9 * 3600));
        assert_eq!(at(&e, d(2026, 7, 1))[0].0, Some(8 * 3600));
        assert_eq!(at(&e, d(2026, 3, 28))[0].0, Some(9 * 3600));
        assert_eq!(at(&e, d(2026, 3, 29))[0].0, Some(8 * 3600));
        // (past the table's end, from the rule after it)
        assert_eq!(at(&e, d(2065, 7, 1))[0].0, Some(8 * 3600));
        assert_eq!(at(&e, d(2065, 12, 1))[0].0, Some(9 * 3600));
        // (the other side of the world: another day here)
        let e = ev("DTSTART;TZID=Asia/Tokyo:20261221T060000");
        assert_eq!(at(&e, d(2026, 12, 20))[0].0, Some(21 * 3600));
        let e = ev("DTSTART;TZID=\"/freeassociation.sourceforge.net/America/New_York\":20260701T120000");
        assert_eq!(at(&e, d(2026, 7, 1))[0].0, Some(16 * 3600));
        assert_eq!(at(&ev("DTSTART:20261221T100000Z"), d(2026, 12, 21))[0].0, Some(36000));
        // (no such zone, or a way out of the folder: this computer's clock)
        for z in ["Mars/Olympus", "../../etc/passwd", "/etc/passwd", ""] { assert_eq!(at(&ev(&format!("DTSTART;TZID={z}:20261221T100000")), d(2026, 12, 21))[0].0, Some(36000), "{z}"); }
        // (Outlook's name, told by the file itself)
        let e = cal("BEGIN:VTIMEZONE\nTZID:Romance Standard Time\nBEGIN:STANDARD\nDTSTART:16011028T030000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010325T020000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nSUMMARY:x\nDTSTART;TZID=Romance Standard Time:20260101T100000\nRRULE:FREQ=DAILY\nEND:VEVENT");
        for (day, h) in [(d(2026, 1, 15), 9), (d(2026, 3, 28), 9), (d(2026, 3, 29), 8), (d(2026, 10, 24), 8), (d(2026, 10, 25), 9)] { assert_eq!(at(&e, day)[0].0, Some(h * 3600), "{:?}", civil(day)); }
    }

    #[test]
    fn a_zones_rules_are_read() {
        let r = Rules::read("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        assert_eq!((r.std, r.off(d(2026, 7, 1) * 86400), r.off(d(2026, 12, 1) * 86400)), (3600, 7200, 3600));
        // (the south: summer over the new year)
        let r = Rules::read("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!((r.off(d(2026, 1, 1) * 86400), r.off(d(2026, 7, 1) * 86400)), (39600, 36000));
        assert_eq!(Rules::read("<-03>3").unwrap().std, -10800);
        assert_eq!(Rules::read("IST-5:30").unwrap().std, 19800);
        for bad in ["", "CET", "CET-1CEST", "CET-1CEST,M13.5.0,M10.5.0", "<x", "CET-1CEST,M3.5.0", "CET-é"] { assert!(Rules::read(bad).is_none(), "{bad}"); }
        // (the hour skipped, and the one that comes twice)
        let z = Tz { at: Vec::new(), first: 0, after: Rules::read("CET-1CEST,M3.5.0,M10.5.0/3") };
        assert_eq!(z.utc(d(2026, 3, 29) * 86400 + 9000), d(2026, 3, 29) * 86400 + 5400);
        assert_eq!(z.utc(d(2026, 10, 25) * 86400 + 9000), d(2026, 10, 25) * 86400 + 1800);
        // (agrees with the C library over this computer's own zone's table)
        assert!(Tz::read(b"TZif2 cut short").is_none());
    }

    /// the system's zones read as the C library reads them
    #[test]
    fn zones_agree_with_date() {
        for z in ["Europe/Madrid", "America/New_York", "Australia/Sydney", "Asia/Kolkata", "America/Sao_Paulo", "Africa/Casablanca", "Europe/Dublin"] {
            let Some(tz) = Zones::system(z) else { continue };
            for u in [0i64, 500_000_000, 1_234_567_890, 1_766_000_000, 1_782_900_000, 2_400_000_000, 3_000_000_000] {
                let Ok(o) = std::process::Command::new("date").env("TZ", z).args(["-d", &format!("@{u}"), "+%z"]).output() else { return };
                let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
                let Ok(n) = t.trim_start_matches(['+', '-']).parse::<i64>() else { return };
                let want = (n / 100 * 3600 + n % 100 * 60) * if t.starts_with('-') { -1 } else { 1 };
                assert_eq!(tz.off(u), want, "{z} {u}");
            }
        }
    }

    /// files that try to be slow: each month of them is worked out in a moment
    #[test]
    fn nasty_files_are_quick() {
        let t = std::time::Instant::now();
        let mut s = String::from("BEGIN:VCALENDAR\n");
        for i in 0..20_000 { s += &format!("BEGIN:VEVENT\nUID:{i}\nSUMMARY:e{i}\nDTSTART:15830101T000000\nRRULE:FREQ=DAILY;COUNT=999999999;BYDAY=MO,TU,WE,TH,FR,SA,SU\nEND:VEVENT\n"); }
        let e = parse(&s, EVENTS_MAX);
        assert_eq!(e.len(), 20_000);
        let _ = days(&e, d(2026, 12, 1), d(2027, 1, 11), &utc);
        for r in ["FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", "FREQ=YEARLY;INTERVAL=100000", "FREQ=MONTHLY;INTERVAL=100000;BYDAY=5MO", "FREQ=DAILY;INTERVAL=99999999999999999999", "FREQ=WEEKLY;BYSETPOS=9", "FREQ=DAILY;COUNT=0"] { let _ = on(&ev(&format!("DTSTART:20200101T000000\nRRULE:{r}")), d(3999, 1, 1), d(3999, 3, 1)); }
        // (one endless line, one with no end, nothing but beginnings)
        let _ = parse(&"x".repeat(5_000_000), 10);
        let _ = parse(&format!("BEGIN:VEVENT\nSUMMARY:{}", " y\n ".repeat(1_000_000)), 10);
        let _ = parse(&"BEGIN:X\n".repeat(500_000), 10);
        let long = ev("DTSTART;VALUE=DATE:20000101\nDTEND;VALUE=DATE:39991231");
        let _ = days(&long, d(2026, 12, 1), d(2027, 1, 11), &utc);
        assert!(t.elapsed().as_secs() < if cfg!(debug_assertions) { 60 } else { 6 }, "{:?}", t.elapsed());
    }

    /// a good file with bytes changed, cut and repeated at random: never a crash
    #[test]
    fn broken_files_never_crash() {
        let good = "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:Own\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:é1\r\nSUMMARY:Cena\\, año\r\nDTSTART;TZID=Own:20261224T210000\r\nDTEND:20261225T000000Z\r\nRRULE:FREQ=MONTHLY;INTERVAL=2;BYDAY=-1TH,2MO;BYSETPOS=-1;COUNT=12;WKST=SU\r\nEXDATE:20270128T200000Z,20270225\r\nRDATE:20261230T100000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261231\r\nDURATION:P2W3DT4H\r\nRRULE:FREQ=YEARLY;UNTIL=20301231;BYMONTHDAY=-1,31\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut r = 0x9e3779b97f4a7c15u64;
        let mut next = move |n: usize| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r % n.max(1) as u64) as usize };
        for _ in 0..4000 {
            let mut b = good.as_bytes().to_vec();
            for _ in 0..1 + next(6) {
                let i = next(b.len());
                match next(4) { 0 => b[i] = next(256) as u8, 1 => b[i] = b"0123456789-+:;=,TZ\n "[next(20)], 2 => { let j = (i + next(40)).min(b.len()); b.drain(i..j); } _ => { let j = (i + next(40)).min(b.len()); let c = b[i..j].to_vec(); let at = next(b.len()); b.splice(at..at, c); } }
                if b.is_empty() { break; }
            }
            let e = parse(&String::from_utf8_lossy(&b), 100);
            let _ = days(&e, d(2026, 12, 1), d(2027, 1, 11), &utc);
        }
        let z = std::fs::read("/usr/share/zoneinfo/Europe/Madrid").unwrap_or_default();
        for _ in 0..if z.is_empty() { 0 } else { 3000 } {
            let mut b = z.clone();
            for _ in 0..1 + next(4) { let i = next(b.len()); b[i] = next(256) as u8; }
            b.truncate(next(b.len() + 1).max(1));
            if let Some(t) = Tz::read(&b) { let _ = (t.off(0), t.utc(1_766_000_000), t.off(9_000_000_000)); }
        }
    }

    #[test]
    fn a_folder_is_read_and_read_again() {
        let dir = std::env::temp_dir().join(format!("monolith-ics-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("work/deeper")).unwrap();
        let one = "BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261224T210000\nEND:VEVENT\n";
        for f in ["a.ics", "b.ICS", "work/c.ics", "work/deeper/no.ics", "note.txt", ".hidden.ics"] { std::fs::write(dir.join(f), one).unwrap(); }
        std::fs::write(dir.join("bad.ics"), [0xff, 0xfe, 0, 1, 2]).unwrap();
        let l = files(&dir);
        assert_eq!(l.len(), 4);
        assert_eq!(load(&l).events.len(), 3);
        std::fs::write(dir.join("a.ics"), one.repeat(2)).unwrap();
        let again = files(&dir);
        assert!(again != l);
        assert_eq!(load(&again).events.len(), 4);
        assert!(files(&dir.join("none")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
