//! How fast a job goes and how long it has left, as the progress window says them: looked at a
//! few times a second, smoothed, so the speed is the speed now without twitching and the time
//! left counts down without jumping about. Nothing is said before there is enough to go on.

use std::time::Duration;
use crate::i18n::trf;

/// a look no sooner than this after the last one (seconds): a speed over less is noise
const APART: f64 = 0.25;
/// the speed now follows what is measured over about this long; the one the time left is
/// worked out from, over this long
const QUICK: f64 = 2.5;
const SLOW: f64 = 12.0;
/// the time left goes to a new guess over about this long (it counts down by itself meanwhile)
const SETTLE: f64 = 6.0;
/// nothing is said before it ran this long and was looked at this often
const WARM: f64 = 3.0;
const LOOKS: u32 = 5;
/// the most points the graph keeps (thinned out past it)
const POINTS: usize = 240;

#[derive(Clone, Debug, Default)]
pub struct Pace {
    /// the last look: when (seconds it ran, pauses left out) and how far it was
    at: f64,
    done: u64,
    looks: u32,
    /// how long it was looked at (from where the bar last began)
    since: f64,
    quick: f64,
    slow: f64,
    /// the time left as it is counted down, and as it is said (kept until it has really moved on)
    left: Option<f64>,
    said: Option<u64>,
    /// the graph goes by time (no telling how far) until there is a whole to be a part of
    timed: bool,
    /// the speed along the way, for the graph: (how far, 0 to 1, or the seconds it ran when
    /// there is no telling how far; the speed there)
    pub graph: Vec<(f32, f32)>,
}

impl Pace {
    /// a look at the job: it ran `ran` seconds (pauses left out) and is `done` of `total` (0: no
    /// telling) along
    pub fn look(&mut self, ran: f64, done: u64, total: u64) {
        let dt = ran - self.at;
        if dt < APART {
            return;
        }
        // (the bar began again (the next archive, the next step): measured from here)
        if done < self.done {
            self.at = ran;
            self.done = done;
            self.left = None;
            self.said = None;
            self.since = 0.0;
            self.graph.clear();
            return;
        }
        if (total == 0) != self.timed {
            self.timed = total == 0;
            self.graph.clear();
        }
        let v = (done - self.done) as f64 / dt;
        self.at = ran;
        self.done = done;
        self.looks += 1;
        self.since += dt;
        if self.looks == 1 {
            self.quick = v;
            self.slow = v;
        } else {
            // (the first seconds count by how long each was: a job begins slowly (files opened, a
            // drive waking), and that first look held the speed down for SLOW seconds, so a short
            // copy said twice the time it had left until it was nearly done)
            let part = |over: f64| (1.0 - (-dt / over).exp()).max((dt / self.since).min(1.0));
            let (q, s) = (part(QUICK), part(SLOW));
            self.quick += (v - self.quick) * q;
            self.slow += (v - self.slow) * s;
        }
        let x = if total > 0 { (done as f64 / total as f64).min(1.0) } else { ran };
        self.graph.push((x as f32, self.quick as f32));
        if self.graph.len() > POINTS {
            // (every other one of the older half goes: the line keeps its shape)
            let mut k = 0;
            self.graph.retain(|_| {
                k += 1;
                k > POINTS / 2 || k % 2 == 0
            });
        }
        if total == 0 || done >= total || ran < WARM || self.looks < LOOKS || self.slow <= 0.0 {
            if total == 0 || done >= total {
                self.left = None;
                self.said = None;
            }
            return;
        }
        // (a day at most: a copy that all but stands still isn't "about 4,000 hours")
        let guess = ((total - done) as f64 / self.slow).min(86_400.0);
        let left = match self.left {
            None => guess,
            // (it counts down as time goes; what the speed now says pulls it over gently)
            Some(was) => {
                let counted = (was - dt).max(0.0);
                counted + (guess - counted) * (1.0 - (-dt / SETTLE).exp())
            }
        };
        self.left = Some(left);
        // (said in round steps, and a new one only once it is well past the old: never back and
        // forth between two)
        let now = rounded(left);
        self.said = match self.said {
            Some(s) if (left - s as f64).abs() < step(left as u64) as f64 * 0.75 => Some(s),
            _ => Some(now),
        };
    }

    /// the speed now, in what the job counts a second (None: not known yet)
    pub fn speed(&self) -> Option<f64> {
        (self.looks >= 2).then_some(self.quick.max(0.0))
    }

    /// about how long it has left (None: still working it out)
    pub fn left(&self) -> Option<Duration> {
        self.said.map(Duration::from_secs)
    }

    /// the fastest it went (the graph's top)
    pub fn top(&self) -> f32 {
        self.graph.iter().map(|p| p.1).fold(0.0, f32::max)
    }
}

/// the steps the time left is said in: 5 seconds under a minute, minutes up to an hour, then 5 minutes
fn step(secs: u64) -> u64 {
    if secs < 60 { 5 } else if secs < 3600 { 60 } else { 300 }
}

fn rounded(secs: f64) -> u64 {
    let s = secs.max(0.0).round() as u64;
    let st = step(s);
    ((s + st / 2) / st * st).max(5)
}

/// "About 40 seconds left", "About 2 minutes left", "About 1 hour 20 minutes left"
pub fn left_text(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        trf("About {} left", &[&crate::i18n::count(((s.div_ceil(5) * 5).max(5)) as usize, "{} second", "{} seconds")])
    } else if s < 3600 {
        trf("About {} left", &[&crate::i18n::count(((s + 30) / 60) as usize, "{} minute", "{} minutes")])
    } else {
        let (h, m) = (s / 3600, (s % 3600 + 150) / 300 * 5);
        let (h, m) = if m == 60 { (h + 1, 0) } else { (h, m) };
        let hours = crate::i18n::count((h) as usize, "{} hour", "{} hours");
        if m == 0 { trf("About {} left", &[&hours]) } else { trf("About {} {} left", &[&hours, &crate::i18n::count((m) as usize, "{} minute", "{} minutes")]) }
    }
}

/// "1,204": a count with its thousands apart
pub fn count_text(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    /// a job going at `speed(t)` bytes a second, looked at every `every` seconds until `until`
    fn run(p: &mut Pace, total: u64, from: f64, until: f64, every: f64, done: &mut f64, speed: impl Fn(f64) -> f64, mut each: impl FnMut(f64, &Pace)) {
        let mut t = from;
        while t < until {
            t += every;
            *done = (*done + speed(t) * every).min(total as f64);
            p.look(t, *done as u64, total);
            each(t, p);
        }
    }

    #[test]
    fn nothing_is_said_before_there_is_enough_to_go_on() {
        let mut p = Pace::default();
        let mut done = 0.0;
        run(&mut p, 1000 * MB, 0.0, 2.9, 0.3, &mut done, |_| 10.0 * MB as f64, |t, p| assert!(p.left().is_none(), "at {t}: still working it out"));
        assert!(p.speed().is_some(), "the speed is known sooner");
        run(&mut p, 1000 * MB, 2.9, 5.0, 0.3, &mut done, |_| 10.0 * MB as f64, |_, _| {});
        // (1000 MB at 10 MB a second, 5 seconds in: 95 seconds, said as about 2 minutes)
        let left = p.left().unwrap();
        assert_eq!((left.as_secs(), left_text(left).as_str()), (120, "About 2 minutes left"));
        assert!((p.speed().unwrap() / MB as f64 - 10.0).abs() < 0.2);
        // (no telling how far: a speed, never a time)
        let mut q = Pace::default();
        let mut done = 0.0;
        run(&mut q, 0, 0.0, 10.0, 0.3, &mut done, |_| 1000.0, |_, q| assert!(q.left().is_none()));
        assert!(q.speed().is_some());
    }

    #[test]
    fn a_steady_copy_counts_down_and_never_back_up() {
        let mut p = Pace::default();
        let (mut done, mut last, mut changes) = (0.0, u64::MAX, 0);
        run(&mut p, 3000 * MB, 0.0, 290.0, 0.3, &mut done, |_| 10.0 * MB as f64, |t, p| {
            if let Some(l) = p.left() {
                let l = l.as_secs();
                assert!(l <= last, "at {t}: {l} after {last}");
                if l != last {
                    changes += 1;
                    // (true to within a step)
                    let real = 300.0 - t;
                    assert!((l as f64 - real).abs() <= step(l) as f64, "at {t}: said {l}, really {real}");
                }
                last = l;
            }
        });
        // (minutes above a minute, 5 seconds below: about 4 + 12 steps, not one a look)
        assert!((10..=22).contains(&changes), "{changes} changes");
    }

    #[test]
    fn a_slow_start_is_soon_forgotten() {
        // (the first half second at a tenth of the speed: files opened, a drive waking up)
        for total in [400 * MB, 800 * MB, 1600 * MB] {
            let mut p = Pace::default();
            let mut done = 0.0;
            run(&mut p, total, 0.0, 600.0, 0.3, &mut done, |t| if t < 0.6 { 4.0 } else { 40.0 } * MB as f64, |t, p| {
                let Some(l) = p.left() else { return };
                let real = total as f64 / (40.0 * MB as f64) + 0.54 - t;
                // (right to a step, or a quarter of it while it's still new)
                let off = (l.as_secs() as f64 - real).abs();
                assert!(off <= (step(l.as_secs()) as f64).max(real * 0.25), "{} MB at {t:.1}: said {}, really {real:.1}", total / MB, l.as_secs());
            });
        }
    }

    #[test]
    fn a_twitching_speed_doesn_t_make_the_time_left_jump() {
        // (every other look twice as fast as the one before: 5, 15, 5, 15 MB a second)
        let mut p = Pace::default();
        let (mut done, mut last, mut ups) = (0.0, None::<u64>, 0);
        let mut k = 0;
        let mut speeds = Vec::new();
        run(&mut p, 6000 * MB, 0.0, 400.0, 0.3, &mut done, |t| if ((t / 0.3).round() as u64) % 2 == 0 { 5.0 } else { 15.0 } * MB as f64, |t, p| {
            k += 1;
            if let (Some(l), Some(was)) = (p.left().map(|l| l.as_secs()), last) {
                assert!(l <= was + step(was), "at {t}: {was} → {l}");
                if l > was {
                    ups += 1;
                }
            }
            last = p.left().map(|l| l.as_secs()).or(last);
            if t > 10.0 {
                speeds.push(p.speed().unwrap() / MB as f64);
            }
        });
        assert!(ups <= 2, "it went back up {ups} times");
        // (the speed said stays near the 10 it is on the whole, not at 5 or 15)
        assert!(speeds.iter().all(|v| (8.5..=11.5).contains(v)), "{:?}", speeds.iter().cloned().fold((f64::MAX, 0.0f64), |a, v| (a.0.min(v), a.1.max(v))));
    }

    #[test]
    fn a_stall_of_a_moment_is_ridden_out_and_a_real_slowdown_is_followed() {
        let mut p = Pace::default();
        let mut done = 0.0;
        run(&mut p, 6000 * MB, 0.0, 60.0, 0.3, &mut done, |_| 20.0 * MB as f64, |_, _| {});
        let before = p.left().unwrap().as_secs();
        assert!((225..=255).contains(&before), "{before}");
        // (nothing for a second: the drive caught its breath)
        run(&mut p, 6000 * MB, 60.0, 61.0, 0.3, &mut done, |_| 0.0, |_, _| {});
        let after = p.left().unwrap().as_secs();
        assert!(after <= before + 60, "a second's stall: {before} → {after}");
        // (half the speed from here on: twice as long, said within half a minute, in steps)
        let mut last = after;
        run(&mut p, 6000 * MB, 61.0, 95.0, 0.3, &mut done, |_| 10.0 * MB as f64, |t, p| {
            let l = p.left().unwrap().as_secs();
            assert!(l <= last + 120, "at {t}: {last} → {l}");
            last = l;
        });
        let real = (6000.0 * MB as f64 - done) / (10.0 * MB as f64);
        assert!((last as f64 - real).abs() < real * 0.25, "said {last}, really {real}");
        assert!((p.speed().unwrap() / MB as f64 - 10.0).abs() < 0.5);
    }

    #[test]
    fn a_bar_that_begins_again_is_measured_from_there() {
        let mut p = Pace::default();
        let mut done = 0.0;
        run(&mut p, 100 * MB, 0.0, 8.0, 0.3, &mut done, |_| 10.0 * MB as f64, |_, _| {});
        assert!(p.left().is_some());
        // (the next archive: from nothing again)
        p.look(8.4, 0, 500 * MB);
        assert!(p.left().is_none());
        let mut done = 0.0;
        run(&mut p, 500 * MB, 8.4, 14.0, 0.3, &mut done, |_| 10.0 * MB as f64, |_, _| {});
        let left = p.left().unwrap().as_secs();
        assert!((40..=50).contains(&left), "{left}");
        // (done: nothing left to say)
        p.look(15.0, 500 * MB, 500 * MB);
        assert!(p.left().is_none());
    }

    #[test]
    fn the_graph_keeps_its_shape_and_its_size() {
        let mut p = Pace::default();
        let mut done = 0.0;
        run(&mut p, 100_000 * MB, 0.0, 600.0, 0.3, &mut done, |t| (10.0 + (t / 30.0).sin() * 5.0) * MB as f64, |_, _| {});
        assert!(p.graph.len() <= POINTS && p.graph.len() > POINTS / 3);
        assert!(p.graph.windows(2).all(|w| w[0].0 <= w[1].0), "from left to right");
        assert!((p.top() / MB as f32 - 15.0).abs() < 1.0, "{}", p.top() / MB as f32);
    }

    #[test]
    fn words() {
        let d = Duration::from_secs;
        assert_eq!(left_text(d(3)), "About 5 seconds left");
        assert_eq!(left_text(d(40)), "About 40 seconds left");
        assert_eq!(left_text(d(60)), "About 1 minute left");
        assert_eq!(left_text(d(125)), "About 2 minutes left");
        assert_eq!(left_text(d(3600)), "About 1 hour left");
        assert_eq!(left_text(d(4800)), "About 1 hour 20 minutes left");
        assert_eq!(left_text(d(7190)), "About 2 hours left");
        assert_eq!((count_text(7), count_text(1204), count_text(1_000_000)), ("7".into(), "1,204".into(), "1,000,000".into()));
    }
}
