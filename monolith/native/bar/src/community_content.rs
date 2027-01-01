//! What the text and picture widgets of a shared theme say and show. The settings themselves carry
//! no text and no file (community.json has no rule for one), so these travel beside them:
//! {"widgets.items":[{"at":2,"text":"…","tag":"…"},{"at":3,"picture":0}],"lock.items":[…],"pictures":[…]}
//! `at` is the widget's place in the shared list, the pictures are WebP in base64. Only what those
//! two kinds show goes, nothing of a notes or greeting widget. The site checks the same (content.mjs)
use super::*;
use base64::Engine;

const LISTS: [&str; 2] = ["widgets.items", "lock.items"];
/// a text widget's words and its tag (Cyberpunk's), in characters
const TEXT: usize = 600;
const TAG: usize = 60;
/// the pictures: how many, each one's file, its longest and shortest side
const PICTURES: usize = 6;
const PICTURE_BYTES: usize = 160 * 1024;
const SIDE: u32 = 1280;
const LEAST: u32 = 16;
/// all of it as text, at most (what the site answers)
pub(super) const LIMIT: usize = 1_900_000;

fn b64() -> base64::engine::GeneralPurpose { base64::engine::general_purpose::STANDARD }

/// marks nobody sees: the ones that turn the reading direction of what comes after them round
fn turns(c: char) -> bool { matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') }
/// your own words as they may go: no control characters but a new line, no longer than `most`
fn clean(t: &str, most: usize, lines: bool) -> Option<String> {
    let t: String = t.replace("\r\n", "\n").chars()
        .map(|c| if c == '\t' || (c == '\n' && !lines) { ' ' } else { c })
        .filter(|c| (!c.is_control() || *c == '\n') && !turns(*c)).take(most).collect();
    (!t.trim().is_empty()).then_some(t)
}

/// the words and the picture a widget shows (`all`: the settings it's from, for the picture every
/// picture widget has that has none of its own): (text, tag, picture's file)
fn shows(kind: &str, opts: &Value, all: &Value) -> Option<(Option<String>, Option<String>, Option<String>)> {
    match kind {
        "text" => {
            let (t, g) = (clean(opts["textContent"].as_str().unwrap_or(""), TEXT, true), clean(opts["cyberLabel"].as_str().unwrap_or(""), TAG, false));
            (t.is_some() || g.is_some()).then_some((t, g, None))
        }
        "image" => {
            let own = |v: &Value| v.as_str().filter(|p| !p.is_empty()).map(|p| p.trim_start_matches("file://").to_string());
            own(&opts["imagePath"]).or_else(|| own(&all["widgets"]["imagePath"])).map(|p| (None, None, Some(p)))
        }
        _ => None,
    }
}
/// what a picture of the theme shows of such a widget (None: nothing goes with it)
pub(super) fn drawn(kind: &str, opts: &Value, all: &Value) -> Option<Value> {
    let (t, g, p) = shows(kind, opts, all)?;
    let mut o = json!({});
    for (k, x) in [("textContent", t), ("cyberLabel", g), ("imagePath", p.filter(|p| std::path::Path::new(p).is_file()))] { if let Some(x) = x { o[k] = x.into(); } }
    o.as_object().is_some_and(|o| !o.is_empty()).then_some(o)
}

/// what goes with a look, `fields` being its settings as shared: the words, the pictures' files
/// (WebP; a PNG with neither ffmpeg nor cwebp here), and how many pictures couldn't go
pub(super) fn of(entry: &Value, fields: &Value) -> (Value, Vec<Vec<u8>>, usize) {
    let mut out = json!({});
    // (a theme from somebody else: what it came with)
    if entry["community"].is_object() {
        let c = &entry["content"];
        if !good(c, fields) { return (out, Vec::new(), 0); }
        out = c.clone();
        if let Some(o) = out.as_object_mut() { o.remove("pictures"); }
        return (out, c["pictures"].as_array().into_iter().flatten().filter_map(|p| b64().decode(p.as_str()?).ok()).collect(), 0);
    }
    let mut data = untilde(&entry["data"]);
    fit::number_screens(&mut data, &fit::screens_of(entry));
    let (mut files, mut pics, mut left): (Vec<(String, Option<usize>)>, Vec<Vec<u8>>, usize) = (Vec::new(), Vec::new(), 0);
    for key in LISTS {
        let (Some(shared), Some(rows)) = (fields[key].as_array(), get_path(&data, key).and_then(|r| r.as_array())) else { continue };
        // (the same widgets in the same order, or none of it: a word on the wrong one is worse)
        let kept = kept(&catalog()[key]["items"], rows, true);
        if kept.len() != shared.len() { continue; }
        let mut l = Vec::new();
        for (at, (i, row)) in kept.iter().enumerate() {
            let Some((t, g, p)) = shows(row["type"].as_str().unwrap_or(""), &rows[*i]["opts"], &data) else { continue };
            let mut o = json!({ "at": at });
            if let Some(t) = t { o["text"] = t.into(); }
            if let Some(g) = g { o["tag"] = g.into(); }
            if let Some(p) = p {
                // (one file on more than one widget: sent once)
                let n = match files.iter().find(|f| f.0 == p) {
                    Some(f) => f.1,
                    None => {
                        let made = if pics.len() < PICTURES { small(&p) } else { None };
                        let n = made.map(|b| { pics.push(b); pics.len() - 1 });
                        files.push((p, n));
                        n
                    }
                };
                let Some(n) = n else { left += 1; continue };
                o["picture"] = n.into();
            }
            l.push(o);
        }
        if !l.is_empty() { out[key] = Value::Array(l); }
    }
    (out, pics, left)
}
/// the same as one value, for a file and for the site
pub(super) fn whole_of(rows: &Value, pics: &[Vec<u8>]) -> Option<Value> {
    if rows.as_object().is_none_or(|o| o.is_empty()) { return None; }
    let mut c = rows.clone();
    if !pics.is_empty() { c["pictures"] = pics.iter().map(|p| b64().encode(p)).collect(); }
    Some(c)
}

/// a picture as it travels: at most 1280 across, see-through where it is
fn small(path: &str) -> Option<Vec<u8>> {
    let mut pic = crate::wall::decode(&path.into())?;
    let (w, h) = (pic.width() as f32, pic.height() as f32);
    let k = (SIDE as f32 / w.max(h)).min(1.0);
    if k < 1.0 { pic = crate::wall::render_pixmap(&pic, ((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1))?; }
    if pic.width().min(pic.height()) < LEAST { return None; }
    let png = pic.encode_png().ok()?;
    match share::webp(&png, PICTURE_BYTES, true) {
        Some(b) => picture(&b).is_some().then_some(b),
        None => Some(png),
    }
}

/// one of the pictures that came, made the PNG it's kept as (None: it isn't a plain, still WebP
/// within the limits)
fn picture(b: &[u8]) -> Option<Vec<u8>> {
    if !(25..=PICTURE_BYTES).contains(&b.len()) || &b[..4] != b"RIFF" || &b[8..12] != b"WEBP" || u32::from_le_bytes(b[4..8].try_into().ok()?) as usize + 8 != b.len() { return None; }
    // (its pixels and what's see-through in them: nothing else in the file)
    let (mut at, mut parts) = (12, Vec::new());
    while at < b.len() {
        let n = u32::from_le_bytes(b.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        parts.push(&b[at..at + 4]);
        if &b[at..at + 4] == b"VP8X" && (n != 10 || b.get(at + 8) != Some(&0x10)) { return None; }
        at = at.checked_add(8 + n + n % 2)?;
    }
    let plain = parts.len() == 1 && matches!(parts[0], b"VP8 " | b"VP8L");
    let clear = parts.len() == 3 && parts[0] == b"VP8X" && parts[1] == b"ALPH" && parts[2] == b"VP8 ";
    if at != b.len() || !(plain || clear) { return None; }
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(b)).ok()?;
    let (w, h) = dec.dimensions();
    if !(LEAST..=SIDE).contains(&w) || !(LEAST..=SIDE).contains(&h) || dec.is_animated() { return None; }
    let mut data = vec![0; dec.output_buffer_size()?];
    dec.read_image(&mut data).ok()?;
    let mut pix = tiny_skia::Pixmap::new(w, h)?;
    let n = if dec.has_alpha() { 4 } else { 3 };
    for (to, c) in pix.pixels_mut().iter_mut().zip(data.chunks_exact(n)) {
        *to = tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], if n == 4 { c[3] } else { 255 }).premultiply();
    }
    pix.encode_png().ok()
}

/// what came with a theme is for that theme, and is only what may come: its words on its text
/// widgets, its pictures on its picture widgets, every picture on one
pub(super) fn good(c: &Value, fields: &Value) -> bool {
    let Some(o) = c.as_object() else { return false };
    let none = Vec::new();
    let pics = match o.get("pictures") { None => &none, Some(p) => match p.as_array() { Some(l) if !l.is_empty() && l.len() <= PICTURES => l, _ => return false } };
    let mut used = vec![false; pics.len()];
    let says = |v: &Value, most: usize, lines: bool| v.as_str().is_some_and(|t| clean(t, most, lines).as_deref() == Some(t));
    let mut any = false;
    for (key, rows) in o {
        if key == "pictures" { continue; }
        if !LISTS.contains(&key.as_str()) { return false; }
        let (Some(rows), Some(shared)) = (rows.as_array().filter(|r| !r.is_empty()), fields[key.as_str()].as_array()) else { return false };
        let mut next = 0;
        for r in rows {
            let (Some(r), Some(at)) = (r.as_object(), r["at"].as_u64().map(|n| n as usize)) else { return false };
            if at < next || at >= shared.len() { return false; }
            next = at + 1;
            let has = |k: &str| r.contains_key(k) as usize;
            let ok = match shared[at]["type"].as_str() {
                Some("text") => r.len() == 1 + has("text") + has("tag") && r.len() > 1
                    && r.get("text").is_none_or(|t| says(t, TEXT, true)) && r.get("tag").is_none_or(|t| says(t, TAG, false)),
                Some("image") => r.len() == 2 && r.get("picture").and_then(|n| n.as_u64()).and_then(|n| used.get_mut(n as usize)).map(|u| *u = true).is_some(),
                _ => false,
            };
            if !ok { return false; }
            any = true;
        }
    }
    any && used.iter().all(|u| *u) && pics.iter().all(|p| p.as_str().filter(|p| p.len() <= PICTURE_BYTES.div_ceil(3) * 4).and_then(|p| b64().decode(p).ok()).and_then(|b| picture(&b)).is_some())
}

/// a picture for a file of your own to give away (ownlib.rs): made anew, so where it was taken and
/// whatever else stood in it stays behind
pub fn packed_picture(path: &str) -> Option<String> { small(path).map(|b| b64().encode(b)) }
/// one from such a file, as the PNG it's kept as (a PNG too: made without ffmpeg or cwebp here)
pub fn unpacked_picture(p: &str) -> Option<Vec<u8>> {
    let b = b64().decode(p).ok()?;
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let side = |at: usize| b.get(at..at + 4).and_then(|x| x.try_into().ok()).map(u32::from_be_bytes).filter(|n| (LEAST..=SIDE).contains(n));
        side(16)?; side(20)?;
        return tiny_skia::Pixmap::decode_png(&b).ok()?.encode_png().ok();
    }
    picture(&b)
}

/// a picture that came with a theme, as the PNG it's kept as
pub(super) fn made(p: &str) -> Option<Vec<u8>> { b64().decode(p).ok().and_then(|b| picture(&b)) }

/// a theme's widgets with what came for them in (its pictures kept beside the shared wallpapers,
/// each under a name made of what's in it)
pub(super) fn filled(key: &str, rows: &[Value], c: &Value) -> Result<Vec<Value>, String> {
    let mut out = rows.to_vec();
    for r in c[key].as_array().into_iter().flatten() {
        let Some(row) = r["at"].as_u64().and_then(|n| out.get_mut(n as usize)) else { continue };
        for (from, to) in [("text", "textContent"), ("tag", "cyberLabel")] { if r[from].is_string() { row["opts"][to] = r[from].clone(); } }
        if let Some(n) = r["picture"].as_u64() {
            let p = c["pictures"][n as usize].as_str().unwrap_or("");
            let f = dir().join("wallpapers").join(format!("{:x}.png", md5::compute(p.as_bytes())));
            if !f.is_file() {
                let png = made(p).ok_or("Invalid community picture")?;
                if !crate::secure::write_private(&f, &png) { return Err("Cannot save a widget's picture".into()); }
            }
            row["opts"]["imagePath"] = json!(f);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a disc on nothing, as a PNG
    fn disc(path: &std::path::Path, side: u32, rgb: (u8, u8, u8)) {
        let mut p = tiny_skia::Pixmap::new(side, side).unwrap();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(rgb.0, rgb.1, rgb.2, 255);
        let c = side as f32 / 2.0;
        p.fill_path(&tiny_skia::PathBuilder::from_circle(c, c, c * 0.8).unwrap(), &paint, tiny_skia::FillRule::Winding, Default::default(), None);
        p.save_png(path).unwrap();
    }
    fn at(p: &tiny_skia::Pixmap, x: f32, y: f32) -> [u8; 4] { let c = p.pixel((p.width() as f32 * x) as u32, (p.height() as f32 * y) as u32).unwrap().demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }
    fn near(a: [u8; 4], b: [u8; 4]) -> bool { a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 24) }

    #[test]
    fn only_words_and_pictures_that_may_come() {
        assert_eq!(clean("Hi\r\nthere\u{202e}\u{7}\t!", 600, true).as_deref(), Some("Hi\nthere !"));
        assert_eq!(clean("a\nb", 60, false).as_deref(), Some("a b"));
        assert_eq!(clean(&"é".repeat(700), 600, true).unwrap().chars().count(), 600);
        assert_eq!(clean(" \n ", 600, true), None);
        let fields = json!({ "widgets.items": [{ "type": "clock" }, { "type": "text" }, { "type": "image" }, { "type": "notes" }] });
        let ok = |c: Value| good(&c, &fields);
        assert!(ok(json!({ "widgets.items": [{ "at": 1, "text": "Hello\n👩‍🚀" }] })) && ok(json!({ "widgets.items": [{ "at": 1, "tag": "News" }] })));
        for bad in [json!(null), json!({}), json!({ "widgets.items": [] }), json!({ "widgets.items": [{ "at": 1 }] }), json!({ "widgets.items": [{ "at": 0, "text": "x" }] }), json!({ "widgets.items": [{ "at": 3, "text": "x" }] }),
            json!({ "widgets.items": [{ "at": 9, "text": "x" }] }), json!({ "lock.items": [{ "at": 1, "text": "x" }] }), json!({ "widgets.items": [{ "at": 1, "text": "x\u{202e}" }] }), json!({ "widgets.items": [{ "at": 1, "text": "x", "path": "/etc" }] }),
            json!({ "widgets.items": [{ "at": 1, "text": "x" }, { "at": 1, "text": "y" }] }), json!({ "widgets.items": [{ "at": 2, "picture": 0 }] }), json!({ "widgets.items": [{ "at": 1, "text": "x" }], "pictures": ["AAAA"] }),
            json!({ "widgets.items": [{ "at": 2, "picture": 0 }], "pictures": ["/etc/passwd"] }), json!({ "widgets.items": [{ "at": 1, "text": "x" }], "bar.height": [] })] { assert!(!ok(bad.clone()), "{bad}"); }
    }

    /// yours made a file, somebody else's PC putting it on: the words and the pictures are there
    #[test]
    fn words_and_pictures_come_along() {
        let key = "MONOLITH_CONTENT_HOME";
        if std::env::var_os(key).is_none() {
            let home = std::env::temp_dir().join(format!("monolith-content-test-{}", std::process::id()));
            std::fs::create_dir(&home).unwrap();
            let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "profiles::community::content::tests::words_and_pictures_come_along", "--nocapture"])
                .env("HOME", &home).env("XDG_CONFIG_HOME", home.join(".config")).env(key, "1").status().unwrap();
            std::fs::remove_dir_all(&home).unwrap();
            assert!(ok.success());
            return;
        }
        let home = std::path::PathBuf::from(home());
        assert!(home.starts_with(std::env::temp_dir()));
        disc(&home.join("a.png"), 2000, (200, 40, 40));
        disc(&home.join("b.png"), 300, (40, 60, 200));
        let item = |k: &str, x: f64, opts: Value| json!({ "id": k, "type": k, "x": x, "y": 0.2, "w": 300, "h": 200, "opts": opts });
        let mine = json!({ "bar": { "height": 40 }, "widgets": { "imagePath": home.join("b.png"), "items": [
            item("nothing-we-know", 0.0, json!({})), item("text", 0.1, json!({ "textContent": "My words\nhere", "cyberLabel": "News" })), item("notes", 0.2, json!({ "text": "PRIVATE", "textContent": "PRIVATE" })),
            item("image", 0.3, json!({ "imagePath": home.join("a.png") })), item("image", 0.4, json!({})), item("image", 0.5, json!({ "imagePath": home.join("gone.png") })), item("text", 0.6, json!({}))] },
            "lock": { "items": [item("text", 0.5, json!({ "textContent": "Locked" })), item("image", 0.1, json!({ "imagePath": home.join("a.png") }))] } });
        let entry = json!({ "data": mine });
        let fields = portable_settings(&entry).unwrap();
        assert!(!fields.to_string().contains("words") && !fields.to_string().contains(".png"));
        let (rows, pics, left) = of(&entry, &fields);
        assert_eq!((pics.len(), left), (2, 1), "{rows}");
        assert_eq!(rows, json!({ "widgets.items": [{ "at": 0, "text": "My words\nhere", "tag": "News" }, { "at": 2, "picture": 0 }, { "at": 3, "picture": 1 }], "lock.items": [{ "at": 0, "text": "Locked" }, { "at": 1, "picture": 0 }] }));
        if !pics.iter().all(|p| p.starts_with(b"RIFF")) { eprintln!("neither ffmpeg nor cwebp here"); return; }
        let c = whole_of(&rows, &pics).unwrap();
        assert!(good(&c, &fields));
        assert!(crate::settings::replace_all(&json!({ "bar": { "height": 50 } })));
        let v = json!({ "monolith": "profile", "name": "Words", "wallpaper": false, "data": {}, "community": fields, "content": c });
        let file = home.join("words.monolith.json");
        std::fs::write(&file, v.to_string()).unwrap();
        share_in(file.to_str().unwrap()).unwrap();
        // (the very same again: the one that's there; without them: another one)
        assert_eq!(store_theme(&v, None).unwrap(), "Community - Words");
        // (its pictures and wallpaper made ahead, away from the loop: then there's nothing left to make)
        let mut walled = v.clone();
        walled["name"] = json!("Walled");
        walled["wallpaperWebp"] = json!("UklGRiQAAABXRUJQVlA4TBcAAAAvf8AfAAdQlCIXpf9hABLC//9KRP9T/wA=");
        let name = store_theme(&walled, None).unwrap();
        let todo = unmade(&name).expect("a wallpaper and two pictures");
        assert_eq!(todo.len(), 3);
        make(todo);
        assert!(unmade(&name).is_none() && unmade("Community - Words").is_none() && unmade("Mine").is_none());
        apply(&name).unwrap();
        assert_eq!(crate::wall::decode(&crate::wall::path_for("DP-1").unwrap()).unwrap().width(), 128);
        apply("Community - Words").unwrap();
        let look = |lock: bool| crate::widgets::from_items(&settings_now().unwrap()[if lock { "lock" } else { "widgets" }]["items"], lock);
        let (desk, lock) = (look(false), look(true));
        assert_eq!(desk.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(), ["text", "notes", "image", "image", "image", "text"]);
        assert_eq!((&desk[0].opts["textContent"], &desk[0].opts["cyberLabel"], &lock[0].opts["textContent"]), (&json!("My words\nhere"), &json!("News"), &json!("Locked")));
        assert!(desk[4].opts["imagePath"].is_null() && desk[5].opts["textContent"].is_null() && !json!(desk[1].opts).to_string().contains("PRIVATE"));
        let shown = |o: &Value| crate::wall::decode(&o["imagePath"].as_str().unwrap().into()).unwrap();
        let (a, b) = (shown(&desk[2].opts), shown(&desk[3].opts));
        assert_eq!((a.width(), b.width()), (1280, 300));
        assert!(near(at(&a, 0.5, 0.5), [200, 40, 40, 255]) && near(at(&b, 0.5, 0.5), [40, 60, 200, 255]) && at(&a, 0.02, 0.02)[3] == 0, "{:?} {:?}", at(&a, 0.5, 0.5), at(&b, 0.5, 0.5));
        assert_eq!(lock[1].opts["imagePath"], desk[2].opts["imagePath"]);
        // (passed on: as it came)
        let entry: Value = serde_json::from_slice(&std::fs::read(file_of("Community - Words")).unwrap()).unwrap();
        let (again, same, _) = of(&entry, &portable_settings(&entry).unwrap());
        assert_eq!(whole_of(&again, &same).unwrap(), v["content"]);
        // an old one without them, one with somebody else's, one changed by hand
        let mut old = v.clone();
        old.as_object_mut().unwrap().remove("content");
        let bare = store_theme(&old, None).unwrap();
        assert_ne!(bare, "Community - Words");
        apply(&bare).unwrap();
        assert!(look(false)[0].opts["textContent"].is_null());
        old["content"] = json!({ "widgets.items": [{ "at": 1, "text": "On the notes" }] });
        assert!(store_theme(&old, None).is_err());
        assert!(switch("Changed", &fields, None, &json!({ "content": old["content"] })).is_err());
        // (the whole way: what the site's worker answered for a look published from profshot's test)
        if let Ok(f) = std::env::var("MONOLITH_CONTENT_FIXTURE") {
            let got: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
            let v = json!({ "name": "Sent", "data": {}, "community": got["community"], "content": got["content"] });
            apply(&store_theme(&v, Some("01234567-89ab-cdef-0123-456789abcdef")).unwrap()).unwrap();
            let (desk, lock) = (look(false), look(true));
            assert_eq!((&desk[0].opts["textContent"], &desk[0].opts["cyberLabel"]), (&json!("Good morning,\nstay hydrated"), &json!("Note")));
            let disc = shown(&desk[2].opts);
            assert!(near(at(&disc, 0.5, 0.5), [240, 160, 40, 255]) && at(&disc, 0.01, 0.01)[3] == 0);
            assert!(near(at(&shown(&lock[0].opts), 0.5, 0.5), [36, 67, 160, 255]));
            eprintln!("the site's answer is on");
        }
    }
}
