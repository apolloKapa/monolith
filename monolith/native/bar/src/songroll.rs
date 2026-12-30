//! Another song in the player card (Vinyl): a big record rolls over the song's row, and what it
//! has passed is the new song. Next: left to right. Back: right to left. Skipped again and again,
//! it stops over the sleeve and spins, faster with each press, the cover round in its middle; left
//! alone, it rolls off and there's the song that was landed on.
//!
//! It goes by the presses, not by the songs: the shell looks at the player some four times a
//! second at most (bus::player_said), so of songs skipped fast it only hears of a few.
//! Times are ms by one clock that only goes up; `speed` is the animation speed. What moves goes by
//! `speed`, the waits for a person or a player don't.

/// the big record's radius, and how far past the card's edges its middle sets off and ends
pub const WHEEL: f32 = 75.0;
/// lying on the sleeve it's smaller: whole inside the card, the sleeve's corners behind it
const PARKED: f32 = 60.0;
const PAST: f32 = 3.0;
/// the roll; when the small record sets off (next, back); its way out; its spin
const ROLL: f32 = 620.0;
const OUT_AT: [f32; 2] = [440.0, 600.0];
const OUT: f32 = 380.0;
const SPIN: f32 = 580.0;
const ROLL_CURVE: [f32; 4] = [0.45, 0.1, 0.5, 0.95];
const OUT_CURVE: [f32; 4] = [0.3, 1.35, 0.5, 1.0];
const SPIN_CURVE: [f32; 4] = [0.2, 0.8, 0.2, 1.0];

/// pressed again within this: skipping fast
const QUICK: f64 = 600.0;
/// it goes once nothing was pressed for so long and the last song is so old; no song heard of
/// since the last press: it waits so long for a slow player
const REST: f64 = 450.0;
const HEARD: f64 = 250.0;
const SILENT: f64 = 1200.0;
/// onto the sleeve; the cover coming up in its middle; the row before fading; the words' change
const PARK: f32 = 300.0;
const PARK_CURVE: [f32; 4] = [0.4, 0.1, 0.3, 1.0];
const LABEL: f32 = 180.0;
const GROW: f32 = 220.0;
const FADE: f32 = 120.0;
const WORDS: f32 = 140.0;
/// off again (next, back), and when the small record sets off then
const LEAVE: [f32; 2] = [420.0, 260.0];
const LEAVE_OUT: [f32; 2] = [300.0, 220.0];
const LEAVE_CURVE: [f32; 4] = [0.5, 0.0, 0.75, 0.7];
/// how fast it spins (turns a second): left alone, more with a press, at most; as it comes from
/// rolling; and how soon a press wears off (s)
const IDLE: f32 = 1.2;
const PUSH: f32 = 1.4;
const MOST: f32 = 5.0;
const ROLLING: f32 = 1.7;
const WEARS: f32 = 0.35;
/// a press says which way the next song goes for so long
const WAY: f64 = 3000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Leg {
    Still,
    Across { at: f64 },
    /// `from`: where its middle was; `label`: how far its cover was up; `turn`, `v`: how far it had
    /// turned and how fast it went at the last push, `push`
    Spin { at: f64, from: f32, size: f32, label: f32, turn: f32, v: f32, push: f64 },
    Leave { at: f64, from: f32, size: f32, label: f32, turn: f32, v: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Roll { leg: Leg, back: bool, pressed: Option<(bool, f64)>, way: Option<bool>, heard: f64, pub card_w: f32, pub sleeve: f32, pub speed: f32 }

/// one picture of it. `edge`: the big record's middle (logical px from the card's left; None: it's
/// not there), `radius` how big. `turn`: how far it has turned (turns). `label`: how far the cover in its middle is
/// up (0..1). `split`: what's on its far side is still the song before. `fade`: how much of the row
/// as it was before the spinning still shows. `words`: how far the last change of the words is
/// (the old go in its first half, the new come in its second: never both at once).
/// `out`: how far out the small record is (0 in, 1 out). `unwind`: turns it has left to unwind
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub edge: Option<f32>, pub radius: f32, pub turn: f32, pub label: f32, pub split: bool, pub fade: f32, pub words: f32, pub out: f32, pub unwind: f32, pub back: bool }

/// along a curve, and exactly there at both ends
fn ease(c: [f32; 4], x: f32) -> f32 { if x <= 0.0 { 0.0 } else if x >= 1.0 { 1.0 } else { crate::draw::curve(c, x) } }
fn part(t: f32, from: f32, len: f32) -> f32 { ((t - from) / len).clamp(0.0, 1.0) }
fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }
fn round_for(px: f32) -> f32 { px / (std::f32::consts::TAU * WHEEL) }

impl Roll {
    /// `card_w`: the card's width; `sleeve`: the middle of its cover (pad + COVER / 2)
    pub fn new(card_w: f32, sleeve: f32) -> Roll {
        Roll { leg: Leg::Still, back: false, pressed: None, way: None, heard: f64::MIN, card_w, sleeve, speed: 1.0 }
    }
    fn gone(&self, at: f64, now: f64) -> f32 { (now - at).max(0.0) as f32 * self.speed }
    fn off(&self, right: bool) -> f32 { if right { self.card_w + WHEEL + PAST } else { -(WHEEL + PAST) } }

    /// next or back was pressed (or a media key said so)
    pub fn press(&mut self, back: bool, now: f64) {
        let quick = self.pressed.is_some_and(|p| now - p.1 < QUICK) || self.step(now).edge.is_some();
        self.pressed = Some((back, now));
        self.way = Some(back);
        if quick { self.spin(back, now, true); }
    }
    /// the player plays another song (`another`)
    pub fn song(&mut self, now: f64) {
        self.heard = now;
        if matches!(self.leg, Leg::Spin { .. }) { self.way = None; return; }
        let way = self.way.take().filter(|_| self.pressed.is_some_and(|p| now - p.1 < WAY));
        // (one more while the record is still on the card: skipped elsewhere, or told late)
        if self.step(now).edge.is_some() { self.spin(way.unwrap_or(self.back), now, false); return; }
        self.back = way.unwrap_or(false);
        self.leg = Leg::Across { at: now };
    }
    fn spin(&mut self, back: bool, now: f64, push: bool) {
        let s = self.step(now);
        let dir = if back { -1.0 } else { 1.0 };
        let v = self.pace(now);
        let v = if !push { v } else if v * dir > 0.0 { dir * (v.abs() + PUSH).min(MOST) } else { dir * PUSH };
        self.leg = match self.leg {
            Leg::Spin { at, from, size, label, .. } => Leg::Spin { at, from, size, label, turn: s.turn, v, push: now },
            _ => Leg::Spin { at: now, from: s.edge.unwrap_or(self.off(back)), size: s.radius, label: s.label, turn: s.turn, v, push: now },
        };
        self.back = back;
    }
    /// how fast it turns now (turns a second)
    fn pace(&self, now: f64) -> f32 {
        let dir = if self.back { -1.0 } else { 1.0 };
        match self.leg {
            Leg::Still => 0.0,
            Leg::Across { .. } => ROLLING * dir,
            Leg::Spin { v, push, .. } => { let idle = IDLE * dir; idle + (v - idle) * (-self.gone(push, now) / 1000.0 / WEARS).exp() }
            Leg::Leave { at, v, .. } => v * (-self.gone(at, now) / 1000.0 / WEARS).exp(),
        }
    }
    /// when the spinning ends, as things are
    fn due(&self, since: f64) -> f64 {
        let pressed = self.pressed.map_or(since, |p| p.1.max(since));
        if self.heard >= pressed { (pressed + REST).max(self.heard + HEARD) } else { pressed + SILENT }
    }
    /// before each picture: left alone for long enough, it rolls off; there, it's done
    pub fn tick(&mut self, now: f64) {
        match self.leg {
            Leg::Spin { at, .. } if now >= self.due(at) => {
                let (s, v) = (self.step(now), self.pace(now));
                self.leg = Leg::Leave { at: now, from: s.edge.unwrap_or(self.sleeve), size: s.radius, label: s.label, turn: s.turn, v };
            }
            Leg::Across { at } if self.gone(at, now) >= OUT_AT[self.back as usize] + SPIN => self.leg = Leg::Still,
            Leg::Leave { at, .. } if self.gone(at, now) >= LEAVE_OUT[self.back as usize] + SPIN => self.leg = Leg::Still,
            _ => {}
        }
    }
    /// more pictures wanted (after `tick`)
    pub fn going(&self) -> bool { self.leg != Leg::Still }

    pub fn step(&self, now: f64) -> Step {
        let rest = Step { edge: None, radius: WHEEL, turn: 0.0, label: 0.0, split: false, fade: 0.0, words: 1.0, out: 1.0, unwind: 0.0, back: self.back };
        let b = self.back as usize;
        let comes = |t: f32, at: f32| (ease(OUT_CURVE, part(t, at, OUT)), 0.72 * (1.0 - ease(SPIN_CURVE, part(t, at, SPIN))));
        let words = part(self.gone(self.heard.max(-1.0e9), now), 0.0, WORDS);
        match self.leg {
            Leg::Still => rest,
            Leg::Across { at } => {
                let t = self.gone(at, now);
                let (from, to) = (self.off(self.back), self.off(!self.back));
                let edge = mix(from, to, ease(ROLL_CURVE, part(t, 0.0, ROLL)));
                let (out, unwind) = comes(t, OUT_AT[b]);
                // (as far as it has rolled: no slipping)
                Step { edge: (t < ROLL).then_some(edge), turn: round_for(edge - from), split: t < ROLL, out, unwind, ..rest }
            }
            Leg::Spin { at, from, size, label, turn, v, push } => {
                let (t, p) = (self.gone(at, now), self.gone(push, now) / 1000.0);
                let idle = if self.back { -IDLE } else { IDLE };
                let k = ease(PARK_CURVE, part(t, 0.0, PARK));
                Step { edge: Some(mix(from, self.sleeve, k)), radius: mix(size, PARKED, k), turn: turn + idle * p + (v - idle) * WEARS * (1.0 - (-p / WEARS).exp()),
                    label: mix(label, 1.0, part(t, 0.0, LABEL)), fade: 1.0 - part(t, 0.0, FADE), words, out: 0.0, ..rest }
            }
            Leg::Leave { at, from, size, label, turn, v } => {
                let t = self.gone(at, now);
                let edge = mix(from, self.off(!self.back), ease(LEAVE_CURVE, part(t, 0.0, LEAVE[b])));
                let (out, unwind) = comes(t, LEAVE_OUT[b]);
                Step { edge: (t < LEAVE[b]).then_some(edge), radius: mix(size, WHEEL, part(t, 0.0, GROW)), turn: turn + v * WEARS * (1.0 - (-t / 1000.0 / WEARS).exp()) + round_for(edge - from),
                    label: label * (1.0 - part(t, 0.0, LABEL)), words, out, unwind, ..rest }
            }
        }
    }
}

/// whether `new` (title, artist) is another song than `old`. Players tell the title first and the
/// artist a moment later: an artist alone only counts when `settled` (nothing going on)
pub fn another(old: (&str, &str), new: (&str, &str), settled: bool) -> bool {
    if old.0.is_empty() || new.0.is_empty() { return false; }
    old.0 != new.0 || (settled && !old.1.is_empty() && !new.1.is_empty() && old.1 != new.1)
}

/// the old song's side of the row put over the new one's: `old` and `row` are the same rows of the
/// card (`w` px wide, 4 bytes a px), `edge` in px. Next: the old is right of it. Back: left of it
pub fn put_old(row: &mut [u8], old: &[u8], w: usize, edge: f32, back: bool) {
    let e = edge.round().clamp(0.0, w as f32) as usize;
    let (a, b) = if back { (0, e) } else { (e, w) };
    for (r, o) in row.chunks_exact_mut(w * 4).zip(old.chunks_exact(w * 4)) { r[a * 4..b * 4].copy_from_slice(&o[a * 4..b * 4]); }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: f32 = 340.0;
    const SLEEVE: f32 = 68.0;
    fn roll() -> Roll { Roll::new(W, SLEEVE) }
    /// pictures at 240 Hz from `a` to `b`: no jump of the big record while it's there, and what
    /// it turns goes on from picture to picture
    fn run(r: &mut Roll, a: f64, b: f64) {
        let (mut t, mut last): (f64, Option<Step>) = (a, None);
        while t < b {
            r.tick(t);
            let s = r.step(t);
            if let Some(l) = last {
                if let (Some(x), Some(y)) = (l.edge, s.edge) { assert!((x - y).abs() < 12.0, "{t}: {x} -> {y}"); assert!((l.turn - s.turn).abs() < 0.06, "{t}: turned {} -> {}", l.turn, s.turn); }
                assert!((l.out - s.out).abs() < 0.12 || s.edge.is_some() && s.fade > 0.0, "{t}: the small one {} -> {}", l.out, s.out);
                assert!((l.label - s.label).abs() < 0.1 && (l.radius - s.radius).abs() < 1.0);
            }
            last = Some(s);
            t += 1000.0 / 240.0;
        }
    }
    const REST_STEP: (Option<f32>, f32, f32, f32, f32) = (None, 1.0, 0.0, 0.0, 0.0);
    fn at_rest(r: &Roll, t: f64) { let s = r.step(t); assert_eq!((s.edge, s.out, s.unwind, s.label, s.fade), REST_STEP); assert!(!r.going()); }

    #[test]
    fn one_press_rolls_across_and_comes_to_rest() {
        for back in [false, true] {
            let mut r = roll();
            r.press(back, 1000.0);
            assert!(!r.going(), "nothing till the song is there");
            r.song(1200.0);
            let s = r.step(1200.0);
            assert!(s.split && s.back == back && s.edge == Some(if back { W + 78.0 } else { -78.0 }));
            run(&mut r, 1200.0, 2600.0);
            at_rest(&r, 2600.0);
        }
    }
    #[test]
    fn a_song_by_itself_goes_forwards_also_after_a_back_that_changed_nothing() {
        let mut r = roll();
        r.press(true, 0.0);
        r.song(60_000.0);
        assert!(!r.step(60_000.0).back);
    }
    #[test]
    fn skipped_fast_it_stays_on_the_sleeve_till_you_stop() {
        for back in [false, true] {
            let mut r = roll();
            let mut t = 0.0;
            for i in 0..12 {
                r.press(back, t);
                // (heard of only now and then)
                if i % 3 == 1 { r.song(t + 40.0); }
                run(&mut r, t + 41.0, t + 150.0);
                t += 150.0;
                if i > 3 { let s = r.step(t); assert_eq!((s.edge, s.radius, s.out), (Some(SLEEVE), PARKED, 0.0)); assert!(SLEEVE - s.radius > 2.0, "whole inside the card"); }
            }
            assert!(r.pace(t).abs() > 2.0 * IDLE && r.pace(t).abs() <= MOST);
            // (the last press at t - 150, its song 200 later)
            r.song(t + 50.0);
            run(&mut r, t + 51.0, t + 299.0);
            assert_eq!(r.step(t + 299.0).edge, Some(SLEEVE), "not before REST");
            run(&mut r, t + 299.0, t + 2000.0);
            at_rest(&r, t + 2000.0);
        }
    }
    #[test]
    fn a_slow_player_is_waited_for_a_silent_one_not_for_ever() {
        let mut r = roll();
        r.press(false, 0.0);
        r.press(false, 200.0);
        run(&mut r, 200.0, 1390.0);
        assert_eq!(r.step(1390.0).edge, Some(SLEEVE), "no song yet: it waits");
        run(&mut r, 1390.0, 3000.0);
        at_rest(&r, 3000.0);
    }
    #[test]
    fn turned_round_on_the_way_it_turns_the_other_way() {
        let mut r = roll();
        for i in 0..5 { r.press(false, i as f64 * 120.0); }
        assert!(r.pace(480.0) > 0.0);
        r.press(true, 600.0);
        assert!(r.pace(600.0) < 0.0 && r.step(600.0).back);
        run(&mut r, 600.0, 4000.0);
        at_rest(&r, 4000.0);
    }
    #[test]
    fn a_song_told_late_brings_it_back_from_where_it_is() {
        let mut r = roll();
        r.press(false, 0.0);
        r.press(false, 200.0);
        r.song(250.0);
        run(&mut r, 250.0, 800.0);
        let e = r.step(800.0).edge.unwrap();
        assert!(e > SLEEVE, "leaving");
        r.song(800.0);
        assert!((r.step(800.0).edge.unwrap() - e).abs() < 0.01);
        run(&mut r, 800.0, 3000.0);
        at_rest(&r, 3000.0);
    }
    #[test]
    fn slower_animations_dont_make_you_wait_longer_to_be_heard() {
        let mut r = roll();
        r.speed = 0.5;
        r.press(false, 0.0);
        r.press(false, 100.0);
        r.song(150.0);
        r.tick(551.0);
        assert!(matches!(r.leg, Leg::Leave { .. }));
    }
    #[test]
    fn the_small_record_stays_in_till_the_big_one_is_past() {
        for back in [false, true] {
            let mut r = roll();
            r.press(back, 0.0); r.press(back, 100.0); r.song(120.0);
            let mut t = 120.0;
            while t < 3000.0 {
                r.tick(t);
                let s = r.step(t);
                // (it comes out between 120 and 170)
                if let Some(e) = s.edge { if s.out > 0.0 { assert!(e - s.radius > 165.0 || e + s.radius < 125.0, "{back} {t}: {e} over it"); } }
                t += 4.0;
            }
        }
    }
    #[test]
    fn a_song_told_in_two_goes_rolls_once() {
        assert!(another(("A", "x"), ("B", "x"), true));
        assert!(!another(("B", "x"), ("B", "y"), false), "the artist a moment after");
        assert!(another(("B", "x"), ("B", "y"), true), "the same title by someone else");
        assert!(!another(("A", "x"), ("", ""), true) && !another(("", ""), ("A", "x"), true));
        assert!(!another(("A", "x"), ("A", "x"), true));
    }
    #[test]
    fn each_side_has_its_song() {
        let (new, old) = (vec![1u8; 10 * 4 * 2], vec![2u8; 10 * 4 * 2]);
        for (back, edge, want) in [(false, 3.0, [1, 1, 1, 2, 2, 2, 2, 2, 2, 2]), (true, 3.0, [2, 2, 2, 1, 1, 1, 1, 1, 1, 1]), (false, -78.0, [2; 10]), (false, 418.0, [1; 10])] {
            let mut r = new.clone();
            put_old(&mut r, &old, 10, edge, back);
            for y in 0..2 { for x in 0..10 { assert_eq!(r[(y * 10 + x) * 4], want[x], "{back} {edge}"); } }
        }
    }
}
