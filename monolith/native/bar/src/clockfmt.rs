//! How the shell writes a time: 24-hour ("15:05"), or 12-hour with AM / PM ("3:05 PM"), as Settings →
//! Bar → Layout & modules → Clock → 12-hour time says. Every time shown goes through here (#72): the
//! forecast's hours on the Calendar page and the Overview stayed 24-hour while the clock beside them
//! didn't. What's kept in the settings file is always "15:05".

/// the setting: 12-hour with AM / PM
pub fn h12() -> bool { crate::settings::current()["bar"]["clock"]["hour12"].as_bool() == Some(true) }

/// an hour as a 12-hour clock says it (0 and 12 are both 12)
pub fn twelve(h: u32) -> u32 { match h % 12 { 0 => 12, x => x } }
pub fn ap(h: u32) -> &'static str { if h % 24 < 12 { "AM" } else { "PM" } }

/// a time said the way asked for (a clock widget has its own switch)
pub fn hm_as(twelve_hour: bool, h: u32, m: u32) -> String {
    if twelve_hour { format!("{}:{m:02} {}", twelve(h), ap(h)) } else { format!("{h:02}:{m:02}") }
}
/// a time as the shell shows it
pub fn hm(h: u32, m: u32) -> String { hm_as(h12(), h, m) }

/// a whole hour, short where many stand side by side: "15:00", or "3 PM"
fn hour_as(twelve_hour: bool, h: u32) -> String { if twelve_hour { format!("{} {}", twelve(h), ap(h)) } else { format!("{h:02}:00") } }
pub fn hour(h: u32) -> String { hour_as(h12(), h) }

/// a kept time ("15:00") as shown; whole hours short when `short` (the forecast's). Anything that
/// isn't a time comes back as it was
fn kept_as(twelve_hour: bool, t: &str, short: bool) -> String {
    match read(t) { Some((h, 0)) if short => hour_as(twelve_hour, h), Some((h, m)) => hm_as(twelve_hour, h, m), None => t.to_string() }
}
pub fn kept(t: &str) -> String { kept_as(h12(), t, false) }
pub fn kept_hour(t: &str) -> String { kept_as(h12(), t, true) }

/// a time as typed, either way: "21:30", "9:30 PM", "9pm", "9 p. m."
pub fn read(t: &str) -> Option<(u32, u32)> {
    let t: String = t.chars().filter(|c| !c.is_whitespace() && *c != '.').collect::<String>().to_lowercase();
    let (t, pm) = match (t.strip_suffix("am"), t.strip_suffix("pm")) { (Some(r), _) => (r, Some(false)), (_, Some(r)) => (r, Some(true)), _ => (t.as_str(), None) };
    let num = |x: &str| (!x.is_empty() && x.len() <= 2 && x.bytes().all(|b| b.is_ascii_digit())).then(|| x.parse::<u32>().ok()).flatten();
    let (h, m) = match t.split_once(':') { Some((h, m)) => (num(h)?, num(m)?), None if pm.is_some() => (num(t)?, 0), None => return None };
    if m > 59 { return None; }
    match pm {
        None => (h < 24).then_some((h, m)),
        Some(p) => (1..=12).contains(&h).then_some((h % 12 + if p { 12 } else { 0 }, m)),
    }
}
/// the same, as it's kept ("21:30")
pub fn to_keep(t: &str) -> Option<String> { read(t).map(|(h, m)| format!("{h:02}:{m:02}")) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_said_both_ways() {
        for (h, m, long, short) in [(0, 5, "12:05 AM", "12 AM"), (9, 16, "9:16 AM", "9 AM"), (12, 0, "12:00 PM", "12 PM"), (15, 0, "3:00 PM", "3 PM"), (23, 59, "11:59 PM", "11 PM")] {
            assert_eq!(hm_as(true, h, m), long);
            assert_eq!(hour_as(true, h), short);
            assert_eq!(hm_as(false, h, m), format!("{h:02}:{m:02}"));
        }
        assert_eq!(hour_as(false, 9), "09:00");
    }

    #[test]
    fn a_kept_time_is_shown_as_set() {
        assert_eq!(kept_as(true, "15:00", true), "3 PM");
        assert_eq!(kept_as(true, "15:00", false), "3:00 PM");
        assert_eq!(kept_as(true, "15:30", true), "3:30 PM");
        assert_eq!(kept_as(false, "15:00", true), "15:00");
        assert_eq!(kept_as(true, "Now", true), "Now");
        assert_eq!(kept_as(true, "", true), "");
    }

    #[test]
    fn a_typed_time_is_read_either_way() {
        for (t, want) in [("21:30", Some((21, 30))), ("9:30 PM", Some((21, 30))), ("9:30 p. m.", Some((21, 30))), ("9pm", Some((21, 0))), ("12 am", Some((0, 0))), ("12:15PM", Some((12, 15))), ("7:05", Some((7, 5))),
            ("24:00", None), ("13 PM", None), ("0 am", None), ("9", None), ("9:60", None), ("", None), ("pm", None), ("-1:20", None), ("1:2:3", None), ("noon", None)] {
            assert_eq!(read(t), want, "{t}");
        }
        assert_eq!(to_keep("9:05 pm").as_deref(), Some("21:05"));
    }
}
