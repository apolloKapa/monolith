//! A shared layout on another person's screens: another size, shape, scale or number. The file says
//! how big the author's screens were (logical pixels, the main one first) and which of them each
//! widget is on by number; here they're made this PC's: as big in proportion, where they were
//! (in a corner, along an edge, in the middle), the ones that belong together kept together.
use serde_json::{json, Value};

/// a screen: its connector, its logical size (0: not known)
pub type Screen = (String, u32, u32);

/// the screens to place things on where there's no window manager to ask (a preview being drawn,
/// see settings::rehearsing): set once, before a theme goes on
pub static PRETEND: std::sync::OnceLock<Vec<Screen>> = std::sync::OnceLock::new();

/// this PC's screens, the main one first, then left to right
pub fn screens_here() -> Vec<Screen> {
    if let Some(l) = PRETEND.get() { return l.clone(); }
    let v = crate::prefs::outputs();
    let main = crate::prefs::main_screen();
    let mut l: Vec<(bool, i64, Screen)> = v.as_object().into_iter().flatten().filter(|(_, o)| !o["logical"].is_null()).filter_map(|(n, o)| {
        let g = &o["logical"];
        let size = |k: &str| g[k].as_f64().filter(|x| *x > 0.0).map(|x| x.round() as u32);
        Some((main.as_deref() != Some(n.as_str()), g["x"].as_f64().unwrap_or(0.0) as i64, (n.clone(), size("width")?, size("height")?)))
    }).collect();
    l.sort();
    l.into_iter().map(|x| x.2).collect()
}

/// the screens a profile was made on: as it says, else those its widgets name (the one with the
/// most first), their size as the widgets' own note of it
pub fn screens_of(entry: &Value) -> Vec<Screen> {
    if let Some(l) = entry["screens"].as_array().filter(|l| !l.is_empty()) {
        return l.iter().take(8).filter_map(|s| Some((s["name"].as_str()?.to_string(), s["w"].as_u64().unwrap_or(0) as u32, s["h"].as_u64().unwrap_or(0) as u32))).collect();
    }
    let mut l: Vec<(String, usize)> = Vec::new();
    for r in entry["data"]["widgets"]["items"].as_array().into_iter().flatten() {
        let n = r["screen"].as_str().unwrap_or("");
        if n.is_empty() { continue; }
        match l.iter_mut().find(|x| x.0 == n) { Some(x) => x.1 += 1, None => l.push((n.to_string(), 1)) }
    }
    l.sort_by_key(|x| std::cmp::Reverse(x.1));
    l.into_iter().take(8).map(|x| (x.0, 0, 0)).collect()
}

/// the screens' names out of a profile's settings, their numbers in (`on`; none: the main one)
pub fn number_screens(data: &mut Value, screens: &[Screen]) {
    let each = data["lock"]["perScreen"] == true;
    for (group, list, by_screen) in [("widgets", "items", true), ("lock", "items", each), ("bar", "minis", true)] {
        for r in data[group][list].as_array_mut().into_iter().flatten() {
            let Some(o) = r.as_object_mut() else { continue };
            let name = o.remove("screen").and_then(|s| s.as_str().map(String::from)).unwrap_or_default();
            o.remove("on");
            if !by_screen || name.is_empty() || screens.len() < 2 { continue; }
            // (one that isn't here now shows on the first: that's where it is)
            if let Some(i) = screens.iter().position(|s| s.0 == name) { if i > 0 || list == "minis" { o.insert("on".into(), json!(i)); } }
        }
    }
}

/// where each widget goes whose screen isn't here (someone else's settings, another port, a screen
/// turned off): [(its name, the one of this PC's that stands in for it)]. The one with the most on it
/// first: on the main screen, unless widgets of its own are there already; the next on the next
/// screen without any; and on the main one when every screen has its own. `used`: every item's
/// screen; `here`: this PC's, the main one first
pub fn stand_ins(used: &[&str], here: &[&str]) -> Vec<(String, String)> {
    let mut gone: Vec<(&str, usize)> = Vec::new();
    for n in used.iter().filter(|n| !n.is_empty() && !here.contains(n)) {
        match gone.iter_mut().find(|g| g.0 == *n) { Some(g) => g.1 += 1, None => gone.push((n, 1)) }
    }
    gone.sort_by_key(|g| std::cmp::Reverse(g.1));
    let mut free = here.iter().filter(|h| !used.contains(h));
    let main = here.first().copied().unwrap_or("");
    gone.into_iter().map(|g| (g.0.to_string(), free.next().copied().unwrap_or(main).to_string())).collect()
}

/// someone else's settings, or yours from another PC, whole (a backup, a profile file): what's on
/// screens this PC doesn't have is put on the ones it has. `mine`: a profile saved here, left as it is
/// while any of its screens is on (one turned off comes back, and its widgets with it)
pub fn settle(data: &mut Value, was: &[Screen], here: &[Screen], mine: bool) -> bool {
    if here.is_empty() { return false; }
    let mut names: Vec<String> = Vec::new();
    for (g, l) in [("widgets", "items"), ("lock", "items"), ("bar", "minis")] {
        names.extend(data[g][l].as_array().into_iter().flatten().filter_map(|r| r["screen"].as_str()).filter(|s| !s.is_empty()).map(String::from));
    }
    let on = |n: &String| here.iter().any(|h| &h.0 == n);
    if names.is_empty() || mine && names.iter().any(on) { return false; }
    // (someone else's: also when the names are the same but the main screen isn't)
    if names.iter().all(on) && was.first().is_none_or(|w| w.0 == here[0].0) { return false; }
    let was: Vec<Screen> = if was.is_empty() { screens_of(&json!({ "data": data })) } else { was.to_vec() };
    // (the same names for other places: by number, the main one on the main one)
    let sizes: Vec<(u32, u32)> = was.iter().map(|s| (s.1, s.2)).collect();
    let at = data["lock"]["passwordAt"].as_object().cloned();
    number_screens(data, &was);
    if let Some(l) = data["widgets"]["items"].as_array().filter(|l| !l.is_empty()).cloned() {
        let mut l = place(&l, &sizes, here);
        // (each keeps a name of its own)
        for (n, r) in l.iter_mut().enumerate() { if r["id"].as_str().is_none_or(str::is_empty) { r["id"] = json!(format!("w-{n}")); } }
        data["widgets"]["items"] = Value::Array(l);
    }
    if let Some(l) = data["lock"]["items"].as_array().filter(|l| !l.is_empty()).cloned() {
        let boxes: Option<Vec<Value>> = at.map(|m| m.iter().filter_map(|(k, v)| {
            let i = was.iter().position(|s| s.0.replace('.', "_") == *k)?;
            Some(json!({ "x": v["x"], "y": v["y"], "on": i }))
        }).collect()).filter(|l: &Vec<Value>| !l.is_empty());
        let (l, each, box_at) = place_lock(&l, boxes.as_ref(), &sizes, here);
        data["lock"]["items"] = Value::Array(l);
        data["lock"]["perScreen"] = json!(each);
        if let Some(o) = data["lock"].as_object_mut() { o.remove("passwordScreen"); }
        if !box_at.is_null() { data["lock"][if each { "passwordAt" } else { "password" }] = box_at; }
    }
    if let Some(l) = data["bar"]["minis"].as_array().filter(|l| !l.is_empty()).cloned() { data["bar"]["minis"] = Value::Array(place_minis(&l, here).0); }
    true
}

type Box4 = [f32; 4];
fn apart(a: &Box4, b: &Box4) -> bool { a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1] }
fn round_all(l: &[Box4]) -> Box4 {
    let (x, y) = (l.iter().map(|r| r[0]).fold(f32::MAX, f32::min), l.iter().map(|r| r[1]).fold(f32::MAX, f32::min));
    [x, y, l.iter().map(|r| r[0] + r[2]).fold(0.0, f32::max) - x, l.iter().map(|r| r[1] + r[3]).fold(0.0, f32::max) - y]
}

/// where a stretch `len` long at `at` of `from` goes on `to`, `k` as big: near an edge as near
/// to it, in the middle in the middle, between them in between
fn along(at: f32, len: f32, from: f32, to: f32, k: f32) -> f32 {
    let (before, after) = (at.max(0.0), (from - at - len).max(0.0));
    let room = (to - len * k).max(0.0);
    if (before - after).abs() < from * 0.02 { return room / 2.0; }
    if before < after && before < from * 0.15 { return (before * k).min(room); }
    if after < before && after < from * 0.15 { return (room - after * k).max(0.0); }
    room * before / (before + after)
}

/// a layout's widgets on these screens. `was`: the author's sizes, the main screen first
pub fn place(rows: &[Value], was: &[(u32, u32)], here: &[Screen]) -> Vec<Value> {
    use crate::wspec;
    let mut out: Vec<Value> = rows.to_vec();
    let on = |r: &Value| r["on"].as_u64().unwrap_or(0) as usize;
    let first = here.first().cloned().unwrap_or_default();
    let done = |r: &mut Value, name: &str| { if let Some(o) = r.as_object_mut() { o.remove("on"); if name.is_empty() { o.remove("screen"); } else { o.insert("screen".into(), name.into()); } } };
    let mut taken: Vec<(usize, Box4)> = Vec::new();
    let mut screens: Vec<usize> = rows.iter().map(on).collect();
    screens.sort(); screens.dedup();
    for s in screens {
        let mine = if s < here.len() { s } else { 0 };
        let (name, mw, mh) = here.get(mine).cloned().unwrap_or(first.clone());
        let ids: Vec<usize> = (0..rows.len()).filter(|i| on(&rows[*i]) == s).collect();
        let Some((aw, ah)) = was.get(s).copied().filter(|x| x.0 > 0 && x.1 > 0 && mw > 0 && mh > 0).map(|x| (x.0 as f32, x.1 as f32)) else {
            // (a theme that doesn't say: at their part of the screen, as big as they were made)
            for i in ids { done(&mut out[i], &name); }
            continue;
        };
        let (mw, mh) = (mw as f32, mh as f32);
        let k = (mw / aw).min(mh / ah);
        // each one's box as the author saw it
        let base = was[0].1 as f32;
        let seen = |r: &Value| -> (f32, f32) {
            let dh = r["dh"].as_f64().filter(|d| *d > 0.0).map_or(base, |d| d as f32);
            let z = (ah / dh).min(1.0);
            let (w, h) = wspec::size(r);
            (w * z, h * z)
        };
        let boxes: Vec<Box4> = ids.iter().map(|i| {
            let r = &rows[*i];
            let (w, h) = seen(r);
            let (bw, bh) = { let l = crate::wshape::Pose::of(&r["opts"]).lay(w, h); (l.bw, l.bh) };
            [(r["x"].as_f64().unwrap_or(0.0) as f32 * aw).clamp(0.0, (aw - bw).max(0.0)), (r["y"].as_f64().unwrap_or(0.0) as f32 * ah).clamp(0.0, (ah - bh).max(0.0)), bw, bh]
        }).collect();
        // the ones that touch, or nearly: one group, moved and sized as one
        let near = ah * 0.045;
        let mut group: Vec<usize> = (0..ids.len()).collect();
        for a in 0..ids.len() { for b in 0..a {
            let g = [boxes[a][0] - near, boxes[a][1] - near, boxes[a][2] + 2.0 * near, boxes[a][3] + 2.0 * near];
            if !apart(&g, &boxes[b]) { let (x, y) = (group[a], group[b]); for q in group.iter_mut() { if *q == x { *q = y; } } }
        } }
        let mut names = group.clone();
        names.sort(); names.dedup();
        for g in names {
            let own: Vec<usize> = (0..ids.len()).filter(|i| group[*i] == g).collect();
            let all = round_all(&own.iter().map(|i| boxes[*i]).collect::<Vec<_>>());
            let mut z = k;
            let (mut x, mut y) = (along(all[0], all[2], aw, mw, z), along(all[1], all[3], ah, mh, z));
            // (from a screen this PC doesn't have: next to what's on the main one, not over it)
            if s >= here.len() {
                let free = |x: f32, y: f32, z: f32| taken.iter().filter(|t| t.0 == mine).all(|t| apart(&t.1, &[x, y, all[2] * z, all[3] * z]));
                'found: for part in [1.0, 0.8, 0.6] {
                    let zz = k * part;
                    let (rw, rh) = ((mw - all[2] * zz).max(0.0), (mh - all[3] * zz).max(0.0));
                    let mut spots: Vec<(f32, f32)> = (0..=16).flat_map(|i| (0..=10).map(move |j| (i as f32 / 16.0, j as f32 / 10.0))).map(|(a, b)| (0.02 * mw + a * (rw - 0.04 * mw).max(0.0), 0.06 * mh + b * (rh - 0.12 * mh).max(0.0))).collect();
                    spots.sort_by(|p, q| ((p.0 - x).hypot(p.1 - y)).total_cmp(&(q.0 - x).hypot(q.1 - y)));
                    if let Some(p) = spots.into_iter().find(|p| free(p.0, p.1, zz)) { (x, y, z) = (p.0, p.1, zz); break 'found; }
                }
            }
            taken.push((mine, [x, y, all[2] * z, all[3] * z]));
            for i in own {
                let r = &mut out[ids[i]];
                let (w, h) = seen(&rows[ids[i]]);
                let (t, f) = (r["type"].as_str().unwrap_or("").to_string(), r["face"].as_str().unwrap_or("").to_string());
                let (nw, nh) = wspec::clamp(&t, &f, w * z, h * z);
                let (bw, bh) = { let l = crate::wshape::Pose::of(&r["opts"]).lay(nw, nh); (l.bw, l.bh) };
                // (about its own middle: one kept bigger by its look's limits doesn't slide)
                let (cx, cy) = (x + (boxes[i][0] - all[0] + boxes[i][2] / 2.0) * z, y + (boxes[i][1] - all[1] + boxes[i][3] / 2.0) * z);
                let at = |c: f32, b: f32, m: f32| (((c - b / 2.0).clamp(0.0, (m - b).max(0.0)) / m) as f64 * 1e5).round() / 1e5;
                r["x"] = json!(at(cx, bw, mw)); r["y"] = json!(at(cy, bh, mh));
                r["w"] = json!(nw as u32); r["h"] = json!(nh as u32); r["dh"] = json!(mh as u32);
                done(r, &name);
            }
        }
    }
    out
}

/// the lock screen's: its widgets and the password boxes. One for all screens: as the desktop's
/// main screen. Each screen its own: those of the author's screens this PC has, the first one's on
/// any more there are. (widgets, each screen its own, where the boxes are by screen)
pub fn place_lock(rows: &[Value], boxes: Option<&Vec<Value>>, was: &[(u32, u32)], here: &[Screen]) -> (Vec<Value>, bool, Value) {
    let on = |r: &Value| r["on"].as_u64().unwrap_or(0) as usize;
    let each = boxes.is_some() || rows.iter().any(|r| on(r) > 0);
    let bare = |mut r: Value| { if let Some(o) = r.as_object_mut() { o.remove("on"); } r };
    if !each || here.len() < 2 {
        let l: Vec<Value> = rows.iter().filter(|r| on(r) == 0).cloned().map(bare).collect();
        let mut l = place(&l, was, &here[..here.len().min(1)]);
        for r in &mut l { if let Some(o) = r.as_object_mut() { o.remove("screen"); } }
        return (l, false, boxes.and_then(|b| b.iter().find(|b| on(b) == 0)).map_or(Value::Null, |b| json!({ "x": b["x"], "y": b["y"] })));
    }
    let many = was.len().max(rows.iter().map(on).max().unwrap_or(0) + 1);
    let (mut out, mut at) = (Vec::new(), json!({}));
    for (i, s) in here.iter().enumerate() {
        let from = if i < many { i } else { 0 };
        let l: Vec<Value> = rows.iter().filter(|r| on(r) == from).cloned().map(bare).collect();
        let size: Vec<(u32, u32)> = was.get(from).copied().into_iter().collect();
        for (n, mut r) in place(&l, &size, std::slice::from_ref(s)).into_iter().enumerate() { r["id"] = json!(format!("community-{i}-{n}")); out.push(r); }
        if let Some(b) = boxes.into_iter().flatten().find(|b| on(b) == from) { at[s.0.replace('.', "_")] = json!({ "x": b["x"], "y": b["y"] }); }
    }
    (out, true, at)
}

/// the mini bars on these screens: (them, how many had no place left)
pub fn place_minis(rows: &[Value], here: &[Screen]) -> (Vec<Value>, usize) {
    const SPOTS: [&str; 8] = ["top-right", "top-left", "bottom-right", "bottom-left", "top", "bottom", "right", "left"];
    let (mut out, mut left): (Vec<Value>, usize) = (Vec::new(), 0);
    for r in rows {
        let mut m = r.clone();
        let Some(o) = m.as_object_mut() else { continue };
        let n = o.remove("on").and_then(|x| x.as_u64()).map(|x| x as usize);
        if let Some(n) = n {
            if here.len() > 1 { o.insert("screen".into(), here[if n < here.len() { n } else { 0 }].0.clone().into()); }
            // (from a screen that isn't here: a corner still free, or nowhere)
            if n > 0 && n >= here.len() {
                let mut used: Vec<String> = out.iter().filter_map(|x: &Value| x["place"].as_str().map(String::from)).collect();
                used.extend(rows.iter().filter(|x| x["on"].as_u64().unwrap_or(0) == 0).filter_map(|x| x["place"].as_str().map(String::from)));
                let want = m["place"].as_str().unwrap_or("top-right").to_string();
                let Some(p) = std::iter::once(want.as_str()).chain(SPOTS).find(|p| !used.iter().any(|u| u == p)) else { left += 1; continue };
                m["place"] = p.into();
            }
        }
        out.push(m);
    }
    (out, left)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(r: &Value, w: f32, h: f32) -> Box4 { let g = crate::widedit::geo(r, w, h); [g.x, g.y, g.bw, g.bh] }
    fn scr(n: &str, w: u32, h: u32) -> Screen { (n.into(), w, h) }
    fn four() -> Vec<Value> {
        vec![json!({ "type": "clock", "face": "digital", "x": 0.03, "y": 0.05, "w": 400, "h": 160, "dh": 1440 }), json!({ "type": "date", "face": "full", "x": 0.03, "y": 0.17, "w": 300, "h": 90, "dh": 1440 }),
            json!({ "type": "media", "face": "full", "x": (2560.0 - 440.0) / 2560.0, "y": (1440.0 - 190.0) / 1440.0, "w": 400, "h": 140, "dh": 1440 }), json!({ "type": "clock", "face": "analog", "x": 1170.0 / 2560.0, "y": 610.0 / 1440.0, "w": 220, "h": 220, "dh": 1440 })]
    }

    #[test]
    fn the_same_shape_is_the_same_picture() {
        for (w, h) in [(1920u32, 1080u32), (3840, 2160), (1280, 720)] {
            let k = w as f32 / 2560.0;
            for (a, b) in four().iter().zip(place(&four(), &[(2560, 1440)], &[scr("X", w, h)])) {
                let (p, q) = (at(a, 2560.0, 1440.0), at(&b, w as f32, h as f32));
                assert!(p.iter().zip(q).all(|(p, q)| (p * k - q).abs() < 4.0), "{w}: {p:?} {q:?}");
                assert_eq!(b["screen"], "X");
            }
        }
    }

    #[test]
    fn another_shape_keeps_corners_middles_and_neighbours() {
        for (w, h) in [(1080u32, 1920u32), (3440, 1440), (1600, 1200), (1366, 768)] {
            let l = place(&four(), &[(2560, 1440)], &[scr("X", w, h)]);
            let (mw, mh) = (w as f32, h as f32);
            let k = (mw / 2560.0).min(mh / 1440.0);
            let b: Vec<Box4> = l.iter().map(|r| at(r, mw, mh)).collect();
            assert!((b[0][0] - 0.03 * 2560.0 * k).abs() < 4.0, "{b:?}");
            // (clock and date: still one under the other, on one line at the left)
            assert!((b[0][0] - b[1][0]).abs() < 4.0 && b[1][1] >= b[0][1] + b[0][3] - 4.0, "{b:?}");
            assert!((mw - b[2][0] - b[2][2] - 40.0 * k).abs() < 14.0 && (mh - b[2][1] - b[2][3] - 50.0 * k).abs() < 14.0, "{b:?}");
            assert!((b[3][0] + b[3][2] / 2.0 - mw / 2.0).abs() < 4.0 && (b[3][1] + b[3][3] / 2.0 - mh / 2.0).abs() < 4.0, "{b:?}");
            for a in 0..4 { for c in 0..a { assert!(apart(&b[a], &b[c]), "{w}: {a} over {c}: {b:?}"); } }
        }
    }

    #[test]
    fn two_screens_on_one_and_on_three() {
        let mut l = four();
        l.push(json!({ "type": "weather", "face": "full", "x": 0.03, "y": 0.05, "w": 400, "h": 170, "dh": 1440, "on": 1 }));
        let was = [(2560, 1440), (1920, 1080)];
        let one = place(&l, &was, &[scr("A", 1920, 1080)]);
        assert!(one.iter().all(|r| r["screen"] == "A" && r.get("on").is_none()));
        let b: Vec<Box4> = one.iter().map(|r| at(r, 1920.0, 1080.0)).collect();
        for i in 0..4 { assert!(apart(&b[4], &b[i]), "{b:?}"); }
        let three = place(&l, &was, &[scr("A", 1920, 1080), scr("B", 2560, 1440), scr("C", 800, 600)]);
        assert_eq!(three[4]["screen"], "B");
        assert_eq!(three.iter().filter(|r| r["screen"] == "A").count(), 4);
    }

    #[test]
    fn old_themes_go_where_they_said() {
        let l = place(&[json!({ "type": "clock", "face": "digital", "x": 0.3, "y": 0.2, "w": 300, "h": 100, "dh": 1080 })], &[], &[scr("A", 2560, 1440)]);
        assert_eq!(l, vec![json!({ "type": "clock", "face": "digital", "x": 0.3, "y": 0.2, "w": 300, "h": 100, "dh": 1080, "screen": "A" })]);
    }

    /// a friend's settings: their screens have other names than yours. All of it went on whichever
    /// screen the desktop named first
    #[test]
    fn widgets_of_screens_that_arent_here() {
        let l = |u: &[&str], h: &[&str]| stand_ins(u, h).into_iter().map(|x| format!("{}>{}", x.0, x.1)).collect::<Vec<_>>().join(" ");
        assert_eq!(l(&["DP-3", "HDMI-A-1", "DP-3"], &["DP-2", "DP-1"]), "DP-3>DP-2 HDMI-A-1>DP-1");
        assert_eq!(l(&["DP-3", "DP-3"], &["eDP-1"]), "DP-3>eDP-1");
        // (a screen of yours turned off: the main one has its own, so beside them)
        assert_eq!(l(&["DP-1", "HDMI-A-1", ""], &["DP-1"]), "HDMI-A-1>DP-1");
        assert_eq!(l(&["DP-1"], &["DP-1", "DP-2"]), "");
        let mut d = json!({ "widgets": { "items": [{ "id": "a", "type": "clock", "face": "digital", "x": 0.1, "y": 0.1, "w": 300, "h": 100, "dh": 1080, "screen": "DP-3" }, { "id": "b", "type": "date", "face": "full", "x": 0.1, "y": 0.1, "w": 300, "h": 90, "dh": 1080, "screen": "HDMI-A-1" }] } });
        let here = [scr("DP-2", 2560, 1440), scr("DP-1", 1920, 1080)];
        // (made on a PC whose main screen was HDMI-A-1)
        assert!(settle(&mut d, &[scr("HDMI-A-1", 1920, 1080), scr("DP-3", 1920, 1080)], &here, false));
        assert_eq!((&d["widgets"]["items"][0]["screen"], &d["widgets"]["items"][1]["screen"]), (&json!("DP-1"), &json!("DP-2")));
        assert_eq!(d["widgets"]["items"][0]["id"], "a");
        assert!(!settle(&mut d, &[], &here, false));
        // (a profile of yours with its second screen off: as it is)
        assert!(!settle(&mut d, &[], &here[..1], true));
    }

    #[test]
    fn names_of_screens_never_leave() {
        let mut d = json!({ "widgets": { "items": [{ "type": "clock", "screen": "DP-1" }, { "type": "date", "screen": "HDMI-A-1" }, { "type": "date", "screen": "gone" }] },
            "lock": { "items": [{ "type": "clock", "screen": "HDMI-A-1" }] }, "bar": { "minis": [{ "place": "top", "screen": "HDMI-A-1" }] } });
        number_screens(&mut d, &[scr("DP-1", 1, 1), scr("HDMI-A-1", 1, 1)]);
        assert_eq!(d, json!({ "widgets": { "items": [{ "type": "clock" }, { "type": "date", "on": 1 }, { "type": "date" }] }, "lock": { "items": [{ "type": "clock" }] }, "bar": { "minis": [{ "place": "top", "on": 1 }] } }));
    }

    #[test]
    fn a_lock_screen_for_each() {
        let rows = [json!({ "type": "clock", "face": "digital", "x": 0.1, "y": 0.1 }), json!({ "type": "date", "face": "full", "x": 0.1, "y": 0.1, "on": 1 })];
        let at = vec![json!({ "x": 0.5, "y": 0.8, "on": 0 }), json!({ "x": 0.2, "y": 0.8, "on": 1 })];
        let was = [(1920, 1080), (1920, 1080)];
        let (l, each, p) = place_lock(&rows, Some(&at), &was, &[scr("A", 1920, 1080)]);
        assert_eq!((l.len(), each, p), (1, false, json!({ "x": 0.5, "y": 0.8 })));
        let (l, each, p) = place_lock(&rows, Some(&at), &was, &[scr("A", 1920, 1080), scr("B.1", 1920, 1080), scr("C", 1920, 1080)]);
        assert!(each && l.len() == 3 && l[2]["type"] == "clock" && l[2]["screen"] == "C");
        assert_eq!(p, json!({ "A": { "x": 0.5, "y": 0.8 }, "B_1": { "x": 0.2, "y": 0.8 }, "C": { "x": 0.5, "y": 0.8 } }));
    }
}
