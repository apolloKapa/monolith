//! A settings page's rows coming and going under a switch: the new ones unfold, those that go fold
//! away, and what's under them (the other pieces too) glides along. Every row keeps its own state
//! (its switch, its way in) whatever comes in above it.

use crate::prefs::{Ctl, Hit, Row};

/// a row on the page: whose state is its own, and how much of its height it goes from and to
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fold { pub slot: usize, from: f32, to: f32 }

#[derive(Default)]
pub struct Folds {
    rows: Vec<Fold>,
    /// the page they're of: its tab and which time it came in
    of: Option<(&'static str, usize)>,
    at: Option<std::time::Instant>,
    /// how far along, the same for the whole of one picture
    e: f32,
    next: usize,
    /// how many it had as it opened (a slot from there on: it came later)
    first: usize,
    /// rows came or went and no picture was drawn since: its time starts with that one (a change
    /// that took long to work out had its whole way behind it by then)
    wait: bool,
    /// the pieces keep their columns: rows came or went on the page as it's open
    pub keep: bool,
    /// how tall each row was drawn last, by its slot, and as this began: one whose words need
    /// another line now grows into it
    tall: std::collections::HashMap<usize, (f32, f32)>,
    /// how much taller the page has got for each step along, in this picture so far (Lay: a
    /// piece's height is worked out for the next picture with it, not found by drawing twice)
    pub grew: f32,
}

const MS: f32 = 320.0;
/// more than this many at once is a list that came in, not a switch's rows
const MOST: usize = 40;

/// the same row in two lists, whatever its words say now
fn same(a: &Row, b: &Row) -> bool {
    std::ptr::eq(a, b) || (a.key == b.key && a.title == b.title && std::mem::discriminant(&a.ctl) == std::mem::discriminant(&b.ctl) && match (a.ctl, b.ctl) { (Ctl::Custom(x), Ctl::Custom(y)) => x == y, _ => true })
}
/// which rows of `b` are which of `a`, in order (the most there can be)
fn pairs(a: &[&'static Row], b: &[&'static Row]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let head = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| same(x, y)).count();
    let (a1, b1) = (&a[head..n - tail], &b[head..m - tail]);
    let w = b1.len() + 1;
    let mut t = vec![0u16; (a1.len() + 1) * w];
    for i in (0..a1.len()).rev() { for j in (0..b1.len()).rev() {
        t[i * w + j] = if same(a1[i], b1[j]) { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
    } }
    let mut out: Vec<_> = (0..head).map(|i| (i, i)).collect();
    let (mut i, mut j) = (0, 0);
    while i < a1.len() && j < b1.len() {
        if same(a1[i], b1[j]) { out.push((head + i, head + j)); i += 1; j += 1; }
        else if t[(i + 1) * w + j] >= t[i * w + j + 1] { i += 1; } else { j += 1; }
    }
    out.extend((0..tail).map(|k| (n - tail + k, m - tail + k)));
    out
}

impl Folds {
    fn now(&self) -> f32 {
        let (Some(at), sp) = (self.at, crate::draw::anim_speed()) else { return 1.0 };
        if self.wait { return 0.0; }
        if sp <= 0.0 { return 1.0; }
        let x = at.elapsed().as_secs_f32() * 1000.0 * sp / MS;
        if x >= 1.0 { 1.0 } else { crate::draw::curve(crate::draw::STANDARD, x) }
    }
    /// the page's rows are these now; what's to be drawn for them: those that go stay till they've
    /// folded away
    pub fn turn(&mut self, old: &[&'static Row], new: Vec<&'static Row>, of: (&'static str, usize)) -> Vec<&'static Row> {
        if self.of != Some(of) || self.rows.len() != old.len() || crate::draw::anim_speed() <= 0.0 || old.len() * new.len() > 250_000 { self.drop(); return new; }
        let e = self.now();
        let k = |f: &Fold| f.from + (f.to - f.from) * e;
        let mut p = pairs(old, &new);
        // (as many gone as came between two that stayed: the same rows, saying something else)
        p.push((old.len(), new.len()));
        let (mut rows, mut folds) = (Vec::with_capacity(old.len()), Vec::with_capacity(old.len()));
        let (mut i, mut j, mut changed) = (0, 0, 0);
        for (pi, pj) in p {
            let gone: Vec<usize> = (i..pi).collect();
            let there = gone.iter().filter(|g| self.rows[**g].to > 0.5).count();
            if there > 0 && there == pj - j && gone.len() == there {
                for (n, g) in gone.iter().enumerate() { rows.push(new[j + n]); folds.push(self.rows[*g]); }
            } else {
                for g in &gone { let f = self.rows[*g]; if f.to > 0.5 { changed += 1; } rows.push(old[*g]); folds.push(Fold { slot: f.slot, from: k(&f), to: 0.0 }); }
                for n in j..pj { changed += 1; rows.push(new[n]); folds.push(Fold { slot: self.next, from: 0.0, to: 1.0 }); self.next += 1; }
            }
            if pi < old.len() {
                let f = self.rows[pi];
                if f.to < 0.5 { changed += 1; }
                rows.push(new[pj]);
                folds.push(Fold { slot: f.slot, from: k(&f), to: 1.0 });
            }
            (i, j) = (pi + 1, pj + 1);
        }
        if changed > MOST { self.drop(); return new; }
        // (nothing new came or went: on with what was on its way, as it was)
        if changed == 0 {
            for f in folds.iter_mut() { if let Some(was) = self.rows.iter().find(|w| w.slot == f.slot) { *f = *was; } }
        } else { (self.at, self.wait, self.keep) = (Some(std::time::Instant::now()), true, true); for t in self.tall.values_mut() { t.1 = t.0; } }
        self.rows = folds;
        rows
    }
    /// all as they are, nothing on its way
    fn drop(&mut self) { self.rows.clear(); self.tall.clear(); self.of = None; self.at = None; self.keep = false; self.wait = false; }
    /// a picture begins: how far along they are in it. The rows, when some have folded away now
    pub fn begin(&mut self, rows: &[&'static Row], of: (&'static str, usize)) -> Option<Vec<&'static Row>> {
        if self.of != Some(of) || self.rows.len() != rows.len() {
            self.rows = (0..rows.len()).map(|i| Fold { slot: i, from: 1.0, to: 1.0 }).collect();
            (self.of, self.at, self.e, self.next, self.first, self.keep, self.wait) = (Some(of), None, 1.0, rows.len(), rows.len(), false, false);
            self.tall.clear();
            return None;
        }
        if std::mem::take(&mut self.wait) { self.at = Some(std::time::Instant::now()); }
        self.e = self.now();
        if self.at.is_none() || self.e < 1.0 { return None; }
        self.at = None;
        let left: Vec<_> = rows.iter().zip(&self.rows).filter(|(_, f)| f.to > 0.5).map(|(r, _)| *r).collect();
        self.rows.retain(|f| f.to > 0.5);
        for f in &mut self.rows { f.from = 1.0; }
        (left.len() != rows.len()).then_some(left)
    }
    pub fn moving(&self) -> bool { self.at.is_some() }
    pub fn e(&self) -> f32 { self.e }
    /// it wasn't there when the page opened
    pub fn came(&self, i: usize) -> bool { self.slot(i) >= self.first }
    /// how tall a row is now, that's to be `h`
    pub fn tall(&mut self, i: usize, h: f32) -> f32 {
        let (slot, going) = (self.slot(i), self.at.is_some());
        let t = self.tall.entry(slot).or_insert((h, h));
        if !going { *t = (h, h); return h; }
        t.0 = t.1 + (h - t.1) * self.e;
        // (one coming or going itself: its whole run counts what it adds)
        if self.rows.get(i).is_some_and(|f| f.from == f.to) { self.grew += h - t.1; }
        t.0
    }
    /// where a row is once those that go are gone (none: it's one of them)
    pub fn later(&self, i: usize) -> Option<usize> { self.rows.get(i).filter(|f| f.to > 0.5).map(|_| self.rows[..i].iter().filter(|f| f.to > 0.5).count()) }
    pub fn slot(&self, i: usize) -> usize { self.rows.get(i).map_or(i, |f| f.slot) }
    /// how much of its height a row has, and whether it's going
    pub fn k(&self, i: usize) -> (f32, bool) { self.rows.get(i).map_or((1.0, false), |f| ((f.from + (f.to - f.from) * self.e).clamp(0.0, 1.0), f.to < 0.5)) }
    /// how much of its height a row gains from the beginning to the end
    pub fn by(&self, i: usize) -> f32 { self.rows.get(i).map_or(0.0, |f| f.to - f.from) }
    /// the same for a piece, when all its rows come or go together
    pub fn piece(&self, a: usize, b: usize) -> f32 { let k = self.k(a).0; if (a..b).all(|i| self.k(i).0 == k) { k } else { 1.0 } }
}

/// rows next to each other that come or go together, being drawn: at their full height, and then
/// cut where they've got to
pub struct Run { pub k: f32, going: bool, by: f32, y: f32, hits: usize, under: Option<crate::draw::Outside> }
impl Run {
    pub fn new(pm: &tiny_skia::PixmapMut, (k, going): (f32, bool), by: f32, y: f32, hits: usize, s: f32) -> Run {
        Run { k, going, by, y, hits, under: (y * s < pm.height() as f32).then(|| crate::draw::Outside::keep(pm, 0.0, y * s)) }
    }
    pub fn goes_on(&self, k: (f32, bool)) -> bool { self.k == k.0 && self.going == k.1 }
    /// they end at `y` at full height: where they end now
    pub fn end(self, pm: &mut tiny_skia::PixmapMut, y: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, folds: &mut Folds, s: f32) -> f32 {
        // (on whole pixels: what's under them stays sharp on its way)
        let all = (y - self.y).max(0.0);
        folds.grew += all * self.by;
        let y1 = self.y + (all * self.k * s).round() / s;
        if let Some(u) = &self.under { u.back_under(pm, y1 * s); }
        if self.going { hits.truncate(self.hits); return y1; }
        let mut i = 0;
        hits.retain_mut(|h| { i += 1; if i <= self.hits { return true; } h.3 = h.3.min(y1 - h.1); h.3 > 1.0 });
        y1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(t: &'static str) -> &'static Row { crate::prefs::intern_row(Row { page: "General", key: t, def: crate::prefs::Lit::Null, icon: "", title: t, desc: "", ctl: Ctl::Toggle, show: crate::prefs::Show::Always }) }
    fn list(t: &[&'static str]) -> Vec<&'static Row> { t.iter().map(|t| row(t)).collect() }

    #[test]
    fn rows_come_and_go_with_their_own_state() {
        let of = ("general", 1);
        let mut f = Folds::default();
        let a = list(&["a", "b", "c"]);
        assert!(f.begin(&a, of).is_none());
        // (two come under b)
        let b = f.turn(&a, list(&["a", "b", "x", "y", "c"]), of);
        assert_eq!(b.iter().map(|r| r.title).collect::<Vec<_>>(), ["a", "b", "x", "y", "c"]);
        assert_eq!((0..5).map(|i| f.slot(i)).collect::<Vec<_>>(), [0, 1, 3, 4, 2]);
        f.begin(&b, of);
        assert!(f.came(2) && f.came(3) && !f.came(4));
        assert!(f.moving() && f.k(2).0 < 0.5 && f.k(0).0 == 1.0 && f.k(4).0 == 1.0);
        // (the same again half way: it goes on, it doesn't start over)
        std::thread::sleep(std::time::Duration::from_millis(60));
        let at = f.at;
        let b = f.turn(&b, list(&["a", "b", "x", "y", "c"]), of);
        assert!(f.at == at);
        // (off again half way: they stay to fold away from where they were, and then they're gone)
        f.begin(&b, of);
        let half = f.k(2).0;
        let c = f.turn(&b, list(&["a", "b", "c"]), of);
        assert_eq!(c.len(), 5);
        f.begin(&c, of);
        assert!(f.k(2).1 && f.k(2).0 <= half + 0.2 && f.later(4) == Some(2) && f.later(2).is_none());
        f.at = Some(std::time::Instant::now() - std::time::Duration::from_secs(9));
        let left = f.begin(&c, of).expect("they're gone");
        assert_eq!(left.iter().map(|r| r.title).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((0..3).map(|i| f.slot(i)).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(!f.moving() && f.k(1) == (1.0, false));
        // (another page: no folding)
        assert_eq!(f.turn(&left, list(&["q"]), ("bar", 2)).len(), 1);
        assert!(!f.moving());
    }

    /// Styles, the lava lamp switched on and off again: its card and those under it glide, none
    /// jumps, none changes column, and it ends as a page opened that way is.
    /// FOLD_DIR=/tmp/x: the pictures too
    #[test]
    fn the_lava_lamps_card_opens_smoothly() {
        if crate::draw::anim_speed() <= 0.0 { return; }
        let big = std::env::var_os("FOLD_BIG").is_some();
        let (w, h, s) = if big { (1950u32, 1350u32, 1.5f32) } else { (1240, 860, 1.0) };
        let mut p = crate::draw::Painter::new();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut st = crate::prefs::Prefs::new("style");
        if st.v["theme"].is_null() { st.v = serde_json::json!({"theme": {}}); }
        st.v["theme"]["lava"] = serde_json::json!({"on": false});
        st.again();
        if !crate::prefisl::on(&st) { return; }
        let mut draw = |st: &mut crate::prefs::Prefs, name: &str| {
            let t0 = std::time::Instant::now();
            let hits = crate::prefs::paint(&mut p, &mut buf, w, h, s, 1.0, st);
            let took = t0.elapsed().as_secs_f32() * 1000.0;
            if let (Ok(d), false) = (std::env::var("FOLD_DIR"), name.is_empty()) { let _ = tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().save_png(format!("{d}/{name}.png")); }
            if name.len() > 4 { println!("{name} {:.1} ms, drawn {} times", took, st.isl.drawn); }
            (st.isl.boxes.clone(), hits.len(), st.isl.drawn)
        };
        // (down to it, and everything risen)
        let at = st.rows.iter().position(|r| r.key == "theme.lava.on").expect("the lava lamp's row");
        for _ in 0..80 { draw(&mut st, ""); std::thread::sleep(std::time::Duration::from_millis(12)); }
        for _ in 0..60 { if st.in_view.contains(&at) { break; } st.scroll = (st.scroll + 120.0).min(st.max_scroll); for _ in 0..40 { draw(&mut st, ""); std::thread::sleep(std::time::Duration::from_millis(8)); } }
        assert!(st.in_view.contains(&at));
        let (shut, ..) = draw(&mut st, "shut");
        let mut go = |st: &mut crate::prefs::Prefs, on: bool| {
            st.v["theme"]["lava"]["on"] = on.into();
            st.switched();
            let (mut all, mut twice) = (vec![], 0);
            let t0 = std::time::Instant::now();
            while t0.elapsed().as_millis() < 700 { let k = all.len(); let at = t0.elapsed().as_secs_f32() * 1000.0; let d = draw(st, &format!("{}{k:03}", if on { "on" } else { "off" })); all.push((at, d.0)); if d.2 > 1 { twice += 1; } std::thread::sleep(std::time::Duration::from_millis(6)); }
            // (its heights are worked out, not found by drawing it over: that cost most of its pictures)
            assert!(twice <= 3, "{twice} of {} pictures drawn more than once", all.len());
            all
        };
        let open = go(&mut st, true);
        let last = open.last().unwrap().1.clone();
        let close = go(&mut st, false);
        // (its piece: the one that came out taller)
        let g = shut.iter().zip(&last).position(|(a, b)| b[3] > a[3] + 100.0).expect("the card grew");
        for (list, up) in [(&open, true), (&close, false)] {
            let hs: Vec<(f32, f32)> = list.iter().filter_map(|(t, b)| b.get(g).map(|b| (*t, b[3]))).collect();
            let (a, b) = (hs[0].1, hs.last().unwrap().1);
            let total = (b - a).abs();
            assert!(total > 100.0, "{a} {b}");
            assert!(hs.windows(2).all(|q| if up { q[1].1 >= q[0].1 - 0.6 } else { q[1].1 <= q[0].1 + 0.6 }), "only one way: {hs:?}");
            // (no picture has it a long way on for the time since the last)
            for q in hs.windows(2) { let most = total * ((q[1].0 - q[0].0) / MS * crate::draw::anim_speed() * 4.0).min(1.0) + 3.0; assert!((q[1].1 - q[0].1).abs() <= most, "a jump: {q:?} of {total}"); }
            // (what's under it keeps right under it, in its column)
            for (t, b) in list.iter() { if let (Some(x), Some(y)) = (b.get(g), b.iter().skip(g + 1).find(|y| (y[0] - b[g][0]).abs() < 1.0)) { let gap = y[1] - x[1] - x[3]; assert!((gap - 18.0).abs() < 4.0, "{t} ms: {gap} between them"); } }
        }
        let end = &close.last().unwrap().1;
        assert_eq!(end.len(), shut.len());
        for (a, b) in end.iter().zip(&shut) { assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1.0), "{a:?} was {b:?}"); }
    }
}
