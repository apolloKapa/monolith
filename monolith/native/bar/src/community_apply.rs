//! A shared theme put on: its settings, its widgets and lock screen placed on these screens, its
//! wallpaper, how windows look on this desktop; what you had kept first, one click away in the
//! notification (never as another profile among yours).
use super::*;
use std::sync::Mutex;

/// a theme was just put on: the notification about it has a Go back
static BEFORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the windows' look being written (scripts, reloads): the shell doesn't wait for it, a command does
static BUSY: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// until the windows' look is written (a command about to end)
pub(crate) fn settle() { let t = BUSY.lock().ok().and_then(|mut b| b.take()); if let Some(t) = t { let _ = t.join(); } }

fn windows(look: Value) {
    if crate::settings::rehearsing() || !look.as_object().is_some_and(|o| o.keys().any(|k| !matches!(k.as_str(), "look.version" | "look.screens" | "look.desktopMode" | "look.still" | "look.passwordAt"))) { return; }
    settle();
    let t = std::thread::spawn(move || crate::winlook::write(&crate::settings::raw(), &look));
    if let Ok(mut b) = BUSY.lock() { *b = Some(t); }
}
/// what a theme brings that isn't made here yet: its wallpaper and pictures, each with its file
pub enum Unmade { Wall(Value, std::path::PathBuf), Picture(String, std::path::PathBuf) }
fn made_at(data: &str) -> std::path::PathBuf { dir().join("wallpapers").join(format!("{:x}.png", md5::compute(data.as_bytes()))) }
/// None: everything is here (or it's no theme)
pub fn unmade(name: &str) -> Option<Vec<Unmade>> {
    if !name.starts_with("Community - ") || !crate::settings::may_switch() { return None; }
    let v: Value = serde_json::from_slice(&std::fs::read(list().into_iter().find(|(n, _)| n == name)?.1).ok()?).ok()?;
    let mut l = Vec::new();
    if let Some(img) = v.get("wallpaperWebp") { let p = made_at(img.as_str().unwrap_or("")); if !p.is_file() { l.push(Unmade::Wall(img.clone(), p)); } }
    for pic in v["content"]["pictures"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) { let p = made_at(pic); if !p.is_file() { l.push(Unmade::Picture(pic.to_string(), p)); } }
    // (tried once: one that can't be made isn't tried on and on, applying says what's wrong)
    static TRIED: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
    let mut t = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|u| { let (Unmade::Wall(_, p) | Unmade::Picture(_, p)) = u; let new = !t.contains(p); if new { t.push(p.clone()); } new });
    (!l.is_empty()).then_some(l)
}
/// (on a thread: a big one takes a second or two)
pub fn make(l: Vec<Unmade>) {
    for u in l {
        let (png, p) = match u { Unmade::Wall(v, p) => (wallpaper_png(&v), p), Unmade::Picture(s, p) => (content::made(&s), p) };
        if let Some(png) = png { crate::secure::write_private(&p, &png); }
    }
}
fn look_in(fields: &Value) -> Value { Value::Object(fields.as_object().into_iter().flatten().filter(|(k, _)| k.starts_with("look.")).map(|(k, v)| (k.clone(), v.clone())).collect()) }

/// a profile being saved: how windows look now and the screens it was made on, which next.json
/// doesn't have. They stay on this PC (portable_settings takes what may leave)
pub(crate) fn stamp(entry: &mut Value) {
    let look = crate::winlook::read(&crate::settings::raw());
    if look.as_object().is_some_and(|o| !o.is_empty()) { entry["look"] = look; }
    let l = fit::screens_here();
    if !l.is_empty() { entry["screens"] = l.iter().map(|s| json!({"name": s.0, "w": s.1, "h": s.2})).collect(); }
}

/// a profile of yours put on after a shared theme: windows as they were with it (or, one saved
/// before profiles kept that, as they were before the theme)
pub(crate) fn windows_back(entry: &Value, was_on: &Value) {
    let themed = was_on.as_str().is_some_and(|n| n.starts_with("Community - "));
    if entry["look"].is_object() { windows(entry["look"].clone()); }
    else if themed { if let Some(l) = own_look() { windows(l); } }
}
/// how windows looked before the first of the shared themes tried since
fn own_look() -> Option<Value> {
    if let Some(l) = kept().map(|k| k["ownLook"].clone()).filter(Value::is_object) { return Some(l); }
    // (till 8.1.3 what you had was kept as a profile, a new one for each theme)
    let mut l: Vec<Value> = list().into_iter().filter(|(n, _)| n.starts_with("Before community theme")).filter_map(|(_, p)| serde_json::from_slice::<Value>(&std::fs::read(p).ok()?).ok()).filter(|v| v["ownLook"].is_object()).collect();
    l.sort_by_key(|v| v["saved"].as_str().unwrap_or("").to_string());
    l.pop().map(|v| v["ownLook"].clone())
}
/// your settings as they were before the first of the shared themes tried since
fn own_data() -> Option<Value> { kept().map(|k| k["ownData"].clone()).filter(Value::is_object).map(|d| untilde(&d)) }
/// what you had before the last theme: one file, not a profile of its own among yours, written over
/// by the next theme. The notification's Go back reads it
fn kept_file() -> std::path::PathBuf { dir().join(".before-theme") }
fn kept() -> Option<Value> { serde_json::from_slice(&std::fs::read(kept_file()).ok()?).ok() }
fn keep_now(now: &Value) -> Result<(), String> {
    let mut e = json!({ "wallpaper": true, "profile": now["profile"]["current"], "data": snapshot(true)? });
    stamp(&mut e);
    // (one theme after another: still how windows were before the first)
    let own = if now["profile"]["current"].as_str().is_some_and(|n| n.starts_with("Community - ")) { own_look() } else { None }.or_else(|| e.get("look").cloned());
    if let Some(l) = own { e["ownLook"] = l; }
    // (and the rest of your look, for the older themes that name only a part of one: own_data)
    let own = if now["profile"]["current"].as_str().is_some_and(|n| n.starts_with("Community - ")) { own_data() } else { e.get("data").cloned() };
    if let Some(d) = own { e["ownData"] = d; }
    if write_whole(&kept_file(), &e.to_string()) { Ok(()) } else { Err("Couldn't keep what you have now: nothing was changed".into()) }
}
/// what you had before the last theme, back
pub(in crate::profiles) fn go_back() -> Result<String, String> {
    let k = kept().ok_or("There's nothing to go back to")?;
    let said = apply_data(&k, None, true)?;
    if let Some(n) = k["profile"].as_str() { crate::settings::write("profile.current", n.into()); }
    if k["look"].is_object() { windows(k["look"].clone()); }
    Ok(said)
}

/// the sentences about a theme said before it goes on and after: what isn't here for it
pub(super) fn notes(fields: &Value) -> Vec<String> {
    use crate::i18n::{tr, trf};
    let mut said: Vec<String> = Vec::new();
    let mut fonts = Vec::new();
    fonts_in(fields, &mut fonts);
    for (k, v) in fields.as_object().into_iter().flatten() { if k.ends_with(".font") { if let Some(f) = v.as_str().filter(|f| !f.is_empty() && !fonts.iter().any(|x| x == f)) { fonts.push(f.into()); } } }
    let gone: Vec<String> = fonts.into_iter().filter(|f| !crate::draw::font_there(f)).collect();
    if !gone.is_empty() { said.push(trf("Fonts you don't have: {}. Until you install them (your distro's packages, or fonts.google.com) you'll see the usual one.", &[&gone.join(", ")])); }
    if let Some(n) = fields["look.icons"].as_str().filter(|n| !crate::winlook::installed(n, false)) { said.push(trf("Icons you don't have: {}. Look for them in your distro's packages or on gnome-look.org, then pick them in Settings → Appearance.", &[&n])); }
    if let Some(n) = fields["look.cursor"].as_str().filter(|n| !crate::winlook::installed(n, true)) { said.push(trf("A pointer you don't have: {}. Look for it in your distro's packages or on gnome-look.org, then pick it in Settings → Appearance.", &[&n])); }
    let cant: Vec<&str> = crate::winlook::cant(fields).into_iter().map(tr).collect();
    if !cant.is_empty() { said.push(trf("Left out, your window manager doesn't have them: {}.", &[&cant.join(", ")])); }
    if fields["look.desktopMode"] == true && !crate::prefs::desk_on(&crate::prefs::load()) { said.push(tr("It was made for Desktop mode, which stays as you have it (Settings → Desktop mode).").into()); }
    if fields["look.still"] == true { said.push(tr("Its wallpaper is a video: this is a still of it.").into()); }
    said
}

/// a theme just put on said in a notification, with a way back to what you had. False: it wasn't one
pub(crate) fn tell(name: &str, msg: &str) -> bool {
    use crate::i18n::{tr, trf};
    if !BEFORE.swap(false, std::sync::atomic::Ordering::SeqCst) { return false; }
    let title = trf("“{}” is on", &[&name.trim_start_matches("Community - ")]);
    let send = |args: &[&str]| std::process::Command::new("notify-send").args(["-a", "Monolith"]).args(args).output();
    let back = format!("back={}", tr("Go back"));
    let got = send(&["-A", &back, "-A", &format!("keep={}", tr("Keep it")), "--wait", &title, msg]);
    match got {
        Ok(o) if o.status.success() => if String::from_utf8_lossy(&o.stdout).trim() == "back" {
            let r = go_back();
            settle();
            let _ = send(&[tr("Your look is back"), &r.unwrap_or_else(|e| e)]);
        },
        // (an older notify-send, without buttons)
        _ => { let _ = send(&[&title, msg]); }
    }
    true
}

pub(in crate::profiles) fn switch(name: &str, data: &Value, wall: Option<&Value>, entry: &Value) -> Result<String, String> {
    use crate::i18n::{tr, trf};
    validate(data)?;
    // (what came for its text and picture widgets)
    let content = &entry["content"];
    if !content.is_null() && !content::good(content, data) { return Err(tr("The words and pictures in that theme can't be read.").into()); }
    let now = settings_now()?;
    let mut next = now.clone();
    let whole = whole(data);
    let mut here = fit::screens_here();
    // (no screens to ask: the one the widgets are on)
    if here.is_empty() { here = widget_output(&next).into_iter().map(|n| (n, 0, 0)).collect(); }
    let was: Vec<(u32, u32)> = data["look.screens"].as_array().into_iter().flatten().map(|s| (s["w"].as_f64().unwrap_or(0.0) as u32, s["h"].as_f64().unwrap_or(0.0) as u32)).collect();

    // ── the settings ──
    let elsewhere = |k: &str| k.starts_with("look.") || matches!(k, "widgets.items" | "lock.items" | "bar.minis" | "theme.overrides" | "theme.adjust");
    if whole {
        // (all of a look: what it doesn't name is as Monolith comes)
        for (key, rule) in catalog().as_object().unwrap() {
            // (your own wallpaper stays: so does how it's shown)
            if elsewhere(key) || rule.get("old").is_some() || (wall.is_none() && key.starts_with("wallpaper.")) { continue; }
            drop_path(&mut next, key);
        }
    }
    // (an older theme names a few settings only: the rest are yours, not those of the theme on
    // before it. A lava lamp stayed on from that one, pink in a black and white theme, and it never
    // looked like its picture. As you had them before the themes; not known (one put on by an older
    // Monolith): what the theme before had set goes, as Monolith comes)
    let was_on = now["profile"]["current"].as_str().unwrap_or("").to_string();
    let after = !whole && was_on.starts_with("Community - ") && was_on != name && !entry["starter"].is_string();
    if after {
        let mine = if crate::settings::rehearsing() { None } else { own_data() };
        let before: Value = std::fs::read(file_of(&was_on)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for (key, rule) in catalog().as_object().unwrap() {
            // (its widgets and lock screen, when it has none, stay as they are)
            if elsewhere(key) || rule.get("old").is_some() || ["wallpaper.", "widgets.", "lock."].iter().any(|p| key.starts_with(p)) { continue; }
            match &mine {
                Some(m) => match get_path(m, key) { Some(x) => set_path(&mut next, key, x.clone()), None => drop_path(&mut next, key) },
                None => if before["community"].get(key).is_some() || get_path(&before["data"], key).is_some() { drop_path(&mut next, key); },
            }
        }
        match mine.as_ref().and_then(|m| get_path(m, "bar.minis")) { Some(x) => set_path(&mut next, "bar.minis", x.clone()), None => drop_path(&mut next, "bar.minis") }
    }
    for (key, value) in data.as_object().unwrap() {
        match key.as_str() {
            // (which widgets were hidden, a switch in old themes: yours here)
            k if elsewhere(k) || k == "widgets.hidden" => {}
            "theme.shadow" => set_path(&mut next, "theme.shadow.on", value.clone()),
            k if k.starts_with("wallpaper.") && wall.is_none() && whole => {}
            _ => set_path(&mut next, key, value.clone()),
        }
    }
    // (the colours changed by hand: this theme's own go in with yours for the others)
    if whole || data.get("theme.overrides").is_some() || data.get("theme.adjust").is_some() {
        let pick = next["theme"]["palette"].as_str().unwrap_or("").to_string();
        let style = format!("style:{}", next["theme"]["style"].as_str().unwrap_or("material"));
        for k in ["overrides", "adjust"] {
            let mut mine = next["theme"][k].as_object().cloned().unwrap_or_default();
            if whole { mine.retain(|n, _| *n != pick && *n != style && !(pick == "wallpaper" && n.starts_with("wallpaper"))); }
            for (n, v) in data[format!("theme.{k}").as_str()].as_object().into_iter().flatten() { mine.insert(n.clone(), v.clone()); }
            if mine.is_empty() { drop_path(&mut next, &format!("theme.{k}")); } else { set_path(&mut next, &format!("theme.{k}"), Value::Object(mine)); }
        }
    }
    // (menus dragged to a place of their own: as far from it on this screen)
    if let (Some((aw, ah)), Some((_, mw, mh)), Some(m)) = (was.first(), here.first().filter(|h| h.1 > 0), data["menus.moved"].as_object()) {
        let (kx, ky) = (*mw as f64 / *aw as f64, *mh as f64 / *ah as f64);
        for (n, p) in m { for (axis, k) in [("x", kx), ("y", ky)] { if let Some(d) = p[axis].as_f64() { next["menus"]["moved"][n.as_str()][axis] = json!((d * k).round() as i64); } } }
    }
    let mut said: Vec<String> = Vec::new();
    // (mini bars: on the same screens here)
    if whole || data.get("bar.minis").is_some() {
        let (l, left) = fit::place_minis(data["bar.minis"].as_array().map_or(&[], |a| a), &here);
        if l.is_empty() { drop_path(&mut next, "bar.minis"); } else { set_path(&mut next, "bar.minis", Value::Array(l)); }
        if left > 0 { said.push(trf("{} of its mini bars had no free edge on your screens.", &[&left])); }
    }

    // ── the widgets, the lock screen ──
    let mut desk: Option<usize> = None;
    if let Some(rows) = entry["localLayouts"]["widgets.items"].as_array() {
        set_path(&mut next, "widgets.items", Value::Array(rows.clone()));
        desk = Some(rows.len());
    } else if let Some(rows) = shared_layout(data, "widgets.items") {
        let mut c = json!({ "widgets": { "items": fit::place(&content::filled("widgets.items", rows, content)?, &was, &here) } });
        restore_positions(&mut c, "widgets.items", &entry["localPositions"]);
        let items = c["widgets"]["items"].take();
        // (as the renderer reads them, before anything of yours is replaced)
        let n = crate::widgets::from_items(&items, false).len();
        if n > 0 { set_path(&mut next, "widgets.items", items); desk = Some(n); }
    } else if whole {
        match data.get("widgets.items") { Some(x) => set_path(&mut next, "widgets.items", x.clone()), None => drop_path(&mut next, "widgets.items") }
        desk = Some(0);
    }
    if let Some(rows) = entry["localLayouts"]["lock.items"].as_array() {
        set_path(&mut next, "lock.items", Value::Array(rows.clone()));
        set_path(&mut next, "lock.perScreen", json!(entry["localLayouts"]["lock.perScreen"] == true));
    } else if whole || shared_layout(data, "lock.items").is_some() {
        let rows = content::filled("lock.items", data["lock.items"].as_array().map_or(&[], |a| a), content)?;
        let (rows, each, at) = fit::place_lock(&rows, data["look.passwordAt"].as_array(), &was, &here);
        let mut c = json!({ "lock": { "items": rows } });
        restore_positions(&mut c, "lock.items", &entry["localPositions"]);
        let items = c["lock"]["items"].take();
        if whole || !crate::widgets::from_items(&items, true).is_empty() {
            if data.get("lock.items").is_some() { set_path(&mut next, "lock.items", items); } else { drop_path(&mut next, "lock.items"); }
            set_path(&mut next, "lock.perScreen", json!(each));
            drop_path(&mut next, "lock.passwordScreen");
            if whole { drop_path(&mut next, "lock.passwordAt"); }
            if at.is_object() { set_path(&mut next, if each { "lock.passwordAt" } else { "lock.password" }, at); }
        }
    }

    // ── the wallpaper ──
    let mut wall_note = "";
    // (the one you picked while this theme was on, also over one it came with)
    let local = &entry["localWallpaper"];
    let usable = |v: &Value| v.as_str().is_some_and(|s| std::path::Path::new(s).is_file());
    let mut screens = local["screens"].as_object().cloned().unwrap_or_default();
    screens.retain(|_, v| usable(v));
    if usable(&local["path"]) || !screens.is_empty() {
        if usable(&local["path"]) { set_path(&mut next, "wallpaper.path", local["path"].clone()); }
        set_path(&mut next, "wallpaper.screens", Value::Object(screens));
        set_path(&mut next, "wallpaper.playlist.on", json!(false));
    } else if let Some(img) = wall {
        // (made a PNG once; put on again, that one)
        let path = dir().join("wallpapers").join(format!("{:x}.png", md5::compute(img.as_str().unwrap_or("").as_bytes())));
        if !path.is_file() {
            let png = wallpaper_png(img).ok_or("Invalid community wallpaper")?;
            if !crate::secure::write_private(&path, &png) { return Err("Cannot save wallpaper".into()); }
        }
        set_path(&mut next, "wallpaper.path", json!(path));
        drop_path(&mut next, "wallpaper.screens");
        set_path(&mut next, "wallpaper.playlist.on", json!(false));
    } else if local.is_object() {
        wall_note = "The wallpaper you had picked for this theme is gone. Choose another in Settings → Wallpaper.";
    } else {
        wall_note = "It comes without a wallpaper. One you pick now is kept for this theme.";
    }
    set_path(&mut next, "profile.current", name.into());
    let live = !crate::settings::rehearsing();
    // (one of the tour's own looks: the tour puts back what was there itself)
    let starter = entry["starter"].is_string();
    if live && !starter { keep_now(&now)?; }
    if !crate::settings::replace_all(&next) { return Err("Cannot write settings".into()); }
    // (one that says nothing of the windows, after one that did: as they were before the themes)
    let look = look_in(data);
    if live && after && look.as_object().is_none_or(|o| o.is_empty()) { if let Some(l) = own_look() { windows(l); } } else { windows(look); }
    if !live || starter { return Ok(String::new()); }
    let first = match desk {
        None => tr("It has no desktop layout: your widgets were kept.").to_string(),
        Some(0) => tr("It has no widgets on the desktop.").to_string(),
        Some(n) => trf("Widgets on your desktop: {}.", &[&n]),
    };
    said.insert(0, first);
    if !wall_note.is_empty() { said.push(tr(wall_note).into()); }
    said.extend(notes(data));
    BEFORE.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(said.join(" "))
}
