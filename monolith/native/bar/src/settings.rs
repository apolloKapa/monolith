//! Reading and writing Monolith's settings (~/.config/monolith/next.json): one setting at a time,
//! everything else kept as it was; the file readable by you alone. (Settings itself: prefs.rs)



fn file() -> std::path::PathBuf { std::path::PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

/// the settings as they are now, read again only when the file changed (its time and size): the
/// bar, the menus and the widgets ask for them as they draw, and reading and parsing the file each
/// time was up to a thousand times a second while something moved
pub fn current() -> std::sync::Arc<serde_json::Value> {
    type Kept = (Option<(std::time::SystemTime, u64)>, std::sync::Arc<serde_json::Value>);
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let f = file();
    let stamp = std::fs::metadata(&f).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((st, v)) = k.as_ref() { if *st == stamp && stamp.is_some() { return v.clone(); } }
    let v: serde_json::Value = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let v = std::sync::Arc::new(v);
    *k = Some((stamp, v.clone()));
    v
}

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
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    // (your settings, your location among them: readable by you alone)
    crate::secure::write_private(&f, (text + "\n").as_bytes())
}

/// one setting as JSON (`monolith-bar get idle.lockAfter`), null when it isn't set
pub fn get(path: &str) -> serde_json::Value {
    let v = current();
    path.split('.').fold(&*v, |at, k| &at[k]).clone()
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
    let Ok(text) = serde_json::to_string_pretty(&v) else { return false };
    // (your settings, your location among them: readable by you alone)
    crate::secure::write_private(&f, (text + "\n").as_bytes())
}

