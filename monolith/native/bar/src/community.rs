// Keep downloaded files distinct from full profiles. Validate again at switch time.
use super::*;
#[path = "share_preview.rs"]
pub mod preview;

fn catalog() -> &'static Value {
    static RULES: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    RULES.get_or_init(|| serde_json::from_str(include_str!("community.json")).unwrap())
}

fn project(rule: &Value, v: &Value) -> Option<Value> {
    if rule["family"] == true {
        let name = v.as_str()?;
        return (name.len() <= 80
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c)))
        .then(|| v.clone());
    }
    if let Some(colors) = rule["colors"].as_array() {
        let name = v.as_str()?;
        return (colors.contains(v)
            || (name.len() == 7
                && name.starts_with('#')
                && name[1..].bytes().all(|c| c.is_ascii_hexdigit())))
        .then(|| v.clone());
    }
    if let Some(_item) = rule["items"].as_object() {
        let rows = v.as_array()?;
        if rows.len() > 32 {
            return None;
        }
        let mut out = vec![];
        let mut pixels = 0.;
        for row in rows {
            let Some(mut clean) = project(&rule["items"], row) else {
                continue;
            };
            if clean.get("type").is_none() {
                continue;
            }
            // Missing dimensions use the same default size as the renderer.
            for axis in ["x", "y"] {
                if clean.get(axis).is_none() {
                    clean[axis] = json!(0);
                }
            }
            if clean.get("w").is_none() || clean.get("h").is_none() {
                clean.as_object_mut()?.remove("w");
                clean.as_object_mut()?.remove("h");
                pixels += 500_000.;
            } else {
                pixels += clean["w"].as_f64()? * clean["h"].as_f64()?;
            }
            if pixels > 8_000_000. {
                return None;
            }
            clean["id"] = json!(format!("community-{}", out.len()));
            out.push(clean);
        }
        return (rows.is_empty() || !out.is_empty()).then_some(Value::Array(out));
    }
    if let Some(zones) = rule["zones"].as_array() {
        let mut out = json!({});
        let mut count = 0;
        for zone in zones {
            let key = zone.as_str()?;
            if let Some(list) = v[key].as_array() {
                let mut a = vec![];
                for m in list {
                    let s = m.as_str()?;
                    let (base, num) = s.split_once('#').unwrap_or((s, "1"));
                    if !rule["names"].as_array()?.iter().any(|x| x == base)
                        || !matches!(num, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
                    {
                        continue;
                    }
                    count += 1;
                    if count > 48 {
                        return None;
                    }
                    a.push(m.clone());
                }
                out[key] = Value::Array(a);
            }
        }
        return (count > 0).then_some(out);
    }
    if let Some(fields) = rule.as_object() {
        let mut out = json!({});
        for (k, r) in fields {
            if let Some(x) = v.get(k).and_then(|x| project(r, x)) {
                out[k] = x
            }
        }
        return (!out.as_object()?.is_empty()).then_some(out);
    }
    let ok = if rule.is_boolean() {
        v.is_boolean()
    } else if rule[0].is_number() {
        let x = v.as_f64()?;
        x >= rule[0].as_f64()? && x <= rule[1].as_f64()?
    } else {
        rule.as_array()?.contains(v)
    };
    ok.then(|| v.clone())
}

fn wallpaper_png(value: &Value) -> Option<Vec<u8>> {
    use base64::Engine;
    let s = value.as_str()?;
    if s.len() > 349528 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
    if !(25..=262144).contains(&bytes.len())
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WEBP"
        || !matches!(&bytes[12..16], b"VP8 " | b"VP8L")
    {
        return None;
    }
    let n = u32::from_le_bytes(bytes[16..20].try_into().ok()?) as usize;
    if n + n % 2 + 20 != bytes.len()
        || u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize + 8 != bytes.len()
    {
        return None;
    }
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = dec.dimensions();
    if !(100..=1920).contains(&w)
        || !(100..=1920).contains(&h)
        || w * h > 2073600
        || dec.is_animated()
    {
        return None;
    }
    let mut data = vec![0; dec.output_buffer_size()?];
    dec.read_image(&mut data).ok()?;
    let mut pix = tiny_skia::Pixmap::new(w, h)?;
    for (dst, src) in pix
        .data_mut()
        .chunks_exact_mut(4)
        .zip(data.chunks_exact(if dec.has_alpha() { 4 } else { 3 }))
    {
        dst[..3].copy_from_slice(&src[..3]);
        dst[3] = 255;
    }
    pix.encode_png().ok()
}

fn validate(data: &Value) -> Result<(), String> {
    let rules = catalog();
    let fields = data.as_object().ok_or("Missing theme settings")?;
    if fields.is_empty() {
        return Err("Empty theme".into());
    }
    for (key, value) in fields {
        let valid = match &rules[key] {
            Value::Object(_) => project(&rules[key], value).as_ref() == Some(value),
            Value::Bool(_) => value.is_boolean(),
            Value::Array(a) if a[0].is_number() => value.as_f64().is_some_and(|x| {
                x >= a[0].as_f64().unwrap()
                    && x <= a[1].as_f64().unwrap()
                    && (matches!(
                        key.as_str(),
                        "theme.panelOpacity" | "bar.opacity" | "dock.opacity"
                    ) || value.is_u64())
            }),
            Value::Array(a) => a.contains(value),
            _ => false,
        };
        if !valid {
            return Err("Unsupported theme setting. Check for a newer Monolith release.".into());
        }
    }
    Ok(())
}

// A saved profile can contain local paths, command settings and personal data.
// Only the catalog values below are allowed in the portable file.
fn portable_settings(entry: &Value) -> Result<Value, String> {
    if let Some(fields) = entry.get("community") {
        validate(fields)?;
        return Ok(fields.clone());
    }
    let rules = catalog();
    let mut fields = json!({});
    for key in rules.as_object().unwrap().keys() {
        if let Some(value) = get_path(&entry["data"], key) {
            if rules[key].is_object() {
                if let Some(clean) = project(&rules[key], value) {
                    fields[key] = clean;
                }
                continue;
            }
            if validate(&json!({(key):value})).is_ok() {
                fields[key] = value.clone();
            }
        }
    }
    validate(&fields)?;
    Ok(fields)
}

pub fn export(name: &str, path: &str) -> Result<(), String> {
    let source = list()
        .into_iter()
        .find(|(n, _)| n == name)
        .ok_or("Profile not found")?
        .1;
    let entry: Value = std::fs::read_to_string(source)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or("Could not read the profile")?;
    let fields = portable_settings(&entry)?;
    let out = json!({"name":"My theme","format":"monolith-theme-v1","settings":fields});
    let target = std::path::Path::new(path);
    if target.extension().and_then(|s| s.to_str()) != Some("monolith-theme") {
        return Err("Keep the .monolith-theme extension".into());
    }
    if !write_whole(target, &out.to_string()) {
        return Err("Could not save your theme".into());
    }
    Ok(())
}

#[test]
fn export_is_visual_only() {
    let entry = json!({"files":{"shortcuts":"private"},"data":{"theme":{"radius":12,"font":"Local"},"weather":{"location":"private"},"bar":{"height":42}}});
    assert_eq!(
        portable_settings(&entry).unwrap(),
        json!({"theme.radius":12,"bar.height":42})
    );
}

const PROFILE_LIMIT: u64 = 2 * 1024 * 1024;

pub(super) fn read_json(path: &str, limit: u64) -> Result<Value, String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| "Cannot open file. Choose a regular file.")?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= limit)
    {
        return Err(format!("Choose a regular file up to {} KiB", limit / 1024));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read file")?;
    if bytes.len() as u64 > limit {
        return Err("File too large".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid Monolith JSON".into())
}

fn shared_fields(v: &Value) -> Result<Value, String> {
    let obj = v.as_object().ok_or("Invalid profile")?;
    if let Some(format) = v.get("format") {
        if format != "monolith-theme-v1" || obj.len() != 3 || !obj.contains_key("name") {
            return Err("Invalid community theme".into());
        }
        validate(&v["settings"])?;
        return Ok(v["settings"].clone());
    }
    if !v["data"].is_object()
        || v.get("monolith").is_some_and(|m| m != "profile")
        || obj.keys().any(|k| {
            !matches!(
                k.as_str(),
                "monolith"
                    | "data"
                    | "name"
                    | "saved"
                    | "wallpaper"
                    | "wallpaperWebp"
                    | "community"
            )
        })
    {
        return Err("Choose a shared profile, not a backup or full configuration".into());
    }
    if let Some(fields) = v.get("community") {
        validate(fields)?;
        let mut nested = json!({});
        for (key, value) in fields.as_object().ok_or("Missing settings")? {
            set_path(&mut nested, key, value.clone());
        }
        if nested != v["data"] {
            return Err("Community settings and profile disagree".into());
        }
        return Ok(fields.clone());
    }
    // Older shared profiles contain many more groups. Never persist the input object.
    portable_settings(v)
}

pub fn import(path: &str) -> Result<String, String> {
    let limit = match std::path::Path::new(path)
        .extension()
        .and_then(|v| v.to_str())
    {
        Some("json") => PROFILE_LIMIT,
        Some("monolith-theme") => 32768,
        _ => return Err("Choose a .json or .monolith-theme file".into()),
    };
    let v = read_json(path, limit)?;
    let name = store_theme(&v, None)?;
    Ok(format!("Added {name}. Switch to it in Profiles & backup."))
}

fn store_theme(v: &Value, gallery_id: Option<&str>) -> Result<String, String> {
    let fields = shared_fields(v)?;
    let title = v["name"].as_str().unwrap_or("").trim();
    if title.is_empty()
        || title.chars().count() > 48
        || !title
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c))
    {
        return Err("Choose a profile with a short, plain name".into());
    }
    let base = format!("Community - {title}");
    let mut entry = json!({"saved":now_text(), "wallpaper":false, "community":fields});
    if let Some(img) = v.get("wallpaperWebp") {
        if v.get("community").is_none() || wallpaper_png(img).is_none() {
            return Err("Invalid community wallpaper".into());
        }
        entry["wallpaperWebp"] = img.clone();
        entry["wallpaper"] = json!(true);
    }
    // (Open the same revision again with its own local arrangement.)
    for (existing, path) in list() {
        let Some(saved) = std::fs::read(path).ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        let same_source = match gallery_id {
            Some(id) => saved["galleryId"] == id,
            None => saved.get("galleryId").is_none() && (existing == base
                || existing.strip_prefix(&base).and_then(|s| s.strip_prefix(' '))
                    .is_some_and(|s| s.parse::<u32>().is_ok())),
        };
        if same_source && saved["community"] == fields
            && saved.get("wallpaperWebp") == entry.get("wallpaperWebp") {
            return Ok(existing);
        }
    }
    let name = unused(&base)?;
    entry["name"] = json!(name);
    if let Some(id) = gallery_id { entry["galleryId"] = json!(id); }
    if !write_whole(&file_of(&name), &entry.to_string()) {
        return Err("Cannot save theme".into());
    }
    Ok(name)
}

fn unused(base: &str) -> Result<String, String> {
    let names = list();
    for i in 1..=1000 {
        let name = if i == 1 {
            base.into()
        } else {
            format!("{base} {i}")
        };
        if !file_of(&name).try_exists().unwrap_or(true) && !names.iter().any(|(n, _)| n == &name) {
            return Ok(name);
        }
    }
    Err("Too many profiles with the same name".into())
}

// Keep connector names on the recipient's machine. The gallery never supplies one.
pub(crate) fn widget_output(current: &Value) -> Option<String> {
    let mut counts = std::collections::BTreeMap::new();
    for row in current["widgets"]["items"].as_array()? {
        if let Some(name) = row["screen"].as_str().filter(|s| !s.is_empty()) {
            *counts.entry(name).or_insert(0usize) += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(s, _)| s.to_owned())
}

#[test]
fn widget_output_is_local() {
    let current =
        json!({"widgets":{"items":[{"screen":"DP-2"},{"screen":"DP-1"},{"screen":"DP-1"}]}});
    assert_eq!(widget_output(&current).as_deref(), Some("DP-1"));
    assert_eq!(
        widget_output(&json!({"widgets":{"items":[{"type":"clock"}]}})),
        None
    );
}

// (A picker choice belongs to the installed theme. Never take a path from a download.)
pub(crate) fn remember_wallpaper(profile: &Value) -> bool {
    let Some(name) = profile.as_str().filter(|n| n.starts_with("Community - ")) else {
        return true;
    };
    let path = file_of(name);
    let Some(mut entry) = std::fs::read(&path).ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return false };
    if entry["name"] != name || !entry["community"].is_object() || entry.get("wallpaperWebp").is_some() {
        return true;
    }
    let Ok(current) = settings_now() else { return false };
    if &current["profile"]["current"] != profile { return false; }
    let wall = &current["wallpaper"];
    entry["localWallpaper"] = json!({"path":wall["path"], "screens":wall["screens"]});
    entry["wallpaper"] = json!(true);
    write_whole(&path, &entry.to_string())
}

// (Read geometry saved by older shells.)
fn restore_positions(next: &mut Value, key: &str, saved: &Value) {
    let Some(positions) = saved[key].as_object().filter(|p| !p.is_empty()) else {
        return;
    };
    let group = if key == "lock.items" {
        "lock"
    } else {
        "widgets"
    };
    let Some(rows) = next[group]["items"].as_array_mut() else {
        return;
    };
    for row in rows {
        let Some(pos) = row["id"].as_str().and_then(|id| positions.get(id)) else {
            continue;
        };
        for field in ["x", "y", "w", "h", "dh"] {
            if let Some(x) = project(&catalog()[key]["items"][field], &pos[field]) {
                row[field] = x;
            }
        }
        if let Some(sc) = pos["screen"].as_str().filter(|s| s.len() <= 128) {
            row["screen"] = json!(sc);
        }
    }
}

// A gallery preset can be appearance-only. Older exports sometimes encode an
// absent layout as [] instead of leaving it out. Neither should clear a desktop.
fn shared_layout<'a>(fields: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    fields.get(key)?.as_array().filter(|rows| !rows.is_empty())
}

pub(super) fn switch(
    name: &str,
    data: &Value,
    wall: Option<&Value>,
    entry: &Value,
) -> Result<String, String> {
    validate(data)?;
    let mut next = settings_now()?;
    let previous_output = widget_output(&next);
    let mut applied = None;
    for (key, value) in data.as_object().unwrap() {
        // Widget visibility is local. Legacy themes used a boolean where
        // Monolith stores a map of per-widget preferences.
        if matches!(
            key.as_str(),
            "widgets.items" | "widgets.hidden" | "lock.items"
        ) {
            continue;
        }
        set_path(&mut next, key, value.clone());
    }
    for key in ["widgets.items", "lock.items"] {
        let lock = key == "lock.items";
        if let Some(rows) = entry["localLayouts"][key].as_array() {
            set_path(&mut next, key, Value::Array(rows.clone()));
            if lock {
                set_path(&mut next, "lock.perScreen", json!(entry["localLayouts"]["lock.perScreen"] == true));
            } else {
                applied = Some(rows.len());
            }
            continue;
        }
        let Some(rows) = shared_layout(data, key) else {
            continue;
        };
        let mut candidate = json!({});
        set_path(&mut candidate, key, Value::Array(rows.clone()));
        if !lock {
            if let Some(output) = crate::prefs::main_screen().or_else(|| previous_output.clone()) {
                for row in candidate["widgets"]["items"].as_array_mut().unwrap() {
                    row["screen"] = json!(output);
                }
            }
        }
        restore_positions(&mut candidate, key, &entry["localPositions"]);
        let items = get_path(&candidate, key).unwrap();
        // Validate the effective layout with the renderer before replacing
        // anything, including after applying local position overrides.
        let visible = crate::widgets::from_items(items, lock);
        if visible.is_empty() {
            continue;
        }
        set_path(&mut next, key, items.clone());
        if lock {
            set_path(&mut next, "lock.perScreen", json!(false));
            drop_path(&mut next, "lock.passwordScreen");
        } else {
            applied = Some(visible.len());
        }
    }
    let mut wall_note = "";
    if let Some(img) = wall {
        let png = wallpaper_png(img).ok_or("Invalid community wallpaper")?;
        let path = dir()
            .join("wallpapers")
            .join(format!("{:x}.png", md5::compute(&png)));
        if !crate::secure::write_private(&path, &png) {
            return Err("Cannot save wallpaper".into());
        }
        set_path(&mut next, "wallpaper.path", json!(path));
        drop_path(&mut next, "wallpaper.screens");
        set_path(&mut next, "wallpaper.playlist.on", json!(false));
    } else {
        let local = &entry["localWallpaper"];
        let usable = |v: &Value| v.as_str().is_some_and(|s| std::path::Path::new(s).is_file());
        let mut screens = local["screens"].as_object().cloned().unwrap_or_default();
        screens.retain(|_, v| usable(v));
        if usable(&local["path"]) || !screens.is_empty() {
            if usable(&local["path"]) {
                set_path(&mut next, "wallpaper.path", local["path"].clone());
            }
            set_path(&mut next, "wallpaper.screens", Value::Object(screens));
            set_path(&mut next, "wallpaper.playlist.on", json!(false));
        } else if local.is_object() {
            wall_note = " Saved wallpaper missing. Choose another in Wallpapers.";
        } else {
            wall_note = " No wallpaper shared. Pick one in Wallpapers to save it for this theme.";
        }
    }
    set_path(&mut next, "profile.current", name.into());
    let backup = unused("Before community theme")?;
    save_as(&backup, true, false)?;
    if !crate::settings::replace_all(&next) {
        return Err("Cannot write settings".into());
    }
    let layout = match applied {
        None => "No desktop layout shared. Your widgets were kept.".to_string(),
        Some(count) => format!("Desktop widgets applied: {count}."),
    };
    Ok(format!("{layout}{wall_note} Previous look saved as {backup}"))
}

#[test]
fn accepts_only_known_appearance_values() {
    assert!(validate(&json!({"theme.palette":"Obsidian","theme.style":"fjord","bar.height":42,"dock.opacity":0.8})).is_ok());
    for bad in [
        json!({}),
        json!({"bar.height":41.2}),
        json!({"theme.radius":900}),
        json!({"theme.palette":"unlisted"}),
        json!({"weather.location":"private"}),
        json!({"theme.blur":1}),
        json!({"files":{}}),
    ] {
        assert!(validate(&bad).is_err());
    }
}

#[test]
fn theme_round_trip_in_temporary_home() {
    // Use a subprocess so HOME is never changed for other tests or the running desktop.
    let key = "MONOLITH_COMMUNITY_FIXTURE";
    if std::env::var_os(key).is_none() {
        let home =
            std::env::temp_dir().join(format!("monolith-gallery-test-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "profiles::community::theme_round_trip_in_temporary_home",
            ])
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env(key, "1")
            .status()
            .unwrap();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(status.success());
        return;
    }
    assert!(
        std::env::var("HOME").unwrap().starts_with(
            &std::env::temp_dir()
                .join("monolith-gallery-test-")
                .to_string_lossy()
                .to_string()
        )
    );
    let initial = json!({"wallpaper":{"path":"wall.jpg"},"theme":{"radius":9,"font":"Local"},"weather":{"location":"local"}});
    assert!(crate::settings::replace_all(&initial));
    let path = format!("{}/sky.monolith-theme", home());
    std::fs::write(&path, r#"{"format":"monolith-theme-v1","name":"Sky","settings":{"theme.radius":21,"theme.style":"fjord"}}"#).unwrap();
    let invalid = format!("{}/invalid.monolith-theme", home());
    std::fs::write(
        &invalid,
        r#"{"format":"monolith-theme-v1","name":"Sky","settings":{"theme.radius":21},"files":{}}"#,
    )
    .unwrap();
    assert!(import(&invalid).is_err());
    assert!(list().is_empty());
    import(&path).unwrap();
    assert_eq!(settings_now().unwrap(), initial);
    apply("Community - Sky").unwrap();
    let next = settings_now().unwrap();
    assert_eq!(next["theme"]["radius"], 21);
    assert_eq!(next["theme"]["font"], "Local");
    assert_eq!(next["weather"], initial["weather"]);
    assert_eq!(next["wallpaper"], initial["wallpaper"]);
    apply("Before community theme").unwrap();
    let shared = format!("{}/cloud.monolith.json", home());
    let profile = json!({"monolith":"profile","name":"Cloud","wallpaper":false,
        "data":{"bar":{"height":42}},"community":{"bar.height":42}});
    std::fs::write(&shared, profile.to_string()).unwrap();
    assert!(import_from(&shared).is_err());
    share_in(&shared).unwrap();
    apply("Community - Cloud").unwrap();
    assert_eq!(settings_now().unwrap()["bar"]["height"], 42);
    assert_eq!(settings_now().unwrap()["wallpaper"], initial["wallpaper"]);
    assert_eq!(settings_now().unwrap()["theme"], initial["theme"]);
    // (A preset with no image can have its own wallpaper on this computer.)
    let first = std::path::PathBuf::from(home()).join("first.png");
    let second = first.with_file_name("second.png");
    for path in [&first, &second] {
        tiny_skia::Pixmap::new(120, 120).unwrap().save_png(path).unwrap();
    }
    assert!(crate::wallpick::set(&first));
    assert!(crate::wallpick::set_for("DP-2", second.to_str().unwrap()));
    for _ in 0..3 {
        apply("Before community theme").unwrap();
        assert_eq!(crate::wall::path_for("DP-1").unwrap(), std::path::PathBuf::from("wall.jpg"));
        apply("Community - Cloud").unwrap();
        assert_eq!(crate::wall::path_for("DP-1").as_ref(), Some(&first));
        assert_eq!(crate::wall::path_for("DP-2").as_ref(), Some(&second));
    }
    let entry: Value = serde_json::from_slice(&std::fs::read(file_of("Community - Cloud")).unwrap()).unwrap();
    assert_eq!(portable_settings(&entry).unwrap(), profile["community"]);
    let mut untrusted = profile.clone();
    untrusted["localWallpaper"] = json!({"path":first});
    assert!(shared_fields(&untrusted).is_err());
    assert!(crate::wallpick::set(&second));
    apply("Before community theme").unwrap();
    apply("Community - Cloud").unwrap();
    assert_eq!(crate::wall::path_for("DP-1").as_ref(), Some(&second));
    assert!(settings_now().unwrap()["wallpaper"]["screens"].as_object().unwrap().is_empty());
    assert!(crate::settings::replace_all(&initial));
    let id = "01234567-89ab-cdef-0123-456789abcdef";
    let rows = json!([{"type":"date","id":"community-0","x":0.1,"y":0.2}]);
    let preset = json!({"name":"Positions","data":{"widgets":{"items":rows}},"community":{"widgets.items":rows}});
    let installed = store_theme(&preset, Some(id)).unwrap();
    apply(&installed).unwrap();
    let moved = json!({"type":"date","id":"community-0","x":0.63,"y":0.41,"screen":"DP-1"});
    let mut editor =
        crate::widedit::Edit::new(vec![("DP-1".into(), (2560., 1440.))], "DP-1".into(), false);
    editor.items[0] = moved.clone();
    editor.changed = true;
    assert!(editor.save());
    apply("Before community theme").unwrap();
    assert_eq!(store_theme(&preset, Some(id)).unwrap(), installed);
    apply(&installed).unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"], json!([moved]));
    apply("Community - Cloud").unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"], json!([moved]));
    if let Ok(path) = std::env::var("MONOLITH_LAYOUT_FIXTURE") {
        share_in(&path).unwrap();
        apply("Community - Layout").unwrap();
        let actual = settings_now().unwrap();
        assert_eq!(actual["widgets"]["items"][0]["face"], "material");
        let desktop = crate::widgets::load();
        assert_eq!(desktop.len(), 3);
        assert_eq!(desktop[1].kind, "visualizer");
        assert_eq!(desktop[2].kind, "date");
        assert_eq!(crate::widgets::load_lock().0[0].kind, "clock");
        assert_eq!(actual["lock"]["items"][0]["opts"]["font"], "Inter");
        assert_eq!(actual["bar"]["modules"]["right"][0], "power#2");
        let bytes = std::fs::read(actual["wallpaper"]["path"].as_str().unwrap()).unwrap();
        assert!(tiny_skia::Pixmap::decode_png(&bytes).is_ok());
        apply("Before community theme 2").unwrap();
    }
    if let Ok(path) = std::env::var("MONOLITH_TEST_PROFILE") {
        share_in(&path).unwrap();
        apply("Community - Night").unwrap();
        let actual = settings_now().unwrap();
        assert_eq!(actual["theme"]["palette"], "Obsidian");
        assert_eq!(actual["bar"]["height"], 39);
        assert_eq!(actual["weather"], initial["weather"]);
        assert_eq!(actual["wallpaper"], initial["wallpaper"]);
    }
    let original = json!({"widgets":{"hidden":{"clock":true},"items":[moved]},
        "lock":{"items":[{"id":"local","type":"clock"}],"perScreen":true,"passwordScreen":"DP-1"}});
    assert!(crate::settings::replace_all(&original));
    let clear = json!({"name":"Empty","monolith":"profile",
        "data":{"bar":{"height":34},"widgets":{"items":[],"hidden":true},"lock":{"items":[]}},
        "community":{"bar.height":34,"widgets.items":[],"widgets.hidden":true,"lock.items":[]}});
    std::fs::write(&shared, clear.to_string()).unwrap();
    share_in(&shared).unwrap();
    assert_eq!(store_theme(&clear, None).unwrap(), "Community - Empty");
    let direct = store_theme(&clear, Some(id)).unwrap();
    for name in ["Community - Empty", &direct] {
        assert!(apply(name).unwrap().contains("widgets were kept"));
        let after = settings_now().unwrap();
        assert_eq!(after["widgets"], original["widgets"]);
        assert_eq!(after["lock"], original["lock"]);
        assert_eq!(after["bar"]["height"], 34);
    }
    switch(
        "Local overrides",
        &preset["community"],
        None,
        &json!({"localPositions":{"widgets.items":{}}}),
    )
    .unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"][0]["x"], 0.1);
    assert!(crate::settings::replace_all(&original));
    // (A drag belongs to this preset, even when both use the same widget ID.)
    let screens = vec![("DP-1".into(), (2560., 1440.)), ("DP-2".into(), (1920., 1080.))];
    save("Left", true).unwrap();
    save("Right", true).unwrap();
    let mut edit = crate::widedit::Edit::new(screens.clone(), "DP-1".into(), false);
    edit.drag = Some(crate::widedit::Drag::Move { i: 0, dx: 0., dy: 0. });
    edit.motion("DP-2", 240., 360.);
    edit.release("DP-2", false);
    assert!(edit.save());
    let right = settings_now().unwrap()["widgets"]["items"].clone();
    assert_eq!(right[0]["screen"], "DP-2");
    for _ in 0..3 {
        apply("Left").unwrap();
        assert_eq!(settings_now().unwrap()["widgets"]["items"], original["widgets"]["items"]);
        apply("Right").unwrap();
        assert_eq!(settings_now().unwrap()["widgets"]["items"], right);
    }
    apply(&direct).unwrap();
    let mut edit = crate::widedit::Edit::new(screens.clone(), "DP-2".into(), false);
    edit.add("clock", "DP-2", Some((320., 120.)));
    assert!(edit.save());
    let mine = settings_now().unwrap()["widgets"]["items"].clone();
    apply("Left").unwrap();
    apply(&direct).unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"], mine);
    assert_eq!(crate::widgets::load().len(), 2);
    let mut untrusted = clear.clone();
    untrusted["localLayouts"] = json!({"widgets.items":mine});
    assert!(shared_fields(&untrusted).is_err());
    let saved: Value = serde_json::from_slice(&std::fs::read(file_of(&direct)).unwrap()).unwrap();
    assert_eq!(portable_settings(&saved).unwrap(), clear["community"]);
    assert_eq!(store_theme(&clear, Some(id)).unwrap(), direct);
    edit.items[0]["x"] = json!(0.9);
    edit.changed = true;
    apply("Left").unwrap();
    assert!(!edit.save());
    assert_eq!(settings_now().unwrap()["widgets"], original["widgets"]);
}

#[test]
fn shared_json_is_rebuilt_from_catalog_values() {
    let mut v = json!({"name":"Night","monolith":"profile","wallpaper":false,
        "data":{"bar":{"height":42},"theme":{"blur":true}},
        "community":{"bar.height":42,"theme.blur":true}});
    assert_eq!(shared_fields(&v).unwrap(), v["community"]);
    v["data"]["bar"]["height"] = json!(52);
    assert!(shared_fields(&v).is_err());
    v.as_object_mut().unwrap().remove("community");
    v["data"]["weather"] = json!({"location":"private"});
    v["data"]["wallpaper"] = json!({"path":"local"});
    assert_eq!(
        shared_fields(&v).unwrap(),
        json!({"bar.height":52,"theme.blur":true})
    );
    v["files"] = json!({});
    assert!(shared_fields(&v).is_err());
    v.as_object_mut().unwrap().remove("files");
    v["monolith"] = json!("backup");
    assert!(shared_fields(&v).is_err());
}

#[test]
fn bounded_regular_json_only() {
    let dir = std::env::temp_dir().join(format!("monolith-import-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("theme.json");
    std::fs::write(&path, b"{}").unwrap();
    assert!(read_json(path.to_str().unwrap(), 2).is_ok());
    assert!(read_json(path.to_str().unwrap(), 1).is_err());
    let link = dir.join("link.json");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(read_json(link.to_str().unwrap(), 2).is_err());
    assert!(read_json(dir.to_str().unwrap(), 8192).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

fn direct_id(uri: &str) -> Option<&str> {
    let id = uri.strip_prefix("monolith://install/")?;
    (id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                matches!(b,b'0'..=b'9'|b'a'..=b'f')
            }
        }))
    .then_some(id)
}

fn direct(uri: &str) -> Result<(), String> {
    let id = direct_id(uri).ok_or("Invalid Monolith theme link.")?;
    const SITE: &str = "https://monolith-shell.apollonkapa.workers.dev";
    let url = format!("{SITE}/api/themes/{id}");
    let result = std::process::Command::new("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "20",
            "--max-filesize",
            "524288",
        ])
        .arg(format!("{url}/direct"))
        .output()
        .map_err(|_| "Install curl to use Direct.")?;
    if !result.status.success() || result.stdout.len() > 524288 {
        return Err("Theme unavailable. Check your connection or use Download theme.".into());
    }
    let v: Value =
        serde_json::from_slice(&result.stdout).map_err(|_| "Invalid gallery response.")?;
    if v.get("community").is_none() {
        return Err("Missing community theme.".into());
    }
    shared_fields(&v)?;
    let title = v["name"].as_str().ok_or("Missing theme name.")?;
    if title.is_empty()
        || title.chars().count() > 48
        || !title
            .chars()
            .all(|c| c.is_alphanumeric() || " _-".contains(c))
    {
        return Err("Invalid theme name.".into());
    }
    let wall = if v.get("wallpaperWebp").is_some() {
        "The shared wallpaper will replace yours."
    } else {
        "No wallpaper shared. Monolith will use your saved wallpaper for this theme, or keep the current one. Pick one in Wallpapers to save it."
    };
    let layout = shared_layout(&v["community"], "widgets.items");
    let description = match layout {
        None => {
            "No shared desktop layout. Your saved arrangement for this theme takes priority, otherwise your current widgets stay in place."
                .to_string()
        }
        Some(items) => format!(
            "This theme includes {} desktop widgets. Your saved arrangement for this theme takes priority.",
            items.len()
        ),
    };
    let mut dialog = std::process::Command::new("zenity");
    dialog.args([
        "--question",
        "--no-markup",
        "--default-cancel",
        "--title=Monolith Community",
    ]);
    let answer=dialog.args(["--ok-label=Switch theme","--cancel-label=Cancel","--text"])
        .arg(format!("Switch to “{title}”?\n\n{description}\n{wall}\nYour current look will be saved in Profiles & backup."))
        .status().map_err(|_|"Install Zenity or use Download theme.")?;
    if !answer.success() {
        return Ok(());
    }
    let name = store_theme(&v, Some(id))?;
    let message = apply(&name)?;
    let _ = std::process::Command::new("notify-send")
        .args(["Monolith", &message])
        .status();
    let _ = std::process::Command::new("curl")
        .args([
            "-q",
            "-fs",
            "--proto",
            "=https",
            "--max-time",
            "5",
            "-X",
            "POST",
            "-H",
            "X-Monolith: gallery",
            "-H",
            &format!("Origin: {SITE}"),
        ])
        .arg(format!("{url}/download"))
        .output();
    Ok(())
}

pub fn install_link(uri: &str) -> bool {
    if let Err(message) = direct(uri) {
        eprintln!("{message}");
        let _ = std::process::Command::new("notify-send")
            .args(["Monolith", &message])
            .status();
        return false;
    }
    true
}

#[test]
fn direct_links_only_accept_gallery_ids() {
    let id = "01234567-89ab-cdef-0123-456789abcdef";
    let link = format!("monolith://install/{id}");
    assert_eq!(direct_id(&link), Some(id));
    for invalid in [
        format!("{link}?url=other"),
        format!("{link}/extra"),
        format!("https://install/{id}"),
        link.replace("0123", "../."),
    ] {
        assert!(direct_id(&invalid).is_none())
    }
}
