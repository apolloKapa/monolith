//! Desktop mode on mango, sway, DriftWM and Umbriel (niri's is deskwin.rs, Hyprland's hyprdesk.rs):
//! - windows float: new ones by the desktop's own rule (mango's in niriconf::mango_sync, sway's in
//!   a file of Monolith's, Umbriel's stacking layout), and the ones already open floated when it
//!   comes on, back into their tiles when it goes off
//! - title bars: Umbriel's own and sway's own; on mango the apps' own (mango draws none); DriftWM's
//!   apps draw theirs already (its "client" mode)
//! - a click on an app in the taskbar minimises its window when it's the one in front, and brings a
//!   minimised one back (sway: its scratchpad). DriftWM has no minimising: its window is shown
//! Changes go to the desktop only when the settings for them change (and once at the start)

use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone, PartialEq, Default)]
struct Want { on: bool, floating: bool, titlebars: bool }

static LAST: Mutex<Option<Want>> = Mutex::new(None);
/// the windows that floated on their own before Desktop mode came on (they stay floating when it
/// goes off; every other floating window goes back into a tile, ones opened while it was on too),
/// kept in a file while it's on so a restarted shell still knows them
static FLOATED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn floated_file() -> std::path::PathBuf {
    let state = std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(state).join("monolith/desktop-floated.json")
}
/// which running desktop the ids are of (its socket): another login's ids are other windows
fn session() -> String {
    ["MANGO_INSTANCE_SIGNATURE", "SWAYSOCK"].iter().find_map(|k| std::env::var(k).ok().filter(|x| !x.is_empty())).unwrap_or_default()
}
fn floated_load(list: &mut Vec<u64>) {
    if !list.is_empty() { return; }
    let v: Value = std::fs::read_to_string(floated_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if v["session"].as_str() == Some(session().as_str()) { *list = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect(); }
}
/// Desktop mode was on already when the shell started again: the list in the file is the one to keep
/// (made anew, it had every window Desktop mode floated in it, and they all stayed floating after it)
fn floated_known() -> bool {
    std::fs::read_to_string(floated_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["session"].as_str() == Some(session().as_str()))
}
fn floated_save(list: &[u64], on: bool) {
    let f = floated_file();
    if !on { let _ = std::fs::remove_file(&f); return; }
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(&f, serde_json::json!({ "session": session(), "ids": list }).to_string());
}

fn want(v: &Value) -> Want {
    let on = crate::prefs::desk_on(v);
    Want { on, floating: on && v["desktop"]["floating"].as_bool() != Some(false), titlebars: on && v["desktop"]["titlebars"].as_bool() != Some(false) }
}

/// called at each tick: does something only when Desktop mode's settings changed
pub fn sync(v: &Value) {
    let (mango, sway, umb) = (crate::mango::here(), crate::sway::here(), crate::umbriel::here());
    if !(mango || sway || umb) || crate::hypr::here() { return; }
    let w = want(v);
    let was = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&w) { return; }
        last.replace(w.clone())
    };
    // (the first time, at the start, with Desktop mode off: nothing of Monolith's to take away)
    if was.is_none() && !w.on {
        // (unless it was on when the shell stopped: then taken away now)
        let left = umb || (sway && sway_file().exists()) || floated_file().exists();
        if !left { return; }
    }
    let was = was.unwrap_or_else(|| Want { on: !w.on, floating: !w.on, titlebars: !w.on });
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("desktop mode: on {} floating {} title bars {} (was {} {} {})", w.on, w.floating, w.titlebars, was.on, was.floating, was.titlebars); }
    std::thread::spawn(move || {
        if umb { umbriel(&w, &was); } else if sway { sway_sync(&w, &was); } else if mango { mango_sync(&w, &was); }
    });
}

fn umbriel(w: &Want, was: &Want) {
    // (Umbriel's own floating desktop: its stacking layout, with its title bars. Set for as long
    // as it runs; off, the config's own values again)
    if w.floating != was.floating { crate::umbriel::override_conf("layout.mode", w.floating.then_some("stacking")); }
    // (title bars set for every window in Settings → Windows: they stay on every window (#64))
    let every = w.titlebars && crate::prefs::umbriel_conf_now()["appearance.title_bar.mode"].as_str().is_some_and(|m| m == "forced" || m == "strip");
    if w.titlebars != was.titlebars && !every { crate::umbriel::override_conf("appearance.title_bar.mode", w.titlebars.then_some("on")); }
}

fn sway_file() -> std::path::PathBuf {
    let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    // (named to come after settings.conf: sway reads the folder's files in name order)
    std::path::PathBuf::from(conf).join("sway/monolith/zz-desktop-mode.conf")
}

fn sway_sync(w: &Want, was: &Want) {
    let f = sway_file();
    if w.on {
        let mut t = String::from("# Desktop mode (Settings → Desktop mode): written by Monolith while it's on, removed when it's off\n");
        if w.floating { t += "for_window [app_id=\".*\"] floating enable\nfor_window [class=\".*\"] floating enable\n"; }
        if w.titlebars { t += "default_border normal\ndefault_floating_border normal\n"; }
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new("/")));
        let _ = std::fs::write(&f, t);
    } else {
        let _ = std::fs::remove_file(&f);
    }
    crate::sway::run_now("reload");
    let mut floated = FLOATED.lock().unwrap_or_else(|e| e.into_inner());
    floated_load(&mut floated);
    if w.floating && !was.floating {
        // (each at a window's size, in the middle: floated as they were, they kept their tile's
        // size, the screen's whole width)
        let all = crate::sway::window_ids();
        if !floated_known() { *floated = all.iter().filter(|(_, fl)| *fl).map(|(id, _)| *id).collect(); }
        let ids: Vec<u64> = all.into_iter().filter(|(_, fl)| !fl).map(|(id, _)| id).collect();
        for id in &ids { crate::sway::run_now(&format!("[con_id={id}] floating enable")); }
        // (sized once they all float and have settled: sized at once, a window kept its tile's size)
        if !ids.is_empty() { std::thread::sleep(std::time::Duration::from_millis(300)); }
        for id in &ids { crate::sway::run_now(&format!("[con_id={id}] resize set width 60 ppt height 70 ppt, move position center")); }
    } else if !w.floating && was.floating {
        // (every floating window back into a tile, the ones opened meanwhile too; not the ones
        // that floated before)
        let keep = std::mem::take(&mut *floated);
        for (id, fl) in crate::sway::window_ids() { if fl && !keep.contains(&id) { crate::sway::run_now(&format!("[con_id={id}] floating disable")); } }
    }
    floated_save(&floated, w.floating);
    if w.titlebars != was.titlebars {
        let b = if w.titlebars { "normal".to_string() } else { crate::prefs::sway_border_now() };
        crate::sway::run_now(&format!("[tiling] border {b}"));
        crate::sway::run_now(&format!("[floating] border {b}"));
    }
}

/// how far down and right of the middle the `n`th of a pile of `pile` windows lies (36 a step,
/// the pile around the middle, the ninth over the first again)
fn cascade(n: i64, pile: i64) -> i64 { 36 * (n % 8) - 18 * (pile.clamp(1, 8) - 1) }

fn mango_sync(w: &Want, was: &Want) {
    // (new windows: mango's rule, niriconf::mango_sync. The open ones here, one at a time)
    let mut floated = FLOATED.lock().unwrap_or_else(|e| e.into_inner());
    floated_load(&mut floated);
    let clients = crate::mango::clients();
    if w.floating && !was.floating {
        if !floated_known() { *floated = clients.iter().filter(|c| c["is_floating"].as_bool() == Some(true)).filter_map(|c| c["id"].as_u64()).collect(); }
        // (mango floats each in the middle of its screen at the app's own size: two terminals lay
        // exactly one over the other, and one looked gone. Each a step down and right of the last,
        // the pile around the middle, as windows opened one after the other would lie)
        let turn: Vec<(u64, String, u64)> = clients.iter().filter(|c| c["is_floating"].as_bool() != Some(true) && c["is_fullscreen"].as_bool() != Some(true))
            .filter_map(|c| Some((c["id"].as_u64()?, c["monitor"].as_str().unwrap_or("").to_string(), c["tags"].as_array().and_then(|t| t.first()).and_then(Value::as_u64).unwrap_or(0)))).collect();
        let mut nth: std::collections::HashMap<(String, u64), i64> = std::collections::HashMap::new();
        for (id, screen, tag) in &turn {
            let pile = turn.iter().filter(|t| t.1 == *screen && t.2 == *tag).count().min(8) as i64;
            let n = nth.entry((screen.clone(), *tag)).or_insert(0);
            let by = cascade(*n, pile);
            *n += 1;
            crate::mango::dispatch_now("togglefloating", *id);
            if by != 0 { crate::mango::dispatch_now(&format!("movewin,{by:+},{by:+}"), *id); }
        }
    } else if !w.floating && was.floating {
        // (every floating window back into a tile, the ones opened meanwhile too; not the ones
        // that floated before)
        let keep = std::mem::take(&mut *floated);
        for c in &clients {
            let Some(id) = c["id"].as_u64() else { continue };
            if c["is_floating"].as_bool() == Some(true) && !keep.contains(&id) { crate::mango::dispatch_now("togglefloating", id); }
        }
    }
    floated_save(&floated, w.floating);
}

/// a click on an app's taskbar icon, for this window of it: minimised when it's the one in front,
/// a minimised one brought back. False: nothing done here (focus it as usual)
pub fn activate(id: u64) -> bool {
    if !crate::prefs::desk_on(&crate::prefs::load()) || crate::hypr::here() { return false; }
    if crate::umbriel::here() {
        let Some((min, front)) = crate::umbriel::window_state(id) else { return false };
        if front && !min { crate::umbriel::minimize_window(id); return true; }
        return false;
    }
    if crate::sway::here() {
        let Some((away, front, _)) = crate::sway::window_state(id) else { return false };
        if away { crate::sway::run(format!("[con_id={id}] scratchpad show")); return true; }
        if front { crate::sway::run(format!("[con_id={id}] move scratchpad")); return true; }
        return false;
    }
    if crate::mango::here() {
        let Some(c) = crate::mango::clients().into_iter().find(|c| c["id"].as_u64() == Some(id)) else { return false };
        let (app, title) = (c["appid"].as_str().unwrap_or("").to_string(), c["title"].as_str().unwrap_or("").to_string());
        let min = c["is_minimized"].as_bool() == Some(true);
        if !min && c["is_focused"].as_bool() != Some(true) { return false; }
        // (mango minimises only as a taskbar asks it to, over Wayland: brought back, it's focused too)
        std::thread::spawn(move || { if crate::wlrtop::set_minimized(&app, &title, !min) && min { crate::mango::dispatch_now("focusid", id); } });
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn floated_windows_lie_in_a_pile() {
        use super::cascade;
        // (one window: where mango put it)
        assert_eq!(cascade(0, 1), 0);
        // (two: either side of the middle; never one over the other)
        assert_eq!((cascade(0, 2), cascade(1, 2)), (-18, 18));
        let three: Vec<i64> = (0..3).map(|n| cascade(n, 3)).collect();
        assert_eq!(three, vec![-36, 0, 36]);
        // (a big pile stays on the screen: eight steps, then from the first again)
        assert_eq!(cascade(8, 12), cascade(0, 12));
        assert!((0..12).all(|n| cascade(n, 12).abs() <= 126));
    }
}
