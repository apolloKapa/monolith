//! Where the screens are beside each other when one changes its size on the desktop (its scale, mode
//! or turn). Each is kept where it was set to be; at 100 % instead of 150 % a laptop's screen is
//! half as wide again there, and it reached over the one beside it: the pointer was on both, and a
//! screenshot had one laid over the other. At a bigger scale there was a gap the pointer couldn't
//! cross.

/// a screen on the desktop: x, y, width, height
pub type Spot = (i32, i32, i32, i32);

/// a place as it was typed, or as an app asked for it, kept where the sums still work out: one far
/// past any desk put every window on it nowhere
pub fn sane(x: i32, y: i32) -> (i32, i32) {
    (x.clamp(-100_000, 100_000), y.clamp(-100_000, 100_000))
}

fn over(a: Spot, b: Spot) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// a spot seen along an axis: from, how long, and the same across it
fn along(s: Spot, down: bool) -> (i32, i32, i32, i32) {
    if down { (s.1, s.3, s.0, s.2) } else { (s.0, s.2, s.1, s.3) }
}

/// the screens' places once each is as big as `after` says: those standing against the right or the
/// bottom edge of one that changed go on standing against it, and the ones past them go along. Never
/// onto another screen (then they stay). `given`: a place asked for at the same time, kept as it is
pub fn carried(before: &[Spot], after: &[(i32, i32)], given: &[Option<(i32, i32)>]) -> Vec<(i32, i32)> {
    let mut now: Vec<Spot> = before.iter().zip(given).map(|(b, g)| g.map_or(*b, |(x, y)| (x, y, b.2, b.3))).collect();
    let n = now.len();
    for i in 0..n {
        for down in [false, true] {
            let (from, long, across, wide) = along(now[i], down);
            let new = if down { after[i].1 } else { after[i].0 };
            let edge = from + long;
            let meets = |a: (i32, i32), b: (i32, i32)| a.0 < b.0 + b.1 && b.0 < a.0 + a.1;
            let mut go: Vec<usize> = Vec::new();
            loop {
                let next = (0..n).find(|&k| {
                    if k == i || given[k].is_some() || go.contains(&k) { return false; }
                    let (f, l, c, w) = along(now[k], down);
                    if (f - edge).abs() <= 1 && meets((c, w), (across, wide)) { return true; }
                    f >= edge - 1 && go.iter().any(|&m| {
                        let (mf, ml, mc, mw) = along(now[m], down);
                        ((f - (mf + ml)).abs() <= 1 && meets((c, w), (mc, mw))) || (((c - (mc + mw)).abs() <= 1 || (mc - (c + w)).abs() <= 1) && meets((f, l), (mf, ml)))
                    })
                });
                match next { Some(k) => go.push(k), None => break }
            }
            if down { now[i].3 = new } else { now[i].2 = new }
            if new == long || go.is_empty() { continue; }
            let was = now.clone();
            for &k in &go {
                if down { now[k].1 += new - long } else { now[k].0 += new - long }
            }
            if go.iter().any(|&k| (0..n).any(|j| !go.contains(&j) && over(now[k], now[j]))) { now = was; }
        }
    }
    now.into_iter().map(|s| (s.0, s.1)).collect()
}

/// no screen over another, whatever they're set to: from the top left on, one that reaches over
/// those before it goes to the nearest free place against one of them
pub fn apart(spots: &mut [Spot]) {
    let mut order: Vec<usize> = (0..spots.len()).filter(|&i| spots[i].2 > 0 && spots[i].3 > 0).collect();
    order.sort_by_key(|&i| (spots[i].0, spots[i].1));
    let Some(low) = order.iter().map(|&i| (spots[i].0, spots[i].1)).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1))) else { return };
    for n in 1..order.len() {
        let done: Vec<Spot> = order[..n].iter().map(|&i| spots[i]).collect();
        let s = spots[order[n]];
        if !done.iter().any(|d| over(*d, s)) { continue; }
        let (w, h) = (s.2, s.3);
        let best = done
            .iter()
            .flat_map(|d| [(d.0 + d.2, s.1), (d.0 - w, s.1), (s.0, d.1 + d.3), (s.0, d.1 - h), (d.0 + d.2, d.1), (d.0, d.1 + d.3)])
            // (nothing further left or up than the screens were: X11 apps have no places below 0)
            .filter(|p| p.0 >= low.0 && p.1 >= low.1 && !done.iter().any(|d| over(*d, (p.0, p.1, w, h))))
            .min_by_key(|p| (p.0 as i64 - s.0 as i64).pow(2) + (p.1 as i64 - s.1 as i64).pow(2));
        if let Some(p) = best { spots[order[n]] = (p.0, p.1, w, h); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a laptop at 150 % with a screen to its right, put at 100 % and back
    #[test]
    fn the_screen_beside_goes_along() {
        let two = [(0, 0, 1707, 1067), (1707, 0, 1920, 1080)];
        let at = carried(&two, &[(2560, 1600), (1920, 1080)], &[None, None]);
        assert_eq!(at, [(0, 0), (2560, 0)]);
        let back = carried(&[(0, 0, 2560, 1600), (2560, 0, 1920, 1080)], &[(1707, 1067), (1920, 1080)], &[None, None]);
        assert_eq!(back, [(0, 0), (1707, 0)], "and no gap the other way");
        // (one to the left, or above, needn't move)
        assert_eq!(carried(&[(1920, 0, 1707, 1067), (0, 0, 1920, 1080)], &[(2560, 1600), (1920, 1080)], &[None, None]), [(1920, 0), (0, 0)]);
        // (below: down)
        assert_eq!(carried(&[(0, 0, 1707, 1067), (0, 1067, 1920, 1080)], &[(2560, 1600), (1920, 1080)], &[None, None]), [(0, 0), (0, 1600)]);
        // (one put somewhere at the same time stays there)
        assert_eq!(carried(&two, &[(2560, 1600), (1920, 1080)], &[None, Some((3000, 40))]), [(0, 0), (3000, 40)]);
    }

    #[test]
    fn a_place_past_any_desk_is_kept_near() {
        assert_eq!(sane(2560, -1440), (2560, -1440));
        assert_eq!(sane(i32::MAX, i32::MIN), (100_000, -100_000));
    }

    #[test]
    fn a_row_moves_together_and_never_onto_another() {
        let three = [(0, 0, 1707, 1067), (1707, 0, 1920, 1080), (3627, 0, 1920, 1080)];
        let s = (1920, 1080);
        assert_eq!(carried(&three, &[(2560, 1600), s, s], &[None; 3]), [(0, 0), (2560, 0), (4480, 0)]);
        // (one over the second goes with it; one over the first stays)
        let four = [(0, 1080, 1707, 1067), (1707, 1080, 1920, 1080), (1707, 0, 1920, 1080), (-213, 0, 1920, 1080)];
        assert_eq!(carried(&four, &[(2560, 1600), s, s, s], &[None; 4]), [(0, 1080), (2560, 1080), (2560, 0), (-213, 0)]);
        // (a wide one over both keeps the right one where it is)
        let wide = [(0, 1000, 2560, 1000), (2560, 500, 1000, 1000), (0, 0, 2560, 1000)];
        assert_eq!(carried(&wide, &[(1707, 667), (1000, 1000), (2560, 1000)], &[None; 3]), [(0, 1000), (2560, 500), (0, 0)]);
    }

    /// a setup kept while they lay over each other comes up right
    #[test]
    fn screens_set_over_each_other_come_apart() {
        let mut s = [(1707, 0, 1920, 1080), (0, 0, 2560, 1600)];
        apart(&mut s);
        assert_eq!(s, [(2560, 0, 1920, 1080), (0, 0, 2560, 1600)]);
        let mut s = [(0, 0, 2560, 1440), (0, 0, 1920, 1080), (0, 0, 1080, 1920)];
        apart(&mut s);
        for a in 0..3 { for b in 0..a { assert!(!over(s[a], s[b]), "{s:?}"); } }
        assert!(s.iter().all(|p| p.0 >= 0 && p.1 >= 0));
        // (side by side, or with a gap: as they were)
        let ok = [(0, 0, 2560, 1440), (2560, -300, 1080, 1920), (5000, 0, 800, 600)];
        let mut s = ok;
        apart(&mut s);
        assert_eq!(s, ok);
    }

    /// whatever the screens and scales: never over each other in the end
    #[test]
    fn never_over_each_other() {
        let mut seed = 7u32;
        let mut r = |n: u32| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) % n };
        for _ in 0..4000 {
            let n = 2 + r(3) as usize;
            let size = |a: u32, b: u32| [(2560, 1440), (1920, 1080), (1080, 1920), (2560, 1600)].map(|(w, h)| { let k = [1.0, 1.25, 1.5, 2.0][b as usize]; ((w as f64 / k).round() as i32, (h as f64 / k).round() as i32) })[a as usize];
            let mut s: Vec<Spot> = (0..n).map(|_| { let (w, h) = size(r(4), r(4)); (r(4000) as i32, r(2000) as i32, w, h) }).collect();
            apart(&mut s);
            let to: Vec<(i32, i32)> = s.iter().map(|_| size(r(4), r(4))).collect();
            let at = carried(&s, &to, &vec![None; n]);
            let mut s: Vec<Spot> = at.iter().zip(&to).map(|(p, z)| (p.0, p.1, z.0, z.1)).collect();
            apart(&mut s);
            for a in 0..n { for b in 0..a { assert!(!over(s[a], s[b]), "{s:?}"); } }
        }
    }
}
