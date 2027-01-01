// Keep downloaded files distinct from full profiles. Validate again at switch time.
use super::*;
use base64::Engine;
#[path = "share_preview.rs"]
pub mod preview;
#[cfg(test)]
#[path = "community_rules.rs"]
mod rules;
#[path = "community_fit.rs"]
pub mod fit;
#[path = "community_content.rs"]
pub mod content;
#[path = "community_share.rs"]
pub mod share;
#[path = "community_apply.rs"]
mod put;
pub(crate) use put::{make, settle, stamp, tell, unmade, windows_back};
#[cfg(test)]
pub(super) use put::go_back;
pub(super) use put::switch;

fn catalog() -> &'static Value {
    static RULES: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    RULES.get_or_init(|| serde_json::from_str(include_str!("community.json")).unwrap())
}

/// a value as the rule lets it in (None: it doesn't). The same rules, read the same way, are the
/// site's (preset.mjs): a switch, a range, a closed list, a colour, a family's plain name, or a
/// group of those. Nothing else gets through, so a file from the web can't bring a text, a path, a
/// command or an address in
pub(crate) fn project(rule: &Value, v: &Value) -> Option<Value> { shaped(rule, v, false) }

/// 24 and 24.0 are one number
fn same(a: &Value, b: &Value) -> bool { a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| x == y) }
fn hex(t: &str) -> bool { matches!(t.len(), 7 | 9) && t.starts_with('#') && t[1..].bytes().all(|c| c.is_ascii_hexdigit()) }
/// a key of a list by name: a menu, a colour's part ("role"), a colour theme ("name"), a bar's module
fn key_ok(kind: &str, k: &str) -> bool {
    let plain = |extra: &str| k.len() <= 48 && k.starts_with(|c: char| c.is_ascii_alphanumeric()) && k.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c));
    match kind { "role" => plain("_"), "module" => plain("#"), "name" => plain(" :_-"), _ => false }
}

/// `fit`: your own settings on their way out: a number past the range goes in at its end
fn shaped(rule: &Value, v: &Value, fit: bool) -> Option<Value> {
    if let Some(r) = rule.get("old") { return shaped(r, v, fit); }
    if rule["family"] == true {
        let name = v.as_str()?;
        return (name.len() <= 80
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c)))
        .then(|| v.clone());
    }
    if let Some(colors) = rule["colors"].as_array() {
        return (colors.contains(v) || hex(v.as_str()?)).then(|| v.clone());
    }
    if let Some(n) = rule["swatches"].as_u64() {
        let t = v.as_str().filter(|t| t.len() <= 80)?;
        let l: Vec<&str> = t.split([' ', ',']).filter(|w| !w.is_empty()).collect();
        return (!l.is_empty() && l.len() as u64 <= n && l.iter().all(|c| hex(c))).then(|| v.clone());
    }
    if let Some(l) = rule["one"].as_array() { return l.iter().any(|x| same(x, v)).then(|| v.clone()); }
    if let Some(l) = rule["any"].as_array() { return l.iter().find_map(|r| shaped(r, v, false)).or_else(|| fit.then(|| l.iter().find_map(|r| shaped(r, v, true))).flatten()); }
    if rule["items"].is_object() { return items(&rule["items"], v, fit); }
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
    if let Some(names) = rule["list"].as_array() {
        let l: Vec<Value> = v.as_array()?.iter().filter(|x| names.contains(x)).cloned().collect();
        return (l.len() as u64 <= rule["max"].as_u64()?).then_some(Value::Array(l));
    }
    if let Some(r) = rule.get("each") {
        let l: Vec<Value> = v.as_array()?.iter().filter_map(|x| shaped(r, x, fit)).collect();
        return (l.len() as u64 <= rule["max"].as_u64()?).then_some(Value::Array(l));
    }
    if let Some(r) = rule.get("map") {
        let kind = rule["key"].as_str()?;
        let o: serde_json::Map<String, Value> = v.as_object()?.iter().filter(|(k, _)| key_ok(kind, k)).filter_map(|(k, x)| Some((k.clone(), shaped(r, x, fit)?))).collect();
        return (!o.is_empty() && o.len() as u64 <= rule["max"].as_u64()?).then_some(Value::Object(o));
    }
    if let Some(fields) = rule.as_object() {
        let mut out = json!({});
        for (k, r) in fields {
            if let Some(x) = v.get(k).and_then(|x| shaped(r, x, fit)) {
                out[k] = x
            }
        }
        return (!out.as_object()?.is_empty()).then_some(out);
    }
    if rule.is_boolean() { return v.is_boolean().then(|| v.clone()); }
    if rule[0].is_number() {
        let (x, lo, hi) = (v.as_f64()?, rule[0].as_f64()?, rule[1].as_f64()?);
        if x >= lo && x <= hi { return Some(v.clone()); }
        return fit.then(|| if x < lo { rule[0].clone() } else { rule[1].clone() });
    }
    rule.as_array()?.contains(v).then(|| v.clone())
}

/// the widgets of a layout the rule lets in, each with its place in it
fn kept(rule: &Value, rows: &[Value], fit: bool) -> Vec<(usize, Value)> {
    rows.iter().enumerate().filter_map(|(i, r)| shaped(rule, r, fit).filter(|c| c.get("type").is_some()).map(|c| (i, c))).collect()
}

/// a layout's widgets: at most 64, no more of them than some screens' worth of picture, each under
/// a name of its own here
fn items(rule: &Value, v: &Value, fit: bool) -> Option<Value> {
    let rows = v.as_array()?;
    if rows.len() > 64 { return None; }
    let mut out = vec![];
    let mut pixels = 0.;
    for (_, mut clean) in kept(rule, rows, fit) {
        for axis in ["x", "y"] { if clean.get(axis).is_none() { clean[axis] = json!(0); } }
        // (no size of its own: the renderer's usual one)
        if clean.get("w").is_none() || clean.get("h").is_none() {
            clean.as_object_mut()?.remove("w");
            clean.as_object_mut()?.remove("h");
            pixels += 500_000.;
        } else {
            pixels += clean["w"].as_f64()? * clean["h"].as_f64()?;
        }
        if pixels > 32_000_000. { return None; }
        clean["id"] = json!(format!("community-{}", out.len()));
        out.push(clean);
    }
    (rows.is_empty() || !out.is_empty()).then_some(Value::Array(out))
}

/// the biggest a shared wallpaper is: its file, its long side, its pixels (4K; a row of the gallery's
/// database holds 2 MB, screenshots.mjs has the same numbers)
pub const WALL_BYTES: usize = 1_400_000;
pub const WALL_SIDE: u32 = 5120;
pub const WALL_AREA: u32 = 3840 * 2160;
/// a theme's settings as text
const SETTINGS_LIMIT: u64 = 98_304;

fn wallpaper_png(value: &Value) -> Option<Vec<u8>> {
    let s = value.as_str()?;
    if s.len() > WALL_BYTES.div_ceil(3) * 4 {
        return None;
    }
    wall_picture(&base64::engine::general_purpose::STANDARD.decode(s).ok()?)
}

/// a shared wallpaper's own bytes (a plain, still WebP within the limits) made the PNG it's kept as
fn wall_picture(bytes: &[u8]) -> Option<Vec<u8>> {
    if !(25..=WALL_BYTES).contains(&bytes.len())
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
    if !(100..=WALL_SIDE).contains(&w)
        || !(100..=WALL_SIDE).contains(&h)
        || w * h > WALL_AREA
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

/// word for a file made by a newer Monolith (or changed by hand)
const NEWER: &str = "This theme has settings this Monolith doesn't know. Check for a newer Monolith release.";

fn validate(data: &Value) -> Result<(), String> {
    let rules = catalog();
    let fields = data.as_object().ok_or("Missing theme settings")?;
    if fields.is_empty() {
        return Err("Empty theme".into());
    }
    for (key, value) in fields {
        if rules.get(key).and_then(|r| project(r, value)).as_ref() != Some(value) {
            return Err(crate::i18n::tr(NEWER).to_string());
        }
    }
    Ok(())
}

/// a theme with the whole look in it (made by 8.1.0 or later): what it doesn't name is as it comes
/// in Monolith. An older one names only part of a look, and leaves the rest as you have it
/// every setting a look can change (whole ones: `switch`)
pub(crate) fn look_keys() -> Vec<String> { catalog().as_object().unwrap().iter().filter(|(k, r)| !k.starts_with("look.") && r.get("old").is_none()).map(|(k, _)| k.clone()).collect() }
pub(crate) fn whole(fields: &Value) -> bool { fields["look.version"].as_u64() == Some(2) }

/// the look of a profile, as a shared theme carries it. A saved profile can have local paths,
/// commands and personal things in it: only what the list lets in goes, each value by its rule
pub(crate) fn portable_settings(entry: &Value) -> Result<Value, String> {
    if let Some(fields) = entry.get("community") {
        validate(fields)?;
        return Ok(fields.clone());
    }
    let mut data = entry["data"].clone();
    let screens = fit::screens_of(entry);
    fit::number_screens(&mut data, &screens);
    own_colours(&mut data);
    let mut fields = json!({});
    for (key, rule) in catalog().as_object().unwrap() {
        if rule.get("old").is_some() { continue; }
        let value = if key.starts_with("look.") { entry["look"].get(key) } else { get_path(&data, key) };
        if let Some(clean) = value.and_then(|v| shaped(rule, v, true)) { fields[key] = clean; }
    }
    if fields.as_object().unwrap().is_empty() { return Err("Empty theme".into()); }
    fields["look.version"] = json!(2);
    let sizes: Vec<Value> = screens.iter().take(8).filter(|s| s.1 >= 200 && s.2 >= 200).map(|s| json!({"w": s.1, "h": s.2})).collect();
    if !sizes.is_empty() { fields["look.screens"] = Value::Array(sizes); }
    if crate::prefs::desk_on(&data) { fields["look.desktopMode"] = json!(true); }
    if data["lock"]["perScreen"] == true {
        let at: Vec<Value> = screens.iter().take(8).enumerate().filter_map(|(i, s)| {
            let p = &data["lock"]["passwordAt"][s.0.replace('.', "_").as_str()];
            Some(json!({"x": p["x"].as_f64()?.clamp(0., 1.), "y": p["y"].as_f64()?.clamp(0., 1.), "on": i}))
        }).collect();
        if !at.is_empty() { fields["look.passwordAt"] = Value::Array(at); }
    }
    validate(&fields)?;
    Ok(fields)
}

/// the colours changed by hand, only those of the theme that's on (a look doesn't need the others)
fn own_colours(data: &mut Value) {
    let t = data["theme"].clone();
    let style = format!("style:{}", t["style"].as_str().unwrap_or("material"));
    let pick = t["palette"].as_str().unwrap_or("").to_string();
    for k in ["overrides", "adjust"] {
        if let Some(o) = data["theme"][k].as_object_mut() { o.retain(|n, _| *n == pick || *n == style || n == "wallpaper" || n.starts_with("wallpaper:")); }
    }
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
    let entry = json!({"files":{"shortcuts":"private"},"look":{"look.gaps":8,"look.border":true,"look.active":{"a":"#ff0000","b":"","angle":0}},
        "screens":[{"name":"DP-1","w":2560,"h":1440},{"name":"DP-2","w":1080,"h":1920}],
        "data":{"theme":{"radius":12,"font":"Local","palette":"Nord","overrides":{"Nord":{"accent":"#112233"},"Dracula":{"accent":"#445566"}}},"weather":{"location":"private"},"bar":{"height":42},
        "search":{"terminal":"private"},"wallpaper":{"path":"/home/private/a.png"},
        "widgets":{"items":[{"id":"x","type":"notes","face":"","x":0.1,"y":0.1,"w":300,"h":200,"dh":1440,"screen":"DP-2","opts":{"text":"private","opacity":0.5}}]}}});
    let out = portable_settings(&entry).unwrap();
    assert!(!out.to_string().contains("private") && !out.to_string().contains("DP-"), "{out}");
    for (k, v) in [("look.version", json!(2)), ("look.gaps", json!(8)), ("theme.radius", json!(12)), ("theme.font", json!("Local")), ("theme.overrides", json!({"Nord":{"accent":"#112233"}})), ("bar.height", json!(42)),
        ("look.screens", json!([{"w":2560,"h":1440},{"w":1080,"h":1920}]))] { assert_eq!(out[k], v, "{k}"); }
    let w = &out["widgets.items"][0];
    assert_eq!((&w["on"], &w["type"]), (&json!(1), &json!("notes")));
    assert!(w["opts"].get("text").is_none());
    assert!(validate(&out).is_ok());
}

/// a widget of your own can run commands: a shared theme never carries one, going out or coming in
#[test]
fn a_widget_of_your_own_stays_home() {
    let own = json!({"id":"y","type":"custom","face":"empty","x":0.2,"y":0.2,"w":300,"h":200,"dh":1440,"opts":{"pieces":[{"t":"button","press":"cmd","cmd":"private"}]}});
    // (nor a Terminal: its command runs by itself)
    let term = json!({"id":"z","type":"terminal","face":"default","x":0.2,"y":0.2,"w":300,"h":200,"dh":1440,"opts":{"command":"private"}});
    let clock = json!({"id":"x","type":"clock","face":"digital","x":0.1,"y":0.1,"w":300,"h":100,"dh":1440,"opts":{}});
    let entry = json!({"files":{},"look":{},"screens":[{"name":"DP-1","w":2560,"h":1440}],"data":{"theme":{"radius":12},"widgets":{"items":[own.clone(), term.clone(), clock.clone()]},"lock":{"items":[own.clone(), term.clone()]}}});
    let out = portable_settings(&entry).unwrap();
    assert!(!out.to_string().contains("private") && !out.to_string().contains("custom") && !out.to_string().contains("terminal"), "{out}");
    assert_eq!(out["widgets.items"].as_array().unwrap().len(), 1);
    // (one written by hand, coming in)
    let rows = vec![own, term, clock];
    let c = rules::catalogue();
    assert_eq!(kept(&c["widgets.items"]["items"], &rows, true).len(), 1);
    assert!(kept(&c["lock.items"]["items"], &rows[..2], true).is_empty());
}

// (its settings, a wallpaper, the words and pictures of its widgets)
const PROFILE_LIMIT: u64 = 4 * 1024 * 1024;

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
                    | "content"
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
        // (since 8.1.0 `data` is empty: the settings are said once)
        if nested != v["data"] && !(whole(fields) && v["data"] == json!({})) {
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
        Some("monolith-theme") => SETTINGS_LIMIT + 1024,
        _ => return Err("Choose a .json or .monolith-theme file".into()),
    };
    let v = read_json(path, limit)?;
    let name = store_theme(&v, None)?;
    let mut said = vec![crate::i18n::trf("“{}” is in Settings → General → Profiles & backup. Switch to it there.", &[&name])];
    said.extend(put::notes(&shared_fields(&v)?));
    Ok(said.join(" "))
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
    if let Some(c) = v.get("content") {
        if v.get("community").is_none() || !content::good(c, &fields) { return Err(crate::i18n::tr("The words and pictures in that theme can't be read.").into()); }
        entry["content"] = c.clone();
    }
    // (Open the same revision again with its own local arrangement.)
    for (existing, path) in list() {
        let Some(saved) = std::fs::read(path).ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        let same_source = match gallery_id {
            Some(id) => saved["galleryId"] == id,
            // (by the title it came with: "Night 2026" isn't the 2026th copy of "Night" (#1226).
            // Ones kept before titles were: only by the very same name)
            None => saved.get("galleryId").is_none() && match saved["title"].as_str() {
                Some(t) => t == title,
                None => existing == base,
            },
        };
        if same_source && saved["community"] == fields
            && saved.get("wallpaperWebp") == entry.get("wallpaperWebp") && saved.get("content") == entry.get("content") {
            return Ok(existing);
        }
    }
    let name = unused(&base)?;
    entry["name"] = json!(name);
    entry["title"] = json!(title);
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

// (A look saved with a wallpaper keeps that one until Update is pressed: every pick was written into
// the profile you're on, and its picture and what it brought back changed with it. Only one that has
// none takes the first you pick, or its picture would show whichever is on. Never take a path from a
// download.)
pub(crate) fn remember_wallpaper(profile: &Value) -> bool { keep_wallpaper(profile, false) }
/// `leaving`: another look is about to go on, so what it shows is what you had with it, not
/// whatever comes after
pub(crate) fn keep_wallpaper(profile: &Value, leaving: bool) -> bool {
    let Some(name) = profile.as_str().filter(|n| !n.is_empty()) else { return true };
    let Some((_, path)) = list().into_iter().find(|(n, _)| n == name) else { return true };
    let Some(mut entry) = std::fs::read(&path).ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return false };
    let Ok(current) = settings_now() else { return false };
    if &current["profile"]["current"] != profile { return false; }
    if !takes_wallpaper(&entry, name, leaving) { return true; }
    let wall = &current["wallpaper"];
    if entry["community"].is_object() {
        entry["localWallpaper"] = json!({"path":wall["path"], "screens":wall["screens"]});
    } else {
        for k in ["wallpaper.path", "wallpaper.screens"] {
            match get_path(&current, k) { Some(x) => set_path(&mut entry["data"], k, tilde(x)), None => drop_path(&mut entry["data"], k) }
        }
    }
    entry["wallpaper"] = json!(true);
    write_whole(&path, &entry.to_string())
}
/// a saved look with no wallpaper of its own, that isn't so on purpose
fn takes_wallpaper(entry: &Value, name: &str, leaving: bool) -> bool {
    let named = |w: &Value| w["path"].as_str().is_some_and(|p| !p.is_empty())
        || w["screens"].as_object().is_some_and(|s| s.values().any(|p| p.as_str().is_some_and(|p| !p.is_empty())));
    if entry["community"].is_object() {
        if entry.get("wallpaperWebp").is_some() { return false; }
        // (the one picked for it was deleted: it asks for another)
        let local = &entry["localWallpaper"];
        let there = |p: &Value| p.as_str().is_some_and(|p| std::path::Path::new(p).is_file());
        let gone = !there(&local["path"]) && !local["screens"].as_object().is_some_and(|s| s.values().any(there));
        return !named(local) || gone && !leaving;
    }
    // (saved without one on purpose: it leaves the wallpaper alone. A theme from the site that
    // came without one, then updated here, isn't that)
    entry["data"].is_object() && !named(&entry["data"]["wallpaper"])
        && (entry["wallpaper"] != false || name.starts_with("Community - ") && !leaving)
}

#[cfg(test)]
#[test]
fn a_saved_wallpaper_changes_only_with_update() {
    let own = json!({ "wallpaper": true, "data": { "wallpaper": { "path": "~/a.png" } } });
    let each = json!({ "wallpaper": true, "data": { "wallpaper": { "path": "", "screens": { "DP-1": "~/a.png" } } } });
    let bare = json!({ "wallpaper": true, "data": {} });
    let without = json!({ "wallpaper": false, "data": {} });
    let site = json!({ "community": {}, "wallpaper": false });
    let brought = json!({ "community": {}, "wallpaperWebp": "x" });
    let picked = json!({ "community": {}, "localWallpaper": { "path": std::env::current_exe().unwrap(), "screens": null } });
    let gone = json!({ "community": {}, "localWallpaper": { "path": "/nowhere/a.png" } });
    for leaving in [false, true] {
        for (e, name) in [(&own, "Mine"), (&each, "Mine"), (&own, "Community - X"), (&without, "Mine"), (&brought, "Community - X"), (&picked, "Community - X")] {
            assert!(!takes_wallpaper(e, name, leaving), "{e}");
        }
        assert!(takes_wallpaper(&bare, "Mine", leaving) && takes_wallpaper(&site, "Community - X", leaving));
        assert_eq!(takes_wallpaper(&gone, "Community - X", leaving), !leaving);
        assert_eq!(takes_wallpaper(&without, "Community - X", leaving), !leaving);
    }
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

#[test]
fn accepts_only_known_appearance_values() {
    assert!(validate(&json!({"theme.palette":"Obsidian","theme.style":"fjord","bar.height":42,"dock.opacity":0.8})).is_ok());
    for bad in [
        json!({}),
        json!({"bar.height":400}),
        json!({"theme.font":"../../x"}),
        json!({"theme.font":"a;b"}),
        json!({"look.icons":"/usr/share/icons"}),
        json!({"widgets.items":[{"type":"clock","id":"community-0","x":0,"y":0,"opts":{"imagePath":"/etc/passwd"}}]}),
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
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        // (a theme is fitted to the screens there are: never those of the session it's tested in)
        for k in ["WAYLAND_DISPLAY", "BEDROCK_SOCKET", "NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "MANGO_INSTANCE_SIGNATURE", "UMBRIEL_SOCKET", "DRIFTWM_SOCKET"] { cmd.env_remove(k); }
        let status = cmd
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
    // (what was there before is kept to go back to, not as a profile of its own)
    assert_eq!(list().into_iter().map(|x| x.0).collect::<Vec<_>>(), ["Community - Sky"]);
    let next = settings_now().unwrap();
    assert_eq!(next["theme"]["radius"], 21);
    assert_eq!(next["theme"]["font"], "Local");
    assert_eq!(next["weather"], initial["weather"]);
    assert_eq!(next["wallpaper"], initial["wallpaper"]);
    go_back().unwrap();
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
    // (the first pick is its own; one after it stays on the desktop, not in the theme)
    let kept = || -> Value { serde_json::from_slice(&std::fs::read(file_of("Community - Cloud")).unwrap()).unwrap() };
    assert_eq!(kept()["localWallpaper"]["path"], json!(first));
    assert!(crate::wallpick::set_for("DP-2", second.to_str().unwrap()));
    assert_eq!(crate::wall::path_for("DP-2").as_ref(), Some(&second));
    assert!(kept()["localWallpaper"]["screens"].as_object().is_none_or(|s| s.is_empty()));
    // (one saved with a monitor's own brings that back too)
    let mut each = kept();
    each["localWallpaper"]["screens"] = json!({ "DP-2": second });
    assert!(write_whole(&file_of("Community - Cloud"), &each.to_string()));
    for _ in 0..3 {
        go_back().unwrap();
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
    go_back().unwrap();
    apply("Community - Cloud").unwrap();
    assert_eq!(crate::wall::path_for("DP-1").as_ref(), Some(&first));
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
    go_back().unwrap();
    assert_eq!(store_theme(&preset, Some(id)).unwrap(), installed);
    // (moved and never saved with Update: the theme comes back as it came)
    apply(&installed).unwrap();
    let came = settings_now().unwrap()["widgets"]["items"].clone();
    assert!(came[0]["x"] == 0.1 && came[0]["y"] == 0.2);
    // (one with no widgets of its own leaves them)
    apply("Community - Cloud").unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"], came);
    if let Ok(path) = std::env::var("MONOLITH_LAYOUT_FIXTURE") {
        share_in(&path).unwrap();
        apply("Community - Layout").unwrap();
        let actual = settings_now().unwrap();
        assert_eq!(actual["widgets"]["items"][0]["face"], "material");
        let desktop = crate::widgets::load();
        assert_eq!(desktop.len(), 3);
        assert_eq!(desktop[1].kind, "visualizer");
        assert_eq!(desktop[2].kind, "date");
        assert_eq!(crate::widgets::load_lock(None).0[0].kind, "clock");
        assert_eq!(actual["lock"]["items"][0]["opts"]["font"], "Inter");
        assert_eq!(actual["bar"]["modules"]["right"][0], "power#2");
        let bytes = std::fs::read(actual["wallpaper"]["path"].as_str().unwrap()).unwrap();
        assert!(tiny_skia::Pixmap::decode_png(&bytes).is_ok());
        go_back().unwrap();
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
    // (a title that ends in a number isn't a numbered copy of another (#1226))
    let mut year = clear.clone();
    year["name"] = json!("Empty 2026");
    assert_eq!(store_theme(&year, None).unwrap(), "Community - Empty 2026");
    assert_eq!(store_theme(&clear, None).unwrap(), "Community - Empty");
    std::fs::remove_file(file_of("Community - Empty")).unwrap();
    assert_eq!(store_theme(&clear, None).unwrap(), "Community - Empty", "made anew, not the 2026 one");
    let direct = store_theme(&clear, Some(id)).unwrap();
    for name in ["Community - Empty", &direct] {
        assert!(apply(name).unwrap().contains("widgets were kept"));
        let after = settings_now().unwrap();
        assert_eq!(after["widgets"], original["widgets"]);
        assert_eq!(after["lock"], original["lock"]);
        assert_eq!(after["bar"]["height"], 34);
    }
    // (an older theme after another one: nothing of that one's stays on in it, it's your own look
    // under it; put on over your own look, what it doesn't name is yours)
    let mut lamp = original.clone();
    lamp["theme"] = json!({"glass":{"frost":0.7}});
    lamp["weather"] = json!({"unit":"f"});
    assert!(crate::settings::replace_all(&lamp));
    let whole = |v: Value| { let mut f = json!({"look.version":2}); for (k, x) in v.as_object().unwrap() { f[k] = x.clone(); } json!({"name":"Lamp","monolith":"profile","data":{},"community":f}) };
    let lit = store_theme(&whole(json!({"theme.lava.on":true,"theme.glass.frost":0.2})), None).unwrap();
    for _ in 0..2 {
        apply(&lit).unwrap();
        assert_eq!(settings_now().unwrap()["theme"]["lava"]["on"], true);
        apply("Community - Empty").unwrap();
        let after = settings_now().unwrap();
        assert!(after["theme"]["lava"]["on"].is_null(), "the lava lamp of the theme before");
        assert_eq!(after["theme"]["glass"]["frost"], 0.7);
        assert_eq!(after["weather"], lamp["weather"]);
    }
    // (what you had not known, one put on by an older Monolith: what that theme set goes)
    apply(&lit).unwrap();
    std::fs::remove_file(dir().join(".before-theme")).unwrap();
    apply("Community - Empty").unwrap();
    assert!(settings_now().unwrap()["theme"]["lava"]["on"].is_null());
    std::fs::remove_file(file_of(&lit)).unwrap();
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
    edit.release("DP-2");
    assert!(edit.save());
    // (moved, not saved: the profile is as it was, and going back to it brings that)
    let right = settings_now().unwrap()["widgets"]["items"].clone();
    let kept = || serde_json::from_slice::<Value>(&std::fs::read(file_of("Right")).unwrap()).unwrap()["data"]["widgets"]["items"].clone();
    assert_eq!(kept(), original["widgets"]["items"]);
    apply("Left").unwrap();
    apply("Right").unwrap();
    assert_eq!(settings_now().unwrap()["widgets"]["items"], original["widgets"]["items"]);
    // (Update: now it's the profile's)
    assert!(crate::settings::write_all(&[("widgets.items", right.clone())]));
    save("Right", true).unwrap();
    assert_eq!(kept(), right);
    assert_eq!(right[0]["screen"], "DP-2");
    for _ in 0..3 {
        apply("Left").unwrap();
        assert_eq!(settings_now().unwrap()["widgets"]["items"], original["widgets"]["items"]);
        apply("Right").unwrap();
        assert_eq!(settings_now().unwrap()["widgets"]["items"], right);
    }
    apply(&direct).unwrap();
    let mut edit = crate::widedit::Edit::new(screens.clone(), "DP-2".into(), false);
    edit.add("clock", "", "DP-2", Some((320., 120.)));
    assert!(edit.save());
    let mine = settings_now().unwrap()["widgets"]["items"].clone();
    // (a theme from the site isn't written to either)
    assert_eq!(crate::widgets::load().len(), 2);
    assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(file_of(&direct)).unwrap()).unwrap()["localLayouts"], Value::Null);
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
        json!({"bar.height":52,"theme.blur":true,"look.version":2})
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

const SITE: &str = "https://monolith-shell.apollonkapa.workers.dev";
/// one file of the gallery's, no more of it than `most`
fn fetch(url: &str, most: usize) -> Result<Vec<u8>, String> {
    let o = crate::net::curl()
        .args(["-q", "--fail", "--silent", "--proto", "=https", "--max-time", "60", "--max-filesize", &most.to_string(), url])
        .output()
        .map_err(|_| crate::i18n::tr("Opening themes from the gallery needs curl.").to_string())?;
    if !o.status.success() || o.stdout.len() > most {
        return Err(crate::i18n::tr("The gallery didn't answer, or that theme is gone. Check your connection, or use Download on its page.").into());
    }
    Ok(o.stdout)
}

/// a theme's page → Open in Monolith. Only the id comes from the link; the address is this one,
/// what comes back goes through the same list as a file does, and nothing changes before you say so
fn direct(uri: &str) -> Result<(), String> {
    use crate::i18n::{tr, trf};
    let id = direct_id(uri).ok_or(tr("That isn't a link to a theme."))?;
    if crate::net::off() {
        return Err(tr(crate::net::WHERE).to_string());
    }
    let url = format!("{SITE}/api/themes/{id}");
    let bytes = fetch(&format!("{url}/install"), SETTINGS_LIMIT as usize + 4096);
    // (a site from before 8.1.0 has it all in one answer, at another address)
    let old = bytes.is_err();
    let bytes = match bytes { Ok(b) => b, Err(e) => fetch(&format!("{url}/direct"), PROFILE_LIMIT as usize).map_err(|_| e)? };
    let mut got: Value = serde_json::from_slice(&bytes).map_err(|_| tr("That theme can't be read."))?;
    let mut packed = None;
    if old {
        packed = got["wallpaperWebp"].as_str().map(String::from);
        got = json!({ "name": got["name"], "settings": got["community"] });
    }
    let title = got["name"].as_str().unwrap_or("");
    if title.is_empty() || title.chars().count() > 48 || !title.chars().all(|c| c.is_alphanumeric() || " _-".contains(c)) {
        return Err(tr("That theme can't be read.").into());
    }
    validate(&got["settings"])?;
    let mut v = json!({"name":title, "data":{}, "community":got["settings"]});
    if !whole(&got["settings"]) {
        let mut nested = json!({});
        for (k, x) in got["settings"].as_object().unwrap() { set_path(&mut nested, k, x.clone()); }
        v["data"] = nested;
    }
    if got["wallpaper"] == true {
        let bytes = fetch(&format!("{url}/wallpaper"), WALL_BYTES)?;
        if wall_picture(&bytes).is_none() { return Err(tr("That theme's wallpaper can't be read.").into()); }
        v["wallpaperWebp"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    }
    if let Some(w) = packed { v["wallpaperWebp"] = json!(w); }
    // (the words and pictures of its widgets. They didn't come through: the theme does without, and you're told)
    let more = got["content"] == true;
    if more {
        let c = fetch(&format!("{url}/content"), content::LIMIT).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if let Some(c) = c.filter(|c| content::good(c, &got["settings"])) { v["content"] = c; }
    }
    shared_fields(&v)?;
    let mut said = vec![match shared_layout(&v["community"], "widgets.items") {
        Some(l) => trf("Widgets for your desktop: {}. If you moved them before, they stay where you put them.", &[&l.len()]),
        None if whole(&v["community"]) => tr("It has no widgets on the desktop.").into(),
        None => tr("It has no desktop layout: your widgets stay.").into(),
    }];
    said.push(tr(if v.get("wallpaperWebp").is_some() { "It brings its wallpaper." } else { "It comes without a wallpaper." }).into());
    if more { said.push(tr(if v.get("content").is_some() { "Its text and picture widgets come with what's on them." } else { "What's on its text and picture widgets didn't come through: they'll be empty. Open the theme again later for them." }).into()); }
    said.extend(put::notes(&v["community"]));
    said.push(tr("The notification afterwards has a button to go back.").into());
    let answer = std::process::Command::new("zenity")
        .args(["--question", "--no-markup", "--default-cancel", "--width=460", &format!("--title={}", tr("A theme from the gallery")), &format!("--ok-label={}", tr("Switch to it")), &format!("--cancel-label={}", tr("Cancel")), "--text"])
        .arg(format!("{}\n\n{}", trf("Switch to “{}”?", &[&title]), said.join("\n")))
        .status()
        .map_err(|_| tr("Opening themes from the gallery needs Zenity, to ask you first. Or use Download on the theme's page."))?;
    if !answer.success() {
        return Ok(());
    }
    let name = store_theme(&v, Some(id))?;
    let message = apply(&name)?;
    let _ = crate::net::curl()
        .args(["-q", "-fs", "--proto", "=https", "--max-time", "5", "-X", "POST", "-H", "X-Monolith: gallery", "-H", &format!("Origin: {SITE}")])
        .arg(format!("{url}/download"))
        .output();
    settle();
    tell(&name, &message);
    Ok(())
}

pub fn install_link(uri: &str) -> bool {
    if let Err(message) = direct(uri) {
        eprintln!("{message}");
        let _ = std::process::Command::new("notify-send")
            .args(["-a", "Monolith", crate::i18n::tr("A theme from the gallery"), &message])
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
