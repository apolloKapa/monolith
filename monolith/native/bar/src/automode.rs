//! Light by day and dark at night (Settings → Appearance → Switch by itself): at the sun's own
//! times where you are, worked out here (nothing is asked of the internet), or at hours of yours.
//! Dark or light picked by hand stays until the next change, also over a restart. From an idea and
//! a first version by willow (tqe0, #74).

use serde_json::Value;

/// which stretch of day or night the look was last set for ("2026-12-22 dark")
#[derive(Default)]
pub struct AutoMode { done: Option<String> }

fn file() -> String { format!("{}/auto-mode", crate::makepal::state_dir()) }

/// the mode at `now` (minutes of the day) and since when: light from `rise`, dark from `set`.
/// `days`: today's date and yesterday's (a night began before midnight)
fn stretch(now: i64, rise: i64, set: i64, days: &[String; 2]) -> (&'static str, String) {
    let light = crate::nightlight::between(now, rise, set);
    let (mode, since) = if light { ("light", rise) } else { ("dark", set) };
    (mode, format!("{} {mode}", days[usize::from(since > now)]))
}

fn today(v: &Value) -> (&'static str, String) {
    let now = { let (h, m, _) = crate::stats::clock_parts().0; (h * 60 + m) as i64 };
    let date = |off| { let t = crate::wellpage::local_day(off); format!("{:04}-{:02}-{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday) };
    let days = [date(0), date(-1)];
    let t = &v["theme"];
    if t["autoWhen"].as_str() == Some("custom") {
        let at = |k: &str, d: &str| { let m = crate::nightlight::mins(t[k].as_str().unwrap_or(d)); if m < 0 { crate::nightlight::mins(d) } else { m } };
        return stretch(now, at("autoLight", "07:00"), at("autoDark", "20:00"), &days);
    }
    match crate::nightlight::sun_today(v) {
        // (no place set for the weather: Night light's evening)
        None => stretch(now, 7 * 60, 20 * 60, &days),
        Some(Ok((rise, set))) => stretch(now, rise, set, &days),
        // (it doesn't set, or doesn't rise, there now)
        Some(Err(up)) => { let m = if up { "light" } else { "dark" }; (m, format!("all day {m}")) }
    }
}

impl AutoMode {
    /// switched on, or its times changed: today's mode at once
    pub fn changed(&mut self) { self.done = Some(String::new()); }

    /// looked at now and then; true when the look was switched
    pub fn tick(&mut self) -> bool {
        let v = crate::settings::current();
        if v["theme"]["autoMode"].as_bool() != Some(true) { return false; }
        let (mode, stretch) = today(&v);
        let done = self.done.get_or_insert_with(|| std::fs::read_to_string(file()).unwrap_or_default());
        if done.trim() == stretch { return false; }
        if v["theme"]["mode"].as_str().unwrap_or("dark") != mode {
            let also = crate::prefs::also("theme.mode", &mode.into(), &v);
            // (not taken, a full disk say: tried again at the next look)
            if !crate::settings::write("theme.mode", mode.into()) { return false; }
            for (k, x) in also { match x { Some(x) => { crate::settings::write(k, x); } None => { crate::settings::unset(k); } } }
        }
        let _ = crate::secure::write_private(std::path::Path::new(&file()), stretch.as_bytes());
        *done = stretch;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn days() -> [String; 2] { ["22".into(), "21".into()] }

    #[test]
    fn day_is_light_and_night_is_one_stretch_over_midnight() {
        let at = |h: i64, m: i64| stretch(h * 60 + m, 7 * 60 + 30, 17 * 60, &days());
        assert_eq!(at(7, 29), ("dark", "21 dark".into()));
        assert_eq!(at(7, 30), ("light", "22 light".into()));
        assert_eq!(at(16, 59), ("light", "22 light".into()));
        assert_eq!(at(17, 0), ("dark", "22 dark".into()));
        // (after midnight it's still the evening's: a mode picked by hand then stays till morning)
        assert_eq!(stretch(5, 450, 1020, &["23".into(), "22".into()]).1, "22 dark");
    }

    #[test]
    fn hours_the_other_way_round_work_too() {
        // (light at night, for someone who works then)
        let at = |h: i64| stretch(h * 60, 20 * 60, 7 * 60, &days());
        assert_eq!(at(22), ("light", "22 light".into()));
        assert_eq!(at(3), ("light", "21 light".into()));
        assert_eq!(at(12), ("dark", "22 dark".into()));
    }
}
