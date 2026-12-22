//! Reading and writing Monolith's settings (~/.config/monolith/next.json): one setting at a time,
//! everything else kept as it was; the file readable by you alone. (Settings itself: prefs.rs)



/// the settings file's place (profiles read it as the shell writes it)
pub fn path() -> std::path::PathBuf { file() }
/// A profile only tried on, to have its picture drawn (profshot.rs, a process of its own): the
/// settings file it works on and the scratch folder everything it writes has to stay in. Said
/// once, before anything reads a setting; the shell itself never does
static OTHER: std::sync::OnceLock<(std::path::PathBuf, std::path::PathBuf)> = std::sync::OnceLock::new();
/// this process works in `scratch` from here on; false (nothing done) when its home, or any
/// folder it keeps things in, is somewhere else
pub fn rehearse(scratch: &std::path::Path) -> bool {
    let Ok(root) = scratch.canonicalize() else { return false };
    let inside = |v: &str| std::env::var_os(v).is_some_and(|d| std::path::Path::new(&d).canonicalize().is_ok_and(|d| d.starts_with(&root) && d != root));
    if !["HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR"].iter().all(|v| inside(v)) { return false; }
    OTHER.set((file(), root)).is_ok()
}
/// a profile is only being tried on: nothing outside the scratch folder may change (no compositor
/// told, no program started for good)
pub fn rehearsing() -> bool { OTHER.get().is_some() }
/// profiles may be switched here: this is the shell, or a rehearsal whose settings file really is
/// in its scratch folder
pub fn may_switch() -> bool {
    let Some((f, root)) = OTHER.get() else { return true };
    let f = if f.exists() { f.canonicalize().ok() } else { f.parent().and_then(|d| d.canonicalize().ok()) };
    f.is_some_and(|f| f.starts_with(root)) && std::env::var_os("XDG_CONFIG_HOME").is_some_and(|c| std::path::Path::new(&c).canonicalize().is_ok_and(|c| c.starts_with(root)))
}

fn file() -> std::path::PathBuf { if let Some((f, _)) = OTHER.get() { return f.clone(); } std::path::PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

/// the settings as they are now, read again only when the file changed (its time and size): the
/// bar, the menus and the widgets ask for them as they draw, and reading and parsing the file each
/// time was up to a thousand times a second while something moved
///
/// While game mode strips the shell down (lean), what's read here has every effect off: no
/// animations, blur, transparency, shadows, textures, grain, lava, wavy lines or liquid glass.
/// Nothing of that is written: the file keeps your settings, and Settings shows those (raw).
/// "No animations" (theme.still) works the same way: read here, theme.animations is off
pub fn current() -> std::sync::Arc<serde_json::Value> { kept(true) }

/// the settings as the file has them, game mode's stripping left out (what Settings shows)
pub fn raw() -> std::sync::Arc<serde_json::Value> { kept(false) }

static LEAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TUCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// game mode with "Strip the shell down" on (or off again)
pub fn set_lean(on: bool) { LEAN.store(on, std::sync::atomic::Ordering::Relaxed); }
pub fn lean() -> bool { LEAN.load(std::sync::atomic::Ordering::Relaxed) }
/// game mode with "Tuck the island away" on: the bar away until its edge is touched
pub fn set_tuck(on: bool) { TUCK.store(on, std::sync::atomic::Ordering::Relaxed); }
pub fn tuck() -> bool { TUCK.load(std::sync::atomic::Ordering::Relaxed) }

/// "No animations" (Settings → Animations): everything goes straight to where it ends, and
/// nothing else changes. Your choices for each animation stay in the file
pub fn still() -> bool { is_still(&raw()) }
pub fn is_still(v: &serde_json::Value) -> bool { v["theme"]["still"].as_bool() == Some(true) }
/// what a style draws moving is drawn standing still (it isn't at all with only the shell's
/// Animations off: someone who had those off keeps the picture they had)
pub fn still_drawn() -> bool { let v = raw(); is_still(&v) && v["theme"]["animations"].as_bool() != Some(false) }

/// what game mode turns off, as settings
fn strip(v: &mut serde_json::Value, lean: bool, tuck: bool) {
    use serde_json::json;
    if !v.is_object() { *v = json!({}); }
    if tuck {
        if !v["bar"].is_object() { v["bar"] = json!({}); }
        v["bar"]["show"] = json!("edge");
    }
    if !lean { return; }
    for (path, x) in [("theme.animations", json!(false)), ("theme.blur", json!(false)), ("theme.transparency", json!(false)), ("theme.panelOpacity", json!(1.0)),
        ("theme.effects.grain", json!(false)), ("theme.effects.edge", json!(false)), ("theme.shadow.on", json!(false)), ("theme.lava.on", json!(false)),
        ("theme.fluid.waves", json!(false)), ("theme.wavyLines", json!(false)), ("theme.material", json!("none")), ("bar.opacity", json!(1.0)),
        ("bar.ws.anim", json!("none")), ("dock.opacity", json!(1.0)), ("dock.glass", json!("theme")), ("widgets.shadow", json!("off"))] {
        let parts: Vec<&str> = path.split('.').collect();
        let mut at = &mut *v;
        for p in &parts[..parts.len() - 1] {
            if !at[*p].is_object() { at[*p] = json!({}); }
            at = &mut at[*p];
        }
        at[parts[parts.len() - 1]] = x;
    }
}

/// the settings file written by the shell itself: what's kept is read again at once
pub fn changed() { KEPT.lock().unwrap_or_else(|e| e.into_inner()).take(); }

/// the settings file's time and size, looked at no more than every 50 ms (it was looked at on
/// every read, 800 times a second while the lumen clock swept). A file written by the shell
/// itself is seen at once (changed); by something else (`monolith set`), within 50 ms
pub fn stamp() -> Option<(std::time::SystemTime, u64)> {
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    fresh(&mut k);
    k.as_ref().and_then(|c| c.0)
}

// (the file as read, and as game mode has it; when and for which file it was last looked at)
type Kept = (Option<(std::time::SystemTime, u64)>, std::sync::Arc<serde_json::Value>, Option<((bool, bool), std::sync::Arc<serde_json::Value>)>, std::time::Instant, std::path::PathBuf);
static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);

fn fresh(k: &mut Option<Kept>) {
    let f = file();
    if k.as_ref().is_some_and(|c| c.4 == f && c.3.elapsed() < std::time::Duration::from_millis(50)) { return; }
    let stamp = std::fs::metadata(&f).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    match k.as_mut() {
        Some(c) if c.0 == stamp && stamp.is_some() && c.4 == f => c.3 = std::time::Instant::now(),
        _ => {
            let v: serde_json::Value = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            *k = Some((stamp, std::sync::Arc::new(v), None, std::time::Instant::now(), f));
        }
    }
}

fn kept(lean_too: bool) -> std::sync::Arc<serde_json::Value> {
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    fresh(&mut k);
    let Some((_, raw, lean, ..)) = k.as_mut() else { return std::sync::Arc::new(serde_json::Value::Null) };
    let flags = (self::lean(), tuck());
    let still = is_still(raw);
    if !lean_too || (flags == (false, false) && !still) { return raw.clone(); }
    if lean.as_ref().is_none_or(|(f, _)| *f != flags) { let mut v = (**raw).clone(); if still { v["theme"]["animations"] = false.into(); } strip(&mut v, flags.0, flags.1); *lean = Some((flags, std::sync::Arc::new(v))); }
    lean.as_ref().map(|l| l.1.clone()).unwrap_or_else(|| raw.clone())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vals { pub idle: bool, pub lock_min: u64, pub off_min: u64, pub sleep_min: u64, pub dnd: bool }

/// One change to the settings file at a time, whichever kind: a write and a reset each read the
/// whole file and wrote it back, under locks of their own, so one could undo the other (#15)
static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// the whole settings file put in place (a profile switched to, a backup brought back), under the
/// same lock as single changes
pub fn replace_all(v: &serde_json::Value) -> bool {
    let _held = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(text) = serde_json::to_string_pretty(v) else { return false };
    crate::secure::write_private(&file(), (text + "\n").as_bytes())
}

/// one setting taken out (back to its default), as the shell's Store.unset
pub fn unset(path: &str) -> bool {
    let _held = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = file();
    let Ok(t) = std::fs::read_to_string(&f) else { return false };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&t) else { return false };
    let parts: Vec<&str> = path.split('.').collect();
    let mut at = &mut v;
    for p in &parts[..parts.len() - 1] { match at.get_mut(*p) { Some(x) => at = x, None => return true } }
    let Some(o) = at.as_object_mut() else { return true };
    if o.remove(parts[parts.len() - 1]).is_none() { return true; }
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    // (your settings, your location among them: readable by you alone)
    crate::secure::write_private(&f, (text + "\n").as_bytes())
}

/// one setting as JSON (`monolith-bar get idle.lockAfter`), null when it isn't set
pub fn get(path: &str) -> serde_json::Value {
    let v = current();
    path.split('.').fold(&*v, |at, k| &at[k]).clone()
}

/// a whole number out of the settings, however it's written there: 120, 120.0 or "120". The widget
/// editor kept a goal of 2 hours as 120.0, read as no goal at all (#795)
pub fn whole(v: &serde_json::Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round() as u64))
}

pub fn read() -> Vals {
    let v: serde_json::Value = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let i = &v["idle"];
    let min = |k: &str, d: u64| i[k].as_u64().unwrap_or(d) / 60;
    Vals { idle: i["enabled"].as_bool() == Some(true), lock_min: min("lockAfter", 300).max(1), off_min: min("screenOffAfter", 450), sleep_min: min("suspendAfter", 0), dnd: v["notifications"]["dnd"].as_bool() == Some(true) }
}

/// one setting written (its place, "idle.lockAfter"), everything else as it was
pub fn write(path: &str, value: serde_json::Value) -> bool { write_all(&[(path, value)]) }

/// several settings that belong together, in one go: all of them written or none
pub fn write_all(list: &[(&str, serde_json::Value)]) -> bool { write_in(&file(), list) }
fn write_in(f: &std::path::Path, list: &[(&str, serde_json::Value)]) -> bool {
    // (one at a time: the update check writes from a thread of its own)
    let _held = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // (a file that's there but can't be read as settings is left alone, not replaced by one key)
    let mut v: serde_json::Value = match std::fs::read_to_string(f) {
        Ok(t) => match serde_json::from_str::<serde_json::Value>(&t) { Ok(x) if x.is_object() => x, _ => return false },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return false,
    };
    if let Some(dir) = f.parent() { let _ = std::fs::create_dir_all(dir); }
    for (path, value) in list {
        let parts: Vec<&str> = path.split('.').collect();
        let mut at = &mut v;
        for p in &parts[..parts.len() - 1] {
            if !at[*p].is_object() { at[*p] = serde_json::json!({}); }
            at = &mut at[*p];
        }
        at[parts[parts.len() - 1]] = value.clone();
    }
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    // (your settings, your location among them: readable by you alone)
    crate::secure::write_private(f, (text + "\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn settings_that_belong_together_are_written_together_or_not_at_all() {
        let d = std::env::temp_dir().join(format!("monolith-settings-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("next.json");
        let all = [("a.mark", json!("today")), ("a.path", json!("/p.png")), ("b", json!({}))];
        assert!(super::write_in(&f, &all));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v, json!({ "a": { "mark": "today", "path": "/p.png" }, "b": {} }));
        // (a file that can't be read as settings: left as it is, and said)
        std::fs::write(&f, "{ broken").unwrap();
        assert!(!super::write_in(&f, &all));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ broken");
        let _ = std::fs::remove_dir_all(&d);
    }
}
