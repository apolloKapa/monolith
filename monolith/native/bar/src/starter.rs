//! The looks the welcome tour offers to start from (Profile): five of Monolith's own profiles, kept
//! as a shared look is (community.rs), so only how things look is in them: no apps, no paths, no
//! names, no places. One picked is put on at once, and kept as a profile like any other (Settings →
//! Profiles); "No profile" puts back what was there before the first one was picked.
//!
//! starters/<id>.json is made from the profile itself (`make_starters`, below), its picture
//! starters/<id>.jpg from the desktop with it on.
use super::*;

pub struct Starter { pub id: &'static str, pub name: &'static str, pub about: &'static str, look: &'static str, pub picture: &'static [u8],
    /// the wallpapers it goes with, the best first: the first that's in the wallpapers folder (the
    /// installer's pack has the last of each). None there: yours stays
    walls: &'static [&'static str] }
macro_rules! starter { ($id:literal, $name:literal, $about:literal, $walls:expr) => { Starter { id: $id, name: $name, about: $about, look: include_str!(concat!("starters/", $id, ".json")), picture: include_bytes!(concat!("starters/", $id, ".jpg")), walls: $walls } } }
pub const ALL: &[Starter] = &[
    starter!("bsds", "BSDs", "A frame round the screen, a big clock, the record and the sound's bars, in grey", &["bettermono.jpg", "3840x2160-minimal-monochrome-desktop-wallpapers-v0-9orn3xt37xje1.jpg"]),
    starter!("edge", "Edge", "Black and white: a slim island, the sound along the side", &["black-and-white-2560x1440-21293.jpg"]),
    starter!("gentoo", "Gentoo rice", "The frame in the wallpaper's purple, with a clock, the record and the sound's bars", &["wallpaperflare.com_wallpaper (1).jpg"]),
    starter!("liquid", "Liquid mac", "Menus, bar and dock of liquid glass, and a tall clock", &["wallhaven-mlyoq8.jpg", "daniel-leone-v7daTKlZzaw-unsplash.jpg"]),
    starter!("minimal", "Minimal", "One quiet bar, a tall clock and the record", &["wallhaven-vpel8p.jpg"]),
];
pub fn of(id: &str) -> Option<&'static Starter> { ALL.iter().find(|s| s.id == id) }

/// the profile a starter is kept as: its name, or a second one when a profile of yours has it
fn kept_as(s: &Starter) -> (String, bool) {
    let mine = |n: &str| list().into_iter().find(|p| p.0 == n).map(|p| std::fs::read(p.1).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["starter"] == s.id));
    match mine(s.name) { None => (s.name.into(), true), Some(true) => (s.name.into(), false), Some(false) => { let n = format!("{} - Monolith", s.name); let new = mine(&n).is_none(); (n, new) } }
}
/// which starter the settings are on
pub fn on(v: &Value) -> Option<&'static str> {
    let n = v["profile"]["current"].as_str()?;
    ALL.iter().find(|s| n == s.name || n == format!("{} - Monolith", s.name)).filter(|s| kept_as(s).0 == n).map(|s| s.id)
}

/// a starter put on. The profile it was kept as, when that's a new one
pub fn put(id: &str) -> Result<Option<String>, String> {
    let s = of(id).ok_or("No such profile")?;
    let fields: Value = serde_json::from_str(s.look).map_err(|_| "Couldn't read the profile")?;
    let (name, new) = kept_as(s);
    let wall = s.walls.iter().map(|w| crate::wallpick::dir().join(w)).find(|p| p.is_file());
    let mut entry = json!({ "name": name, "saved": now_text(), "wallpaper": wall.is_some(), "starter": s.id, "community": fields });
    if let Some(w) = wall { entry["localWallpaper"] = json!({ "path": w }); }
    if !write_whole(&file_of(&name), &entry.to_string()) { return Err("Couldn't keep the profile".into()); }
    community::switch(&name, &entry["community"], None, &entry)?;
    Ok(new.then_some(name))
}

/// the look as it was in `before` (all your settings then), and everything else as it is now
pub fn back(before: &Value) -> bool {
    let Ok(mut next) = settings_now() else { return false };
    let own = ["wallpaper.path", "wallpaper.screens", "wallpaper.playlist", "lock.perScreen", "lock.passwordScreen", "lock.passwordAt", "lock.password", "profile.current"];
    for k in community::look_keys().into_iter().chain(own.map(String::from)) {
        match get_path(before, &k) { Some(x) => set_path(&mut next, &k, x.clone()), None => drop_path(&mut next, &k) }
    }
    tidy(&mut next, before);
    crate::settings::replace_all(&next)
}
/// the groups a look left empty, gone where there were none before
fn tidy(v: &mut Value, before: &Value) {
    let Some(o) = v.as_object_mut() else { return };
    for (k, x) in o.iter_mut() { tidy(x, &before[k.as_str()]); }
    o.retain(|k, x| before.get(k).is_some() || x.as_object().is_none_or(|m| !m.is_empty()));
}

#[cfg(test)]
mod test {
    use super::*;

    /// what each has in it is a look and nothing else, and its picture is one
    #[test]
    fn starters_carry_a_look_and_nothing_of_anyones() {
        for s in ALL {
            let v: Value = serde_json::from_str(s.look).unwrap();
            assert!(community::portable_settings(&json!({ "community": v })).is_ok(), "{}: not a look", s.id);
            assert!(v["bar.style"].is_string() || v["widgets.items"].is_array(), "{}: empty", s.id);
            for bad in ["/home", "~/", "DP-", "HDMI", ".mp4", ".desktop", ".appimage", "steam", "discord", "http", "@"] { assert!(!s.look.contains(bad), "{}: has {bad}", s.id); }
            let p = crate::wall::jpeg_whole(s.picture).unwrap();
            assert_eq!((p.width(), p.height()), (640, 360), "{}", s.id);
        }
    }

    /// one put on, another after it, and none: the look is back as it was, and what isn't look never
    /// changed. A profile of yours with the same name stays yours
    #[test]
    fn a_starter_goes_on_and_comes_off() {
        // (in a process and a home of its own: it writes the settings)
        if std::env::var_os("STARTER_HOME").is_none() {
            let home = std::env::temp_dir().join(format!("starter-{}", std::process::id()));
            std::fs::create_dir_all(&home).unwrap();
            let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "profiles::starter::test::a_starter_goes_on_and_comes_off", "--nocapture"])
                .env("HOME", &home).env("STARTER_HOME", &home).env_remove("XDG_CONFIG_HOME").env_remove("XDG_STATE_HOME").env_remove("XDG_CACHE_HOME").env_remove("XDG_DATA_HOME").env_remove("XDG_RUNTIME_DIR").env_remove("WAYLAND_DISPLAY")
                .env("BEDROCK_SOCKET", home.join("not-for-you")).status().unwrap().success();
            std::fs::remove_dir_all(&home).unwrap();
            assert!(ok);
            return;
        }
        std::fs::create_dir_all(dir()).unwrap();
        std::fs::write(file_of("Edge"), json!({ "name": "Edge", "data": { "bar": { "height": 51 } } }).to_string()).unwrap();
        let mine = json!({ "bar": { "style": "solid", "height": 40 }, "general": { "name": "Someone" }, "notes": [{ "id": "1", "content": "mine" }], "widgets": { "items": [{ "type": "clock", "x": 0.2, "y": 0.3 }] }, "dock": { "pinned": ["a", "b"] }, "profile": { "current": "" } });
        assert!(crate::settings::replace_all(&mine));
        crate::settings::changed();
        let before = settings_now().unwrap();
        assert_eq!(on(&before), None);
        for s in ALL {
            let kept = put(s.id).unwrap();
            crate::settings::changed();
            let now = settings_now().unwrap();
            assert_eq!(on(&now), Some(s.id));
            assert_eq!(kept.as_deref(), Some(if s.id == "edge" { "Edge - Monolith" } else { s.name }), "{}", s.id);
            assert_eq!(put(s.id).unwrap(), None, "{}: kept twice", s.id);
            for k in ["general.name", "notes", "dock.pinned"] { assert_eq!(get_path(&now, k), get_path(&before, k), "{}: {k}", s.id); }
            assert_ne!(now["widgets"]["items"], before["widgets"]["items"], "{}", s.id);
        }
        assert!(std::fs::read_to_string(file_of("Edge")).unwrap().contains("51"));
        // (something of yours changed since: it stays)
        crate::settings::write("general.name", "Else".into());
        assert!(back(&before));
        crate::settings::changed();
        let mut want = before.clone();
        want["general"]["name"] = "Else".into();
        let now = settings_now().unwrap();
        for k in ["bar", "widgets", "dock", "general", "notes", "theme", "lock"] { assert_eq!(now[k], want[k], "{k}"); }
        assert_eq!(on(&now), None);
    }

    /// starters/*.json made again from the profiles in MONOLITH_STARTERS_FROM (their widgets of the
    /// first screen only: a new PC may have just the one)
    #[test]
    #[ignore]
    fn make_starters() {
        let from = std::path::PathBuf::from(std::env::var("MONOLITH_STARTERS_FROM").unwrap());
        for (id, file) in [("bsds", "bsds"), ("edge", "Edge"), ("gentoo", "Gentoo rice"), ("liquid", "Liquid mac"), ("minimal", "Minimal")] {
            let mut e: Value = serde_json::from_slice(&std::fs::read(from.join(format!("{file}.json"))).unwrap()).unwrap();
            e["screens"] = json!([{ "name": "DP-1", "w": 2560, "h": 1440 }]);
            for k in ["widgets", "lock"] { if let Some(l) = e["data"][k]["items"].as_array_mut() { l.retain(|i| i["screen"].as_str().is_none_or(|s| s.is_empty() || s == "DP-1")); } }
            // (made on a tall screen: on a small one what's at the top went under the bar)
            if let Some(l) = e["data"]["widgets"]["items"].as_array_mut() { for i in l { if i["y"].as_f64().is_some_and(|y| y < 0.07) { i["y"] = json!(0.07); } } }
            let f = community::portable_settings(&e).unwrap();
            std::fs::write(format!("{}/src/starters/{id}.json", env!("CARGO_MANIFEST_DIR")), serde_json::to_string(&f).unwrap() + "\n").unwrap();
        }
    }

    /// their pictures drawn, as PNGs in MONOLITH_STARTERS_TO, over the wallpapers in
    /// MONOLITH_STARTERS_WALLS (the last of each's: the one everybody can have). As a shared look's:
    /// nobody's name or picture. Then made 640x360 JPEGs
    #[test]
    #[ignore]
    fn draw_starters() {
        let (to, walls) = (std::path::PathBuf::from(std::env::var("MONOLITH_STARTERS_TO").unwrap()), std::path::PathBuf::from(std::env::var("MONOLITH_STARTERS_WALLS").unwrap()));
        for s in ALL {
            let look: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/src/starters/{}.json", env!("CARGO_MANIFEST_DIR"), s.id)).unwrap()).unwrap();
            let e = json!({ "name": s.name, "saved": "", "wallpaper": true, "starter": s.id, "community": look, "localWallpaper": { "path": walls.join(s.walls.last().unwrap()) } });
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(file_of(s.name), e.to_string()).unwrap();
            let (home, _) = crate::profshot::shared_pictures(Some(s.name), "DP-1", 1920, 1080, true).unwrap();
            std::fs::write(to.join(format!("{}.png", s.id)), home).unwrap();
            let _ = std::fs::remove_file(file_of(s.name));
        }
    }
}
