//! The screens beside one that changed its size on the desktop (its scale, mode or turn) moved along
//! with it, on the desktops that leave them where they are: niri, Hyprland, sway, Umbriel. They stood
//! over each other after a smaller scale (the pointer on both, a screenshot with one laid over the
//! other), or with a gap the pointer couldn't cross. Bedrock does it itself (its places.rs, the same
//! `carried`), mango's is in prefs::mango_screens.

use serde_json::Value;
use std::sync::Mutex;

/// the screens before the first of a run of changes (a slider's), and which change was the last
static BEFORE: Mutex<(u64, Option<Value>)> = Mutex::new((0, None));

/// a screen's row about to be written: once the desktop has settled, the ones beside it follow
pub fn follow(key: &str) {
    let Some((_, what)) = key.strip_prefix("niri:output \"").and_then(|r| r.split_once("\"|")) else { return };
    if !matches!(what, "scale" | "mode" | "transform") { return; }
    if crate::mango::here() || crate::drift::here() || crate::umbriel::bedrock() { return; }
    let mine = {
        let mut b = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
        if b.1.is_none() { b.1 = Some(crate::prefs::outputs()); }
        b.0 += 1;
        b.0
    };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let before = {
            let mut b = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
            if b.0 != mine { return; }
            b.1.take()
        };
        crate::prefs::outputs_forget();
        for (name, (x, y)) in moves(&before.unwrap_or_default(), &crate::prefs::outputs()) {
            crate::prefs::niri_write(&format!("niri:output \"{name}\"|position"), &Value::String(format!("x={x} y={y}")));
        }
    });
}

/// where the screens go that didn't move by themselves, from what the desktop says of them before and now
fn moves(before: &Value, now: &Value) -> Vec<(String, (i32, i32))> {
    let spots = |v: &Value| -> Vec<(String, Spot)> {
        let n = |g: &Value, k: &str| g[k].as_f64().map(|x| x.round() as i32);
        v.as_object().into_iter().flatten().filter(|(_, o)| o["mirror_of"].as_str().is_none_or(str::is_empty))
            .filter_map(|(name, o)| { let g = &o["logical"]; Some((name.clone(), (n(g, "x")?, n(g, "y")?, n(g, "width")?, n(g, "height")?))) }).collect()
    };
    let (was, is) = (spots(before), spots(now));
    let both: Vec<(&String, Spot, Spot)> = was.iter().filter_map(|(n, a)| is.iter().find(|x| x.0 == *n).map(|x| (n, *a, x.1))).collect();
    // (one the desktop placed again itself is where it wants it)
    let given: Vec<Option<(i32, i32)>> = both.iter().map(|(_, a, b)| ((a.0, a.1) != (b.0, b.1)).then_some((b.0, b.1))).collect();
    let at = carried(&both.iter().map(|b| b.1).collect::<Vec<_>>(), &both.iter().map(|b| (b.2.2, b.2.3)).collect::<Vec<_>>(), &given);
    both.iter().zip(at).filter(|((_, _, b), p)| (b.0, b.1) != *p).map(|((n, _, _), p)| ((*n).clone(), p)).collect()
}

/// a screen on the desktop: x, y, width, height
pub type Spot = (i32, i32, i32, i32);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_beside_goes_along() {
        let out = |x: i32, w: i32, h: i32| serde_json::json!({ "logical": { "x": x, "y": 0, "width": w, "height": h, "scale": 1.0 } });
        let before = serde_json::json!({ "eDP-1": out(0, 1707, 1067), "HDMI-A-1": out(1707, 1920, 1080), "DP-3": { "logical": null } });
        assert_eq!(moves(&before, &serde_json::json!({ "eDP-1": out(0, 2560, 1600), "HDMI-A-1": out(1707, 1920, 1080) })), [("HDMI-A-1".to_string(), (2560, 0))]);
        // (the desktop did it itself, or nothing changed: nothing to do)
        assert!(moves(&before, &serde_json::json!({ "eDP-1": out(0, 2560, 1600), "HDMI-A-1": out(2560, 1920, 1080) })).is_empty());
        assert!(moves(&before, &before).is_empty());
        // (a bigger scale: no gap)
        let wide = serde_json::json!({ "eDP-1": out(0, 2560, 1600), "HDMI-A-1": out(2560, 1920, 1080) });
        assert_eq!(moves(&wide, &serde_json::json!({ "eDP-1": out(0, 1280, 800), "HDMI-A-1": out(2560, 1920, 1080) })), [("HDMI-A-1".to_string(), (1280, 0))]);
    }
}
