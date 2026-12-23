//! Public holidays for the calendars (#84): worked out here from each country's own rules, nothing is
//! asked of the internet. Which country: calendar.holidays: "auto" (the one of the weather's place),
//! "off", or a country's two letters.
//!
//! Only days off in the whole country (or by its national law) are here. Checked for every year
//! from 2024 to 2050 against python-holidays and Nager.Date, Colombia against
//! calendario-colombia.com, Japan, the United Kingdom, the Netherlands and Canada against their
//! governments' lists.
//!
//! Left out, as no rule gives them:
//! - days the government picks each year: Argentina's and Hungary's bridge days, Russia's moved
//!   days off, China's swapped working days (its days off by law are there), election days
//!   (South Korea's of 2026 and 2028 are there), one-off days, Greece's 1 May when it's moved off
//!   the Easter days, a day off some employers give in Canada for one on a weekend
//! - Turkey's two feasts outside 2026–2027 (the lists differ by a day for 2028), and the lunar days
//!   of South Korea (with its days in place of a weekend's) and China outside 2026–2028 (their fixed
//!   days are there in any year); Turkey's half days; New Zealand's Matariki after 2035
//! - days of one region only: Easter Monday and the August bank holiday in the United Kingdom,
//!   the days of Spain's, Germany's, Switzerland's, Canada's and Australia's regions, and a Sunday
//!   holiday moved to Monday by some of Spain's
//! - days that are a custom, not a day off by law: Carnival in Brazil and Portugal, Corpus Christi
//!   in Brazil, the eves in Sweden, Finland and Denmark
//!
//! Ukraine's are there though its days off are suspended under martial law.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value;
use tiny_skia::Color;

use crate::i18n::{tr, trf};
use crate::ics::{civil, day_of, month_len, weekday, Day};
use crate::palette::Colors;

/// the countries known: their two letters, their English names (each a text of the catalogues)
pub const COUNTRIES: &[(&str, &str)] = &[
    ("AR", "Argentina"), ("AU", "Australia"), ("AT", "Austria"), ("BE", "Belgium"), ("BR", "Brazil"), ("CA", "Canada"), ("CL", "Chile"), ("CN", "China"), ("CO", "Colombia"),
    ("HR", "Croatia"), ("CZ", "Czechia"), ("DK", "Denmark"), ("FI", "Finland"), ("FR", "France"), ("DE", "Germany"), ("GR", "Greece"), ("HU", "Hungary"), ("IE", "Ireland"),
    ("IT", "Italy"), ("JP", "Japan"), ("MX", "Mexico"), ("NL", "Netherlands"), ("NZ", "New Zealand"), ("NO", "Norway"), ("PE", "Peru"), ("PL", "Poland"), ("PT", "Portugal"),
    ("RO", "Romania"), ("RU", "Russia"), ("KR", "South Korea"), ("ES", "Spain"), ("SE", "Sweden"), ("CH", "Switzerland"), ("TR", "Turkey"), ("UA", "Ukraine"),
    ("GB", "United Kingdom"), ("US", "United States"),
];
/// the rules are as they've been since then (before it several countries had others)
const SINCE: i32 = 2024;

// ── the country ──

fn known(cc: &str) -> Option<&'static str> { COUNTRIES.iter().find(|c| c.0.eq_ignore_ascii_case(cc)).map(|c| c.0) }
pub fn name(cc: &str) -> &'static str { COUNTRIES.iter().find(|c| c.0 == cc).map_or("", |c| c.1) }

/// the country whose holidays are shown (none: off, or no place, or a country not known here)
pub fn country(v: &Value) -> Option<&'static str> {
    match v["calendar"]["holidays"].as_str().unwrap_or("auto") { "off" => None, "auto" | "" => place(v), cc => known(cc) }
}
/// the weather's place's: its country_code, or for a place set before that was kept, its time
/// zone's (a zone is one country's in the system's list of them)
fn place(v: &Value) -> Option<&'static str> {
    let l = &v["weather"]["location"];
    match l["country_code"].as_str() { Some(cc) if !cc.is_empty() => known(cc), _ => zone(l["timezone"].as_str()?) }
}
fn zone(id: &str) -> Option<&'static str> {
    static LAST: Mutex<Option<(String, Option<&'static str>)>> = Mutex::new(None);
    if !id.contains('/') { return None; }
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((z, c)) = g.as_ref() { if z == id { return *c; } }
    let dirs = std::env::var("TZDIR").into_iter().chain(["/usr/share/zoneinfo", "/etc/zoneinfo", "/usr/share/lib/zoneinfo"].map(String::from));
    let c = dirs.filter_map(|d| std::fs::read_to_string(format!("{d}/zone.tab")).ok()).find_map(|t| zone_in(&t, id));
    *g = Some((id.to_string(), c));
    c
}
/// (zone.tab: country, place, zone, a tab between them)
fn zone_in(tab: &str, id: &str) -> Option<&'static str> {
    // (two names that changed)
    let id = match id { "Europe/Kiev" => "Europe/Kyiv", "America/Buenos_Aires" => "America/Argentina/Buenos_Aires", z => z };
    tab.lines().filter(|l| !l.starts_with('#')).find_map(|l| { let mut f = l.split('\t'); let cc = f.next()?; (f.nth(1)? == id).then(|| known(cc))? })
}

// ── what the calendars ask ──

/// the holidays from a day to another, each with its name in the shell's language
pub fn days(from: Day, to: Day) -> HashMap<Day, String> {
    country(&crate::settings::current()).map(|cc| between(cc, from, to)).unwrap_or_default()
}
fn between(cc: &str, from: Day, to: Day) -> HashMap<Day, String> {
    let mut out: HashMap<Day, String> = HashMap::new();
    for y in civil(from).0..=civil(to).0 {
        // (a new year's day off can be in the year before)
        for (d, name, moved) in year(cc, y).into_iter().chain(year(cc, y + 1)).filter(|h| h.0 >= from && h.0 <= to && civil(h.0).0 == y) {
            let n = if moved { trf("{} (observed)", &[&tr(name)]) } else { tr(name).to_string() };
            out.entry(d).and_modify(|t| if !t.split(" · ").any(|x| x == n) { *t = format!("{t} · {n}"); }).or_insert(n);
        }
    }
    out
}
/// this month's, for the small calendars: which of its days are
pub fn of_month(y: i32, m: u32) -> u32 {
    let first = day_of(y, m, 1);
    days(first, first + month_len(y, m) as i64 - 1).keys().fold(0, |b, d| b | 1 << (d - first + 1))
}
/// what they're worked out from: when it changes, a calendar is drawn again
pub fn stamp() -> String { format!("{:?}|{}", country(&crate::settings::current()), crate::i18n::lang()) }

// ── their colour ──

/// a colour's hue (degrees), how much colour is in it (0..1), its luminance
fn look(c: Color) -> (f32, f32, f32) {
    // (draw::c keeps red and blue the other way round, as the screen's buffers have them)
    let (r, g, b) = (c.blue(), c.green(), c.red());
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d < 0.001 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } * 60.0;
    let lin = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    (h, d, 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}
fn contrast(a: f32, b: f32) -> f32 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }
fn apart(a: f32, b: f32) -> f32 { let d = (a - b).rem_euclid(360.0); d.min(360.0 - d) }

/// the holidays' colour: the palette's third one, where it reads as another than the accent (today,
/// the day picked, the events) and stands out on the cards; else an orange, or with an orange theme
/// a teal, as light or dark as the theme needs
pub fn ink(c: &Colors) -> Color {
    let (ah, ad, _) = look(c.accent);
    let bg = look(c.m("surface_container_high", (26, 26, 26), 1.0)).2;
    let third = c.m("tertiary", (0, 0, 0), 1.0);
    let (h, d, l) = look(third);
    let own = |h: f32| ad < 0.12 || apart(h, ah) >= 40.0;
    if d >= 0.16 && own(h) && contrast(l, bg) >= 4.5 { return third; }
    let dark = bg < 0.2;
    let (r, g, b) = match (own(28.0), dark) { (true, true) => (255, 176, 102), (true, false) => (150, 72, 0), (false, true) => (112, 214, 200), (false, false) => (0, 98, 88) };
    crate::draw::c(r, g, b, 255)
}

// ── a year of them ──

/// Easter Sunday, the western and the eastern (Julian rules, by our calendar: 1900 to 2099)
fn easter(y: i32, east: bool) -> Day {
    if east {
        let (a, b, c) = (y % 4, y % 7, y % 19);
        let d = (19 * c + 15) % 30;
        let e = (2 * a + 4 * b - d + 34) % 7;
        let n = d + e + 114;
        return day_of(y, (n / 31) as u32, (n % 31 + 1) as u32) + 13;
    }
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    day_of(y, (n / 31) as u32, (n % 31 + 1) as u32)
}

/// a year being filled
struct Year { y: i32, easter: Day, out: Vec<(Day, &'static str, bool)> }
const MON: u32 = 0;
const THU: u32 = 3;
const FRI: u32 = 4;
const SAT: u32 = 5;
const SUN: u32 = 6;

impl Year {
    fn put(&mut self, d: Day, n: &'static str) { self.out.push((d, n, false)); }
    fn on(&mut self, m: u32, d: u32, n: &'static str) { self.put(day_of(self.y, m, d), n); }
    fn list(&mut self, l: &[(u32, u32, &'static str)]) { for (m, d, n) in l { self.on(*m, *d, n); } }
    /// days counted from Easter Sunday, by their usual names
    fn easter(&mut self, offs: &[i64]) {
        for o in offs {
            let n = match o { -48 => "Clean Monday", -3 => "Maundy Thursday", -2 => "Good Friday", -1 => "Holy Saturday", 0 => "Easter Sunday", 1 => "Easter Monday", 39 => "Ascension Day", 49 => "Pentecost", 50 => "Whit Monday", _ => "Corpus Christi" };
            self.put(self.easter + o, n);
        }
    }
    /// the first such weekday on that date or after it
    fn after(&self, w: u32, m: u32, d: u32) -> Day { let x = day_of(self.y, m, d); x + (w as i64 - weekday(x) as i64).rem_euclid(7) }
    /// a month's first (second…) such weekday, or its last
    fn nth(&mut self, n: u32, w: u32, m: u32, name: &'static str) { let d = self.after(w, m, 1 + 7 * (n - 1)); self.put(d, name); }
    fn last(&mut self, w: u32, m: u32, name: &'static str) { let d = self.after(w, m, month_len(self.y, m) - 6); self.put(d, name); }
    /// kept on the Monday after, unless it's one itself (Colombia's Ley Emiliani)
    fn emiliani(&mut self, m: u32, d: u32, n: &'static str) { let x = self.after(MON, m, d); self.put(x, n); }
    /// a day off as well, in place of one on a weekend
    fn lieu(&mut self, d: Day, n: &'static str) { self.out.push((d, n, true)); }
    /// …on the Monday; and for two days in a row, on the Monday and the Tuesday
    fn monday_too(&mut self, m: u32, d: u32, n: &'static str) { let x = day_of(self.y, m, d); if weekday(x) >= SAT { self.lieu(x + 7 - weekday(x) as i64, n); } }
    fn pair_too(&mut self, m: u32, d: u32, a: &'static str, b: &'static str) {
        let x = day_of(self.y, m, d);
        match weekday(x) { FRI => self.lieu(x + 3, b), SAT => { self.lieu(x + 2, a); self.lieu(x + 3, b); } SUN => self.lieu(x + 2, a), _ => {} }
    }
}

/// a year's holidays in a country: the day, its name, whether it's the day off in place of it
fn year(cc: &str, y: i32) -> Vec<(Day, &'static str, bool)> {
    if !(SINCE..2100).contains(&y) { return Vec::new(); }
    let mut l = Year { y, easter: easter(y, matches!(cc, "GR" | "RO" | "UA")), out: Vec::with_capacity(24) };
    if cc != "JP" { l.on(1, 1, "New Year's Day"); }
    // (Christmas: its own day further down where it's another)
    if !matches!(cc, "JP" | "CN" | "TR" | "RU") { l.on(12, 25, "Christmas Day"); }
    match cc {
        "CO" => {
            l.easter(&[-3, -2]);
            l.list(&[(5, 1, "Labour Day"), (7, 20, "Independence Day"), (8, 7, "Battle of Boyacá"), (12, 8, "Immaculate Conception")]);
            for (m, d, n) in [(1, 6, "Epiphany"), (3, 19, "Saint Joseph's Day"), (6, 29, "Saints Peter and Paul"), (8, 15, "Assumption of Mary"), (10, 12, "Day of Ethnic and Cultural Diversity"), (11, 1, "All Saints' Day"), (11, 11, "Independence of Cartagena")] { l.emiliani(m, d, n); }
            // (Ley 2578 of 2026)
            if y >= 2026 { l.emiliani(7, 9, "Our Lady of Chiquinquirá"); }
            // (the church's days are Thursdays and a Friday, their days off the Mondays after)
            for (o, n) in [(43, "Ascension Day"), (64, "Corpus Christi"), (71, "Sacred Heart")] { l.put(l.easter + o, n); }
        }
        "ES" => { l.easter(&[-2]); l.list(&[(1, 6, "Epiphany"), (5, 1, "Labour Day"), (8, 15, "Assumption of Mary"), (10, 12, "National Day"), (11, 1, "All Saints' Day"), (12, 6, "Constitution Day"), (12, 8, "Immaculate Conception")]); }
        "MX" => {
            l.nth(1, MON, 2, "Constitution Day");
            l.nth(3, MON, 3, "Benito Juárez's Birthday");
            l.list(&[(5, 1, "Labour Day"), (9, 16, "Independence Day")]);
            l.nth(3, MON, 11, "Revolution Day");
            if (y - 2024) % 6 == 0 { l.on(10, 1, "Change of Federal Government"); }
        }
        "AR" => {
            for o in [-48, -47] { l.put(l.easter + o, "Carnival"); }
            l.easter(&[-2]);
            l.list(&[(3, 24, "Day of Remembrance for Truth and Justice"), (4, 2, "Malvinas Day"), (5, 1, "Labour Day"), (5, 25, "May Revolution"), (6, 20, "Flag Day"), (7, 9, "Independence Day"), (12, 8, "Immaculate Conception")]);
            // (Tuesday and Wednesday to the Monday before, Thursday and Friday to the one after; not
            // onto another holiday)
            for (m, d, n) in [(6, 17, "General Güemes Day"), (8, 17, "General San Martín Day"), (10, 12, "Day of Respect for Cultural Diversity"), (11, 20, "National Sovereignty Day")] {
                let x = day_of(y, m, d);
                let to = match weekday(x) { w @ 1..=2 => x - w as i64, w @ 3..=4 => x + 7 - w as i64, _ => x };
                l.put(if to == day_of(y, 6, 20) { x } else { to }, n);
            }
        }
        "CL" => {
            l.easter(&[-2, -1]);
            l.list(&[(5, 1, "Labour Day"), (5, 21, "Navy Day"), (7, 16, "Our Lady of Mount Carmel"), (8, 15, "Assumption of Mary"), (9, 18, "Independence Day"), (9, 19, "Army Day"), (11, 1, "All Saints' Day"), (12, 8, "Immaculate Conception")]);
            // (the winter solstice's day there)
            l.on(6, turn(y, 20.908, 0.24163), "Indigenous Peoples' Day");
            for (m, d, n) in [(6, 29, "Saints Peter and Paul"), (10, 12, "Meeting of Two Worlds")] { let x = day_of(y, m, d); l.put(match weekday(x) { w @ 1..=3 => x - w as i64, FRI => x + 3, _ => x }, n); }
            let x = day_of(y, 10, 31);
            l.put(match weekday(x) { 1 => x - 4, 2 => x + 2, _ => x }, "Reformation Day");
            // (a day more where the national days or the new year leave one alone by a weekend)
            match weekday(day_of(y, 9, 18)) { 1 | SAT => l.on(9, 17, "National Holiday"), 2 => l.on(9, 20, "National Holiday"), _ => {} }
            if weekday(day_of(y, 1, 1)) == SUN { l.on(1, 2, "National Holiday"); }
        }
        "PE" => {
            l.easter(&[-3, -2]);
            l.list(&[(5, 1, "Labour Day"), (6, 7, "Flag Day"), (6, 29, "Saints Peter and Paul"), (7, 23, "Air Force Day"), (7, 28, "Independence Day"), (7, 29, "Independence Day"), (8, 6, "Battle of Junín"), (8, 30, "Saint Rose of Lima"), (10, 8, "Battle of Angamos"), (11, 1, "All Saints' Day"), (12, 8, "Immaculate Conception"), (12, 9, "Battle of Ayacucho")]);
        }
        "US" => {
            l.nth(3, MON, 1, "Martin Luther King Jr. Day");
            l.nth(3, MON, 2, "Washington's Birthday");
            l.last(MON, 5, "Memorial Day");
            l.list(&[(6, 19, "Juneteenth"), (7, 4, "Independence Day"), (11, 11, "Veterans Day")]);
            l.nth(1, MON, 9, "Labor Day");
            l.nth(2, MON, 10, "Columbus Day");
            l.nth(4, THU, 11, "Thanksgiving");
            // (Saturday's off on the Friday, Sunday's on the Monday)
            for (m, d, n) in [(1, 1, "New Year's Day"), (6, 19, "Juneteenth"), (7, 4, "Independence Day"), (11, 11, "Veterans Day"), (12, 25, "Christmas Day")] { let x = day_of(y, m, d); match weekday(x) { SAT => l.lieu(x - 1, n), SUN => l.lieu(x + 1, n), _ => {} } }
        }
        "CA" => {
            l.easter(&[-2]);
            // (the Monday before 25 May)
            let v = l.after(MON, 5, 18);
            l.put(v, "Victoria Day");
            l.list(&[(7, 1, "Canada Day"), (9, 30, "National Day for Truth and Reconciliation"), (11, 11, "Remembrance Day"), (12, 26, "Boxing Day")]);
            l.nth(1, MON, 9, "Labour Day");
            l.nth(2, MON, 10, "Thanksgiving");
        }
        "GB" => {
            l.easter(&[-2]);
            l.monday_too(1, 1, "New Year's Day");
            l.nth(1, MON, 5, "Early May Bank Holiday");
            l.last(MON, 5, "Spring Bank Holiday");
            l.on(12, 26, "Boxing Day");
            l.pair_too(12, 25, "Christmas Day", "Boxing Day");
        }
        "IE" => {
            l.easter(&[1]);
            let feb = day_of(y, 2, 1);
            let b = if weekday(feb) == FRI { feb } else { l.after(MON, 2, 1) };
            l.put(b, "Saint Brigid's Day");
            l.list(&[(3, 17, "Saint Patrick's Day"), (12, 26, "Saint Stephen's Day")]);
            for m in [5, 6, 8] { l.nth(1, MON, m, "Bank Holiday"); }
            l.last(MON, 10, "Bank Holiday");
        }
        "AU" => {
            l.easter(&[-2, 1]);
            l.list(&[(1, 26, "Australia Day"), (4, 25, "Anzac Day"), (12, 26, "Boxing Day")]);
            l.monday_too(1, 1, "New Year's Day");
            l.monday_too(1, 26, "Australia Day");
            l.pair_too(12, 25, "Christmas Day", "Boxing Day");
        }
        "NZ" => {
            l.easter(&[-2, 1]);
            l.list(&[(1, 2, "Day after New Year's Day"), (2, 6, "Waitangi Day"), (4, 25, "Anzac Day"), (12, 26, "Boxing Day")]);
            l.pair_too(1, 1, "New Year's Day", "Day after New Year's Day");
            l.pair_too(12, 25, "Christmas Day", "Boxing Day");
            l.monday_too(2, 6, "Waitangi Day");
            l.monday_too(4, 25, "Anzac Day");
            l.nth(1, MON, 6, "King's Birthday");
            l.nth(4, MON, 10, "Labour Day");
            // (Matariki: the law's own list)
            const STARS: [(u32, u32); 12] = [(6, 28), (6, 20), (7, 10), (6, 25), (7, 14), (7, 6), (6, 21), (7, 11), (7, 2), (6, 24), (7, 7), (6, 29)];
            if let Some((m, d)) = STARS.get((y - 2024) as usize) { l.on(*m, *d, "Matariki"); }
        }
        "FR" => { l.easter(&[1, 39, 50]); l.list(&[(5, 1, "Labour Day"), (5, 8, "Victory Day"), (7, 14, "National Day"), (8, 15, "Assumption of Mary"), (11, 1, "All Saints' Day"), (11, 11, "Armistice Day")]); }
        "DE" => { l.easter(&[-2, 1, 39, 50]); l.list(&[(5, 1, "Labour Day"), (10, 3, "German Unity Day"), (12, 26, "Second Day of Christmas")]); }
        "AT" => { l.easter(&[1, 39, 50, 60]); l.list(&[(1, 6, "Epiphany"), (5, 1, "Labour Day"), (8, 15, "Assumption of Mary"), (10, 26, "National Day"), (11, 1, "All Saints' Day"), (12, 8, "Immaculate Conception"), (12, 26, "Saint Stephen's Day")]); }
        "CH" => { l.easter(&[39]); l.on(8, 1, "National Day"); }
        "BE" => { l.easter(&[1, 39, 50]); l.list(&[(5, 1, "Labour Day"), (7, 21, "National Day"), (8, 15, "Assumption of Mary"), (11, 1, "All Saints' Day"), (11, 11, "Armistice Day")]); }
        "NL" => {
            l.easter(&[-2, 0, 1, 39, 49, 50]);
            // (a day before when it's a Sunday)
            let k = day_of(y, 4, 27);
            l.put(if weekday(k) == SUN { k - 1 } else { k }, "King's Day");
            l.list(&[(5, 5, "Liberation Day"), (12, 26, "Second Day of Christmas")]);
        }
        "IT" => {
            l.easter(&[0, 1]);
            l.list(&[(1, 6, "Epiphany"), (4, 25, "Liberation Day"), (5, 1, "Labour Day"), (6, 2, "Republic Day"), (8, 15, "Assumption of Mary"), (11, 1, "All Saints' Day"), (12, 8, "Immaculate Conception"), (12, 26, "Saint Stephen's Day")]);
            if y >= 2026 { l.on(10, 4, "Saint Francis of Assisi"); }
        }
        "PT" => {
            l.easter(&[-2, 0, 60]);
            l.list(&[(4, 25, "Freedom Day"), (5, 1, "Labour Day"), (6, 10, "Portugal Day"), (8, 15, "Assumption of Mary"), (10, 5, "Republic Day"), (11, 1, "All Saints' Day"), (12, 1, "Restoration of Independence"), (12, 8, "Immaculate Conception")]);
        }
        "BR" => { l.easter(&[-2]); l.list(&[(4, 21, "Tiradentes Day"), (5, 1, "Labour Day"), (9, 7, "Independence Day"), (10, 12, "Our Lady of Aparecida"), (11, 2, "All Souls' Day"), (11, 15, "Republic Day"), (11, 20, "Black Awareness Day")]); }
        "PL" => {
            l.easter(&[0, 1, 49, 60]);
            l.list(&[(1, 6, "Epiphany"), (5, 1, "Labour Day"), (5, 3, "Constitution Day"), (8, 15, "Assumption of Mary"), (11, 1, "All Saints' Day"), (11, 11, "Independence Day"), (12, 26, "Second Day of Christmas")]);
            if y >= 2025 { l.on(12, 24, "Christmas Eve"); }
        }
        "CZ" => {
            l.easter(&[-2, 1]);
            l.list(&[(5, 1, "Labour Day"), (5, 8, "Victory Day"), (7, 5, "Saints Cyril and Methodius"), (7, 6, "Jan Hus Day"), (9, 28, "Czech Statehood Day"), (10, 28, "Independence Day"), (11, 17, "Freedom and Democracy Day"), (12, 24, "Christmas Eve"), (12, 26, "Second Day of Christmas")]);
        }
        "HU" => {
            l.easter(&[-2, 0, 1, 49, 50]);
            l.list(&[(3, 15, "1848 Revolution Day"), (5, 1, "Labour Day"), (8, 20, "State Foundation Day"), (10, 23, "1956 Revolution Day"), (11, 1, "All Saints' Day"), (12, 24, "Christmas Eve"), (12, 26, "Second Day of Christmas")]);
        }
        "HR" => {
            l.easter(&[0, 1, 60]);
            l.list(&[(1, 6, "Epiphany"), (5, 1, "Labour Day"), (5, 30, "Statehood Day"), (6, 22, "Anti-Fascist Struggle Day"), (8, 5, "Victory Day"), (8, 15, "Assumption of Mary"), (11, 1, "All Saints' Day"), (11, 18, "Remembrance Day"), (12, 26, "Saint Stephen's Day")]);
        }
        "RO" => {
            l.easter(&[-2, 0, 1, 49, 50]);
            l.list(&[(1, 2, "Day after New Year's Day"), (1, 6, "Epiphany"), (1, 7, "Saint John the Baptist"), (1, 24, "Unification Day"), (5, 1, "Labour Day"), (6, 1, "Children's Day"), (8, 15, "Assumption of Mary"), (11, 30, "Saint Andrew's Day"), (12, 1, "National Day"), (12, 26, "Second Day of Christmas")]);
        }
        "GR" => { l.easter(&[-48, -2, 0, 1, 50]); l.list(&[(1, 6, "Epiphany"), (3, 25, "Independence Day"), (5, 1, "Labour Day"), (8, 15, "Assumption of Mary"), (10, 28, "Ohi Day"), (12, 26, "Second Day of Christmas")]); }
        "RU" => {
            for d in [2, 3, 4, 5, 6, 8] { l.on(1, d, "New Year holidays"); }
            l.list(&[(1, 7, "Christmas Day"), (2, 23, "Defender of the Fatherland Day"), (3, 8, "International Women's Day"), (5, 1, "Labour Day"), (5, 9, "Victory Day"), (6, 12, "Russia Day"), (11, 4, "Unity Day")]);
        }
        "UA" => {
            l.easter(&[0, 49]);
            l.list(&[(3, 8, "International Women's Day"), (5, 1, "Labour Day"), (5, 8, "Day of Remembrance and Victory"), (6, 28, "Constitution Day"), (7, 15, "Statehood Day"), (8, 24, "Independence Day"), (10, 1, "Defenders' Day")]);
        }
        "SE" | "FI" => {
            l.easter(&[-2, 0, 1, 39, 49]);
            l.list(&[(1, 6, "Epiphany"), (5, 1, "Labour Day"), (12, 26, "Second Day of Christmas")]);
            if cc == "SE" { l.on(6, 6, "National Day"); } else { l.on(12, 6, "Independence Day"); }
            let (mid, all) = (l.after(SAT, 6, 20), l.after(SAT, 10, 31));
            l.put(mid, "Midsummer Day");
            l.put(all, "All Saints' Day");
        }
        "NO" => { l.easter(&[-3, -2, 0, 1, 39, 49, 50]); l.list(&[(5, 1, "Labour Day"), (5, 17, "Constitution Day"), (12, 26, "Second Day of Christmas")]); }
        "DK" => { l.easter(&[-3, -2, 0, 1, 39, 49, 50]); l.on(12, 26, "Second Day of Christmas"); }
        "TR" => {
            l.list(&[(4, 23, "National Sovereignty and Children's Day"), (5, 1, "Labour Day"), (5, 19, "Atatürk, Youth and Sports Day"), (7, 15, "Democracy and National Unity Day"), (8, 30, "Victory Day"), (10, 29, "Republic Day")]);
            // (as Diyanet's calendar has them)
            for (of, m, d, n, name) in [(2026, 3, 20, 3, "Eid al-Fitr"), (2026, 5, 27, 4, "Eid al-Adha"), (2027, 3, 9, 3, "Eid al-Fitr"), (2027, 5, 16, 4, "Eid al-Adha")] { if of == y { for i in 0..n { l.on(m, d + i, name); } } }
        }
        "JP" => japan(&mut l),
        "KR" => korea(&mut l),
        "CN" => {
            l.list(&[(5, 1, "Labour Day"), (10, 1, "National Day"), (10, 2, "National Day"), (10, 3, "National Day")]);
            if y >= 2025 { l.on(5, 2, "Labour Day"); }
            // (Qingming: when the sun gets there, as Japan's equinoxes)
            l.on(4, ((y % 100) as f32 * 0.2422 + 4.81) as u32 - (y % 100 / 4) as u32, "Tomb-Sweeping Day");
            // (the new year, the dragon boats, the full moon of autumn)
            for (of, a, b, c) in [(2026, (2, 17), (6, 19), (9, 25)), (2027, (2, 6), (6, 9), (9, 15)), (2028, (1, 26), (5, 28), (10, 3))] {
                if of != y { continue; }
                let n = day_of(y, a.0, a.1);
                for i in -1..3 { l.put(n + i, "Lunar New Year"); }
                l.on(b.0, b.1, "Dragon Boat Festival");
                l.on(c.0, c.1, "Mid-Autumn Festival");
            }
        }
        _ => l.out.clear(),
    }
    l.out
}

/// the day of a month the sun turns on (an equinox, a solstice): `at` is when it did in
/// 2000, `more` how much of a day it comes later each year
fn turn(y: i32, at: f64, more: f64) -> u32 { let n = y - 2000; (at + more * n as f64 - (n / 4) as f64) as u32 }

fn japan(l: &mut Year) {
    l.list(&[(1, 1, "New Year's Day"), (2, 11, "Foundation Day"), (2, 23, "Emperor's Birthday"), (4, 29, "Shōwa Day"), (5, 3, "Constitution Day"), (5, 4, "Greenery Day"), (5, 5, "Children's Day"), (8, 11, "Mountain Day"), (11, 3, "Culture Day"), (11, 23, "Labour Thanksgiving Day")]);
    l.nth(2, MON, 1, "Coming of Age Day");
    l.nth(3, MON, 7, "Marine Day");
    l.nth(3, MON, 9, "Respect for the Aged Day");
    l.nth(2, MON, 10, "Sports Day");
    l.on(3, turn(l.y, 20.6870, 0.242194), "Vernal Equinox Day");
    l.on(9, turn(l.y, 23.0927, 0.242194), "Autumnal Equinox Day");
    let own: Vec<Day> = l.out.iter().map(|h| h.0).collect();
    for &d in &own {
        // (one on a Sunday: the next day that isn't one; a day between two: one as well)
        if weekday(d) == SUN { let mut x = d + 1; while own.contains(&x) { x += 1; } l.put(x, "Substitute Holiday"); }
        else if own.contains(&(d + 2)) && !own.contains(&(d + 1)) && weekday(d + 1) != SUN { l.put(d + 1, "Citizens' Holiday"); }
    }
}

fn korea(l: &mut Year) {
    l.list(&[(3, 1, "Independence Movement Day"), (5, 5, "Children's Day"), (6, 6, "Memorial Day"), (8, 15, "Liberation Day"), (10, 3, "National Foundation Day"), (10, 9, "Hangul Day")]);
    if l.y >= 2026 { l.list(&[(5, 1, "Labour Day"), (7, 17, "Constitution Day")]); }
    // (the lunar days, the elections, and the days off in place of one on a weekend: the government's list)
    type Listed = (&'static [(u32, u32, &'static str)], &'static [(u32, u32, &'static str)]);
    let (own, lieu): Listed = match l.y {
        2026 => (&[(2, 16, "Lunar New Year"), (2, 17, "Lunar New Year"), (2, 18, "Lunar New Year"), (5, 24, "Buddha's Birthday"), (6, 3, "Election Day"), (9, 24, "Chuseok"), (9, 25, "Chuseok"), (9, 26, "Chuseok")],
            &[(3, 2, "Independence Movement Day"), (5, 25, "Buddha's Birthday"), (8, 17, "Liberation Day"), (10, 5, "National Foundation Day")]),
        2027 => (&[(2, 6, "Lunar New Year"), (2, 7, "Lunar New Year"), (2, 8, "Lunar New Year"), (5, 13, "Buddha's Birthday"), (9, 14, "Chuseok"), (9, 15, "Chuseok"), (9, 16, "Chuseok")],
            &[(2, 9, "Lunar New Year"), (5, 3, "Labour Day"), (7, 19, "Constitution Day"), (8, 16, "Liberation Day"), (10, 4, "National Foundation Day"), (10, 11, "Hangul Day"), (12, 27, "Christmas Day")]),
        2028 => (&[(1, 26, "Lunar New Year"), (1, 27, "Lunar New Year"), (1, 28, "Lunar New Year"), (4, 12, "Election Day"), (5, 2, "Buddha's Birthday"), (10, 2, "Chuseok"), (10, 3, "Chuseok"), (10, 4, "Chuseok")], &[(10, 5, "Chuseok")]),
        _ => (&[], &[]),
    };
    l.list(own);
    for (m, d, n) in lieu { l.lieu(day_of(l.y, *m, *d), n); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// every country's days of 2026, 2027 and 2028 (month and day), as the published lists have them,
    /// but for the days the top of this file says are left out
    const LISTS: &[(&str, &str, &str, &str)] = &[
        ("AR", "0101 0216 0217 0324 0402 0403 0501 0525 0615 0620 0709 0817 1012 1123 1208 1225", "0101 0208 0209 0324 0326 0402 0501 0525 0620 0621 0709 0816 1011 1120 1208 1225", "0101 0228 0229 0324 0402 0414 0501 0525 0617 0620 0709 0821 1016 1120 1208 1225"),
        ("AT", "0101 0106 0406 0501 0514 0525 0604 0815 1026 1101 1208 1225 1226", "0101 0106 0329 0501 0506 0517 0527 0815 1026 1101 1208 1225 1226", "0101 0106 0417 0501 0525 0605 0615 0815 1026 1101 1208 1225 1226"),
        ("AU", "0101 0126 0403 0406 0425 1225 1226 1228", "0101 0126 0326 0329 0425 1225 1226 1227 1228", "0101 0103 0126 0414 0417 0425 1225 1226"),
        ("BE", "0101 0406 0501 0514 0525 0721 0815 1101 1111 1225", "0101 0329 0501 0506 0517 0721 0815 1101 1111 1225", "0101 0417 0501 0525 0605 0721 0815 1101 1111 1225"),
        ("BR", "0101 0403 0421 0501 0907 1012 1102 1115 1120 1225", "0101 0326 0421 0501 0907 1012 1102 1115 1120 1225", "0101 0414 0421 0501 0907 1012 1102 1115 1120 1225"),
        ("CA", "0101 0403 0518 0701 0907 0930 1012 1111 1225 1226", "0101 0326 0524 0701 0906 0930 1011 1111 1225 1226", "0101 0414 0522 0701 0904 0930 1009 1111 1225 1226"),
        ("CH", "0101 0514 0801 1225", "0101 0506 0801 1225", "0101 0525 0801 1225"),
        ("CL", "0101 0403 0404 0501 0521 0621 0629 0716 0815 0918 0919 1012 1031 1101 1208 1225", "0101 0326 0327 0501 0521 0621 0628 0716 0815 0917 0918 0919 1011 1031 1101 1208 1225", "0101 0414 0415 0501 0521 0620 0626 0716 0815 0918 0919 1009 1027 1101 1208 1225"),
        ("CN", "0101 0216 0217 0218 0219 0405 0501 0502 0619 0925 1001 1002 1003", "0101 0205 0206 0207 0208 0405 0501 0502 0609 0915 1001 1002 1003", "0101 0125 0126 0127 0128 0404 0501 0502 0528 1001 1002 1003"),
        ("CO", "0101 0112 0323 0402 0403 0501 0518 0608 0615 0629 0713 0720 0807 0817 1012 1102 1116 1208 1225", "0101 0111 0322 0325 0326 0501 0510 0531 0607 0705 0712 0720 0807 0816 1018 1101 1115 1208 1225", "0101 0110 0320 0413 0414 0501 0529 0619 0626 0703 0710 0720 0807 0821 1016 1106 1113 1208 1225"),
        ("CZ", "0101 0403 0406 0501 0508 0705 0706 0928 1028 1117 1224 1225 1226", "0101 0326 0329 0501 0508 0705 0706 0928 1028 1117 1224 1225 1226", "0101 0414 0417 0501 0508 0705 0706 0928 1028 1117 1224 1225 1226"),
        ("DE", "0101 0403 0406 0501 0514 0525 1003 1225 1226", "0101 0326 0329 0501 0506 0517 1003 1225 1226", "0101 0414 0417 0501 0525 0605 1003 1225 1226"),
        ("DK", "0101 0402 0403 0405 0406 0514 0524 0525 1225 1226", "0101 0325 0326 0328 0329 0506 0516 0517 1225 1226", "0101 0413 0414 0416 0417 0525 0604 0605 1225 1226"),
        ("ES", "0101 0106 0403 0501 0815 1012 1101 1206 1208 1225", "0101 0106 0326 0501 0815 1012 1101 1206 1208 1225", "0101 0106 0414 0501 0815 1012 1101 1206 1208 1225"),
        ("FI", "0101 0106 0403 0405 0406 0501 0514 0524 0620 1031 1206 1225 1226", "0101 0106 0326 0328 0329 0501 0506 0516 0626 1106 1206 1225 1226", "0101 0106 0414 0416 0417 0501 0525 0604 0624 1104 1206 1225 1226"),
        ("FR", "0101 0406 0501 0508 0514 0525 0714 0815 1101 1111 1225", "0101 0329 0501 0506 0508 0517 0714 0815 1101 1111 1225", "0101 0417 0501 0508 0525 0605 0714 0815 1101 1111 1225"),
        ("GB", "0101 0403 0504 0525 1225 1226 1228", "0101 0326 0503 0531 1225 1226 1227 1228", "0101 0103 0414 0501 0529 1225 1226"),
        ("GR", "0101 0106 0223 0325 0410 0412 0413 0501 0601 0815 1028 1225 1226", "0101 0106 0315 0325 0430 0501 0502 0503 0621 0815 1028 1225 1226", "0101 0106 0228 0325 0414 0416 0417 0501 0605 0815 1028 1225 1226"),
        ("HR", "0101 0106 0405 0406 0501 0530 0604 0622 0805 0815 1101 1118 1225 1226", "0101 0106 0328 0329 0501 0527 0530 0622 0805 0815 1101 1118 1225 1226", "0101 0106 0416 0417 0501 0530 0615 0622 0805 0815 1101 1118 1225 1226"),
        ("HU", "0101 0315 0403 0405 0406 0501 0524 0525 0820 1023 1101 1224 1225 1226", "0101 0315 0326 0328 0329 0501 0516 0517 0820 1023 1101 1224 1225 1226", "0101 0315 0414 0416 0417 0501 0604 0605 0820 1023 1101 1224 1225 1226"),
        ("IE", "0101 0202 0317 0406 0504 0601 0803 1026 1225 1226", "0101 0201 0317 0329 0503 0607 0802 1025 1225 1226", "0101 0207 0317 0417 0501 0605 0807 1030 1225 1226"),
        ("IT", "0101 0106 0405 0406 0425 0501 0602 0815 1004 1101 1208 1225 1226", "0101 0106 0328 0329 0425 0501 0602 0815 1004 1101 1208 1225 1226", "0101 0106 0416 0417 0425 0501 0602 0815 1004 1101 1208 1225 1226"),
        ("JP", "0101 0112 0211 0223 0320 0429 0503 0504 0505 0506 0720 0811 0921 0922 0923 1012 1103 1123", "0101 0111 0211 0223 0321 0322 0429 0503 0504 0505 0719 0811 0920 0923 1011 1103 1123", "0101 0110 0211 0223 0320 0429 0503 0504 0505 0717 0811 0918 0922 1009 1103 1123"),
        ("KR", "0101 0216 0217 0218 0301 0302 0501 0505 0524 0525 0603 0606 0717 0815 0817 0924 0925 0926 1003 1005 1009 1225", "0101 0206 0207 0208 0209 0301 0501 0503 0505 0513 0606 0717 0719 0815 0816 0914 0915 0916 1003 1004 1009 1011 1225 1227", "0101 0126 0127 0128 0301 0412 0501 0502 0505 0606 0717 0815 1002 1003 1004 1005 1009 1225"),
        ("MX", "0101 0202 0316 0501 0916 1116 1225", "0101 0201 0315 0501 0916 1115 1225", "0101 0207 0320 0501 0916 1120 1225"),
        ("NL", "0101 0403 0405 0406 0427 0505 0514 0524 0525 1225 1226", "0101 0326 0328 0329 0427 0505 0506 0516 0517 1225 1226", "0101 0414 0416 0417 0427 0505 0525 0604 0605 1225 1226"),
        ("NO", "0101 0402 0403 0405 0406 0501 0514 0517 0524 0525 1225 1226", "0101 0325 0326 0328 0329 0501 0506 0516 0517 1225 1226", "0101 0413 0414 0416 0417 0501 0517 0525 0604 0605 1225 1226"),
        ("NZ", "0101 0102 0206 0403 0406 0425 0427 0601 0710 1026 1225 1226 1228", "0101 0102 0104 0206 0208 0326 0329 0425 0426 0607 0625 1025 1225 1226 1227 1228", "0101 0102 0103 0104 0206 0207 0414 0417 0425 0605 0714 1023 1225 1226"),
        ("PE", "0101 0402 0403 0501 0607 0629 0723 0728 0729 0806 0830 1008 1101 1208 1209 1225", "0101 0325 0326 0501 0607 0629 0723 0728 0729 0806 0830 1008 1101 1208 1209 1225", "0101 0413 0414 0501 0607 0629 0723 0728 0729 0806 0830 1008 1101 1208 1209 1225"),
        ("PL", "0101 0106 0405 0406 0501 0503 0524 0604 0815 1101 1111 1224 1225 1226", "0101 0106 0328 0329 0501 0503 0516 0527 0815 1101 1111 1224 1225 1226", "0101 0106 0416 0417 0501 0503 0604 0615 0815 1101 1111 1224 1225 1226"),
        ("PT", "0101 0403 0405 0425 0501 0604 0610 0815 1005 1101 1201 1208 1225", "0101 0326 0328 0425 0501 0527 0610 0815 1005 1101 1201 1208 1225", "0101 0414 0416 0425 0501 0610 0615 0815 1005 1101 1201 1208 1225"),
        ("RO", "0101 0102 0106 0107 0124 0410 0412 0413 0501 0531 0601 0815 1130 1201 1225 1226", "0101 0102 0106 0107 0124 0430 0501 0502 0503 0601 0620 0621 0815 1130 1201 1225 1226", "0101 0102 0106 0107 0124 0414 0416 0417 0501 0601 0604 0605 0815 1130 1201 1225 1226"),
        ("RU", "0101 0102 0103 0104 0105 0106 0107 0108 0223 0308 0501 0509 0612 1104", "0101 0102 0103 0104 0105 0106 0107 0108 0223 0308 0501 0509 0612 1104", "0101 0102 0103 0104 0105 0106 0107 0108 0223 0308 0501 0509 0612 1104"),
        ("SE", "0101 0106 0403 0405 0406 0501 0514 0524 0606 0620 1031 1225 1226", "0101 0106 0326 0328 0329 0501 0506 0516 0606 0626 1106 1225 1226", "0101 0106 0414 0416 0417 0501 0525 0604 0606 0624 1104 1225 1226"),
        ("TR", "0101 0320 0321 0322 0423 0501 0519 0527 0528 0529 0530 0715 0830 1029", "0101 0309 0310 0311 0423 0501 0516 0517 0518 0519 0715 0830 1029", "0101 0423 0501 0519 0715 0830 1029"),
        ("UA", "0101 0308 0412 0501 0508 0531 0628 0715 0824 1001 1225", "0101 0308 0501 0502 0508 0620 0628 0715 0824 1001 1225", "0101 0308 0416 0501 0508 0604 0628 0715 0824 1001 1225"),
        ("US", "0101 0119 0216 0525 0619 0703 0704 0907 1012 1111 1126 1225", "0101 0118 0215 0531 0618 0619 0704 0705 0906 1011 1111 1125 1224 1225 1231", "0101 0117 0221 0529 0619 0704 0904 1009 1110 1111 1123 1225"),
    ];
    fn dates(cc: &str, y: i32) -> String {
        let mut l: Vec<String> = between(cc, day_of(y, 1, 1), day_of(y, 12, 31)).keys().map(|d| { let (_, m, d) = civil(*d); format!("{m:02}{d:02}") }).collect();
        l.sort();
        l.join(" ")
    }
    #[test]
    fn every_country_as_published() {
        assert_eq!(LISTS.len(), COUNTRIES.len());
        for (cc, a, b, c) in LISTS { for (y, l) in [(2026, a), (2027, b), (2028, c)] { assert_eq!(dates(cc, y), *l, "{cc} {y}"); } }
    }

    /// calendario-colombia.com's lists for 2026 and 2027, 19 each, with their names
    #[test]
    fn colombia_to_the_day() {
        const NAMES: [&str; 19] = ["New Year's Day", "Epiphany", "Saint Joseph's Day", "Maundy Thursday", "Good Friday", "Labour Day", "Ascension Day", "Corpus Christi", "Sacred Heart", "Saints Peter and Paul", "Our Lady of Chiquinquirá",
            "Independence Day", "Battle of Boyacá", "Assumption of Mary", "Day of Ethnic and Cultural Diversity", "All Saints' Day", "Independence of Cartagena", "Immaculate Conception", "Christmas Day"];
        for (y, l) in [(2026, [(1, 1), (1, 12), (3, 23), (4, 2), (4, 3), (5, 1), (5, 18), (6, 8), (6, 15), (6, 29), (7, 13), (7, 20), (8, 7), (8, 17), (10, 12), (11, 2), (11, 16), (12, 8), (12, 25)]),
            (2027, [(1, 1), (1, 11), (3, 22), (3, 25), (3, 26), (5, 1), (5, 10), (5, 31), (6, 7), (7, 5), (7, 12), (7, 20), (8, 7), (8, 16), (10, 18), (11, 1), (11, 15), (12, 8), (12, 25)])] {
            let mut got: Vec<(Day, &str)> = year("CO", y).into_iter().map(|h| (h.0, h.1)).collect();
            got.sort();
            assert_eq!(got, l.iter().zip(NAMES).map(|((m, d), n)| (day_of(y, *m, *d), n)).collect::<Vec<_>>());
        }
        // (Chiquinquirá came in 2026)
        assert_eq!(year("CO", 2025).len(), 18);
    }

    #[test]
    fn easters() {
        for (y, w, e) in [(2024, (3, 31), (5, 5)), (2025, (4, 20), (4, 20)), (2026, (4, 5), (4, 12)), (2027, (3, 28), (5, 2)), (2028, (4, 16), (4, 16)), (2038, (4, 25), (4, 25)), (2049, (4, 18), (4, 25))] {
            assert_eq!((easter(y, false), easter(y, true)), (day_of(y, w.0, w.1), day_of(y, e.0, e.1)), "{y}");
        }
    }

    #[test]
    fn days_that_meet_a_year_or_each_other() {
        // (1 January 2028 is a Saturday: the United States' day off is still in 2027)
        let l = between("US", day_of(2027, 12, 20), day_of(2028, 1, 5));
        assert_eq!(l.len(), 4);
        assert!(l[&day_of(2027, 12, 31)].contains("New Year's Day"));
        // (Romania's Whit Monday on Children's Day)
        assert_eq!(between("RO", day_of(2026, 6, 1), day_of(2026, 6, 1)).values().next().unwrap().matches(" · ").count(), 1);
        // (nothing before the rules began, nothing broken in any later year)
        assert!(between("CO", day_of(2020, 1, 1), day_of(2023, 12, 31)).is_empty());
        for (cc, _) in COUNTRIES { for y in SINCE..2100 { assert!(year(cc, y).len() >= 4, "{cc} {y}"); } }
        assert!(between("CO", day_of(-3000, 1, 1), day_of(-3000, 2, 11)).is_empty() && between("CO", day_of(9000, 1, 1), day_of(9000, 2, 11)).is_empty());
    }

    #[test]
    fn whose_they_are() {
        use serde_json::json;
        let at = |set: Value, l: Value| country(&json!({ "calendar": { "holidays": set }, "weather": { "location": l } }));
        assert_eq!(at(Value::Null, json!({ "city": "Medellín", "country_code": "CO" })), Some("CO"));
        assert_eq!(at("auto".into(), json!({ "country_code": "co" })), Some("CO"));
        assert_eq!(at("off".into(), json!({ "country_code": "CO" })), None);
        assert_eq!(at("ES".into(), json!({ "country_code": "CO" })), Some("ES"));
        assert_eq!(at("JP".into(), Value::Null), Some("JP"));
        // (a country not known here, a place without one, none)
        assert_eq!(at(Value::Null, json!({ "country_code": "ZZ", "timezone": "America/Bogota" })), None);
        assert_eq!(at(Value::Null, json!({ "timezone": "auto" })), None);
        assert_eq!(at(Value::Null, Value::Null), None);
        let tab = "# a list\nCO\t+0436-07405\tAmerica/Bogota\nUA\t+5026+03031\tEurope/Kyiv\tmost of Ukraine\nAD\t+4230+00131\tEurope/Andorra\n";
        assert_eq!(["America/Bogota", "Europe/Kiev", "Europe/Andorra", "America/Lima"].map(|z| zone_in(tab, z)), [Some("CO"), Some("UA"), None, None]);
    }

    /// in every colour theme, dark and light: another colour than the accent, and readable
    #[test]
    fn their_colour_stands_out() {
        let mut c = crate::draw::Painter::new().colors.clone();
        let mut n = 0;
        for bg in [(30, 28, 34), (17, 17, 17), (45, 52, 60), (236, 230, 240), (255, 255, 255), (222, 226, 230)] {
            let dark = bg.0 < 128;
            for accent in [(208, 188, 255), (255, 183, 77), (138, 180, 248), (120, 220, 200), (255, 138, 128), (200, 200, 200), (103, 80, 164), (166, 80, 0), (0, 104, 90), (60, 60, 60)] {
                for third in [(239, 184, 200), (125, 82, 96), (192, 192, 192), accent, (255, 240, 0), (0, 90, 160)] {
                    c.accent = crate::draw::c(accent.0, accent.1, accent.2, 255);
                    c.roles.insert("tertiary".into(), third);
                    c.roles.insert("surface_container_high".into(), bg);
                    let i = ink(&c);
                    let (h, d, l) = look(i);
                    let (ah, ad, _) = look(c.accent);
                    assert!(d >= 0.16 && (ad < 0.12 || apart(h, ah) >= 40.0), "{bg:?} {accent:?} {third:?}");
                    assert!(contrast(l, look(crate::draw::c(bg.0, bg.1, bg.2, 255)).2) >= 4.4, "{bg:?} {accent:?} {third:?} {dark}");
                    n += 1;
                }
            }
        }
        assert_eq!(n, 360);
    }

    /// every country's years, a line each, to compare with a published list:
    /// HOLIDAYS_OUT=file cargo test holidays_written -- --ignored
    #[test]
    #[ignore]
    fn holidays_written() {
        let Ok(to) = std::env::var("HOLIDAYS_OUT") else { return };
        let mut t = String::new();
        for (cc, _) in COUNTRIES { for y in SINCE..=2050 { for (d, n, moved) in year(cc, y) { let (yy, m, dd) = civil(d); t += &format!("{cc}\t{y}\t{yy}-{m:02}-{dd:02}\t{n}\t{moved}\n"); } } }
        std::fs::write(to, t).unwrap();
    }
}
