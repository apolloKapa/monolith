//! Settings for what the native shell does: locking when idle (and the screens off, sleeping),
//! Do not disturb, the wallpaper, and the way back to the Quickshell shell. Written to the same
//! settings the Quickshell shell reads (idle.*, notifications.dnd), so both agree.

use tiny_skia::PixmapMut;

use crate::draw::Painter;

pub const W: u32 = 620;
pub const H: u32 = 600;
const PAD: f32 = 26.0;

fn file() -> std::path::PathBuf { std::path::PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

#[derive(Clone, Debug, PartialEq)]
pub struct Vals { pub idle: bool, pub lock_min: u64, pub off_min: u64, pub sleep_min: u64, pub dnd: bool }

/// one setting taken out (back to its default), as the shell's Store.unset
pub fn unset(path: &str) -> bool {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _held = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = file();
    let Ok(t) = std::fs::read_to_string(&f) else { return false };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&t) else { return false };
    let parts: Vec<&str> = path.split('.').collect();
    let mut at = &mut v;
    for p in &parts[..parts.len() - 1] { match at.get_mut(*p) { Some(x) => at = x, None => return true } }
    let Some(o) = at.as_object_mut() else { return true };
    if o.remove(parts[parts.len() - 1]).is_none() { return true; }
    let tmp = f.with_extension(format!("json.native-{}", std::process::id()));
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    std::fs::write(&tmp, text + "\n").is_ok() && std::fs::rename(&tmp, &f).is_ok()
}

/// one setting as JSON (`monolith-bar get idle.lockAfter`), null when it isn't set
pub fn get(path: &str) -> serde_json::Value {
    let v: serde_json::Value = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    path.split('.').fold(&v, |at, k| &at[k]).clone()
}

pub fn read() -> Vals {
    let v: serde_json::Value = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let i = &v["idle"];
    let min = |k: &str, d: u64| i[k].as_u64().unwrap_or(d) / 60;
    Vals { idle: i["enabled"].as_bool() == Some(true), lock_min: min("lockAfter", 300).max(1), off_min: min("screenOffAfter", 450), sleep_min: min("suspendAfter", 0), dnd: v["notifications"]["dnd"].as_bool() == Some(true) }
}

/// one setting written (its place, "idle.lockAfter"), everything else as it was
pub fn write(path: &str, value: serde_json::Value) -> bool {
    // (one at a time here: the update check writes from a thread of its own)
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _held = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = file();
    // (a file that's there but can't be read as settings is left alone, not replaced by one key)
    let mut v: serde_json::Value = match std::fs::read_to_string(&f) {
        Ok(t) => match serde_json::from_str::<serde_json::Value>(&t) { Ok(x) if x.is_object() => x, _ => return false },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return false,
    };
    if let Some(dir) = f.parent() { let _ = std::fs::create_dir_all(dir); }
    let parts: Vec<&str> = path.split('.').collect();
    let mut at = &mut v;
    for p in &parts[..parts.len() - 1] {
        if !at[*p].is_object() { at[*p] = serde_json::json!({}); }
        at = &mut at[*p];
    }
    at[parts[parts.len() - 1]] = value;
    let tmp = f.with_extension(format!("json.native-{}", std::process::id()));
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    std::fs::write(&tmp, text + "\n").is_ok() && std::fs::rename(&tmp, &f).is_ok()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Idle, LockLess, LockMore, OffLess, OffMore, SleepLess, SleepMore, Dnd, Wallpaper, Quickshell, Close }

/// what a click does to the values (the rest are actions the shell takes)
pub fn apply(v: &mut Vals, hit: Hit) -> Option<(&'static str, serde_json::Value)> {
    let step = |m: u64| if m >= 30 { 10 } else if m >= 10 { 5 } else { 1 };
    match hit {
        Hit::Idle => { v.idle = !v.idle; Some(("idle.enabled", v.idle.into())) }
        Hit::LockLess => { v.lock_min = v.lock_min.saturating_sub(step(v.lock_min.saturating_sub(1))).max(1); Some(("idle.lockAfter", (v.lock_min * 60).into())) }
        Hit::LockMore => { v.lock_min = (v.lock_min + step(v.lock_min)).min(240); Some(("idle.lockAfter", (v.lock_min * 60).into())) }
        Hit::OffLess => { v.off_min = v.off_min.saturating_sub(step(v.off_min.saturating_sub(1))); Some(("idle.screenOffAfter", (v.off_min * 60).into())) }
        Hit::OffMore => { v.off_min = (v.off_min + step(v.off_min)).min(240); Some(("idle.screenOffAfter", (v.off_min * 60).into())) }
        Hit::SleepLess => { v.sleep_min = v.sleep_min.saturating_sub(step(v.sleep_min.saturating_sub(1))); Some(("idle.suspendAfter", (v.sleep_min * 60).into())) }
        Hit::SleepMore => { v.sleep_min = (v.sleep_min + step(v.sleep_min)).min(480); Some(("idle.suspendAfter", (v.sleep_min * 60).into())) }
        Hit::Dnd => { v.dnd = !v.dnd; Some(("notifications.dnd", v.dnd.into())) }
        _ => None,
    }
}

pub struct View<'a> { pub vals: &'a Vals, pub hover: Option<Hit>, pub memory_mb: f32 }

fn minutes(m: u64, zero: &str) -> String { if m == 0 { zero.into() } else if m >= 60 && m % 60 == 0 { format!("{} h", m / 60) } else { format!("{m} min") } }

/// the page at `progress` (fading in); returns where its controls are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let (text, dim, accent, soft, softer) = (p.colors.text, p.colors.dim, p.colors.accent, p.colors.soft, p.colors.softer);
    let (faint, ink) = (p.colors.faint, p.colors.ink);
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 24.0 * s, p.colors.edge);
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 23.0 * s, p.colors.panel);
    let mut hits = Vec::new();
    let x0 = PAD * s;
    let inner = wf - 2.0 * PAD * s;
    p.text(&mut pm, "Settings", x0, PAD * s + 12.0 * s, 20.0 * s, text, false);
    p.text(&mut pm, "\u{e5cd}", wf - PAD * s - 22.0 * s, PAD * s + 12.0 * s, 22.0 * s, if v.hover == Some(Hit::Close) { text } else { dim }, true);
    hits.push((wf / s - PAD - 30.0, PAD - 6.0, 34.0, 34.0, Hit::Close));
    let mut y = PAD * s + 48.0 * s;
    let head = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, t: &str| { p.text(pm, t, x0 + 4.0 * s, *y + 10.0 * s, 13.0 * s, dim, false); *y += 26.0 * s; };
    let row_h = 52.0 * s;
    // a row: its label (and a note), then a switch, a stepper or a button on the right
    let label = |p: &mut Painter, pm: &mut PixmapMut, y: f32, t: &str, note: &str, on: bool| {
        Painter::pill(pm, x0, y, inner, row_h - 6.0 * s, 16.0 * s, soft);
        let mid = y + (row_h - 6.0 * s) / 2.0;
        if note.is_empty() { p.text(pm, t, x0 + 18.0 * s, mid, 14.0 * s, if on { text } else { dim }, false); }
        else { p.text(pm, t, x0 + 18.0 * s, mid - 8.0 * s, 14.0 * s, if on { text } else { dim }, false); p.text(pm, note, x0 + 18.0 * s, mid + 10.0 * s, 12.0 * s, dim, false); }
        mid
    };
    let switch = |pm: &mut PixmapMut, mid: f32, on: bool, hov: bool| {
        let (sw, sh) = (46.0 * s, 26.0 * s);
        let sx = x0 + inner - 18.0 * s - sw;
        Painter::pill(pm, sx, mid - sh / 2.0, sw, sh, sh / 2.0, if on { accent } else if hov { softer } else { faint });
        let k = sh - 6.0 * s;
        Painter::pill(pm, if on { sx + sw - k - 3.0 * s } else { sx + 3.0 * s }, mid - k / 2.0, k, k, k / 2.0, if on { ink } else { text });
        (sx / s, (mid - sh / 2.0) / s, sw / s, sh / s)
    };
    let stepper = |p: &mut Painter, pm: &mut PixmapMut, mid: f32, val: &str, less: Hit, more: Hit, on: bool, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        let bsz = 30.0 * s;
        let right = x0 + inner - 18.0 * s;
        let plus = right - bsz;
        let vw = 74.0 * s;
        let minus = plus - vw - bsz;
        for (bx, glyph, hit) in [(minus, "\u{e15b}", less), (plus, "\u{e145}", more)] {
            Painter::pill(pm, bx, mid - bsz / 2.0, bsz, bsz, bsz / 2.0, if v.hover == Some(hit) && on { softer } else { soft });
            p.text(pm, glyph, bx + 5.0 * s, mid, 20.0 * s, if on { text } else { dim }, true);
            if on { hits.push((bx / s, (mid - bsz / 2.0) / s, bsz / s, bsz / s, hit)); }
        }
        let tw = p.width(val, 13.5 * s);
        p.text(pm, val, minus + bsz + (vw - tw) / 2.0, mid, 13.5 * s, if on { text } else { dim }, false);
    };
    let button = |p: &mut Painter, pm: &mut PixmapMut, mid: f32, t: &str, hov: bool| {
        let bw = p.width(t, 13.5 * s) + 32.0 * s;
        let bx = x0 + inner - 18.0 * s - bw;
        Painter::pill(pm, bx, mid - 16.0 * s, bw, 32.0 * s, 16.0 * s, if hov { softer } else { soft });
        p.text(pm, t, bx + 16.0 * s, mid, 13.5 * s, text, false);
        (bx / s, (mid - 16.0 * s) / s, bw / s, 32.0)
    };

    head(p, &mut pm, &mut y, "Lock and idle");
    let mid = label(p, &mut pm, y, "Lock when idle", "Locks after a while without input (a video playing counts as use)", true);
    let b = switch(&mut pm, mid, v.vals.idle, v.hover == Some(Hit::Idle)); hits.push((b.0, b.1, b.2, b.3, Hit::Idle));
    y += row_h;
    let on = v.vals.idle;
    let mid = label(p, &mut pm, y, "Lock after", "", on);
    stepper(p, &mut pm, mid, &minutes(v.vals.lock_min, ""), Hit::LockLess, Hit::LockMore, on, &mut hits);
    y += row_h;
    let mid = label(p, &mut pm, y, "Screens off after", "", on);
    stepper(p, &mut pm, mid, &minutes(v.vals.off_min, "Never"), Hit::OffLess, Hit::OffMore, on, &mut hits);
    y += row_h;
    let mid = label(p, &mut pm, y, "Sleep after", "", on);
    stepper(p, &mut pm, mid, &minutes(v.vals.sleep_min, "Never"), Hit::SleepLess, Hit::SleepMore, on, &mut hits);
    y += row_h + 8.0 * s;

    head(p, &mut pm, &mut y, "Notifications and look");
    let mid = label(p, &mut pm, y, "Do not disturb", "Pop-ups wait in the hub; critical ones still show", true);
    let b = switch(&mut pm, mid, v.vals.dnd, v.hover == Some(Hit::Dnd)); hits.push((b.0, b.1, b.2, b.3, Hit::Dnd));
    y += row_h;
    let mid = label(p, &mut pm, y, "Wallpaper", "", true);
    let b = button(p, &mut pm, mid, "Choose…", v.hover == Some(Hit::Wallpaper)); hits.push((b.0, b.1, b.2, b.3, Hit::Wallpaper));
    y += row_h + 8.0 * s;

    head(p, &mut pm, &mut y, "Native shell (experimental)");
    let mid = label(p, &mut pm, y, "Using", &format!("{:.0} MB of memory now", v.memory_mb), true);
    let b = button(p, &mut pm, mid, "Back to the Quickshell shell", v.hover == Some(Hit::Quickshell)); hits.push((b.0, b.1, b.2, b.3, Hit::Quickshell));

    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// this process's memory, all of it (RSS), in MB
pub fn memory_mb() -> f32 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<f32>().ok())).map(|kb| kb / 1024.0).unwrap_or(0.0)
}
