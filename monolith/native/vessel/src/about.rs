//! What Steam's shop says about a game, for its page: what it is, its pictures, how long people play it.
//!
//! Only the game's name (or its Steam number) is sent, and only for games whose page is opened. All of it is kept
//! in the cache folder, so a page opened again is there at once and without the internet.

use crate::store::{self, Entry};
use crate::util::{self, dirname, join, joins};
use crate::{net, saves};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// how old it may get before it's asked for again
const DAYS: i64 = 14;
/// what the cache keeps that nobody looked at any more
const KEEP_DAYS: u64 = 90;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub app: String,
    pub name: String,
    pub text: String,
    pub makers: String,
    pub publishers: String,
    pub genres: Vec<String>,
    pub released: String,
    /// Metacritic's score (0: none)
    pub score: i64,
    /// for adults only: its screenshots aren't shown unasked
    pub adult: bool,
    /// (small, big)
    pub shots: Vec<(String, String)>,
    /// the wide picture, and what is shown when there's none
    pub wide: [String; 2],
    pub achievements: i64,
    /// how long half of its players on Steam have played it, in minutes (0: not known)
    pub typical: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Game(Box<About>),
    /// (number, name) of what it could be: nothing is called just that
    Ask(Vec<(String, String)>),
    Nowhere,
}

pub fn dir() -> String {
    joins(&[&util::xdg("XDG_CACHE_HOME", ".cache"), "vessel", "about"])
}

/// (tests never ask the internet, but for the one that's for that)
pub fn offline() -> bool {
    cfg!(test) && std::env::var_os("VESSEL_LIVE").is_none()
}

fn get(url: &str) -> Result<Value, String> {
    if offline() {
        return Err("no internet in tests".into());
    }
    net::http_json(url, &[])
}

pub fn is_number(s: &str) -> bool {
    !s.is_empty() && s.len() < 11 && s.bytes().all(|b| b.is_ascii_digit())
}

/// a Steam number out of what is typed: itself, or a page's address
pub fn number_in(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.split_once("/app/").map_or(s, |x| x.1);
    let n: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    (is_number(&n) && (n.len() == s.len() || s[n.len()..].starts_with(['/', '?']))).then_some(n)
}

/// the number a game brings with it. (480 is Steam's own example, which stands in many that aren't it)
fn number_beside(e: &Entry) -> Option<String> {
    let mut d = dirname(&util::expanduser(&e.exe));
    for _ in 0..3 {
        if d.len() < 2 {
            break;
        }
        for f in ["steam_appid.txt", "steam_settings/steam_appid.txt"] {
            if let Ok(t) = fs::read_to_string(join(&d, f)) {
                let t = t.trim();
                if is_number(t) && t != "480" {
                    return Some(t.into());
                }
            }
        }
        d = dirname(&d);
    }
    None
}

/// what the shop finds for a name
pub fn search(name: &str) -> Result<Vec<(String, String)>, String> {
    let v = get(&format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", net::quote(name, true)))?;
    Ok(v["items"].as_array().into_iter().flatten()
        .filter_map(|i| Some((i["id"].as_u64()?.to_string(), i["name"].as_str()?.to_string()))).take(10).collect())
}

/// the one that is called just that
fn same(found: &[(String, String)], name: &str) -> Option<String> {
    let want = saves::plain(name);
    found.iter().find(|(_, n)| !want.is_empty() && saves::plain(n) == want).map(|(id, _)| id.clone())
}

/// a game looked up: (its number, what was found). `again`: asked even if it's in the cache
pub fn look(e: &Entry, again: bool) -> Result<(String, Found), String> {
    if e.steam == "-" {
        return Ok(("-".into(), Found::Nowhere));
    }
    let id = if is_number(&e.steam) { e.steam.clone() } else if let Some(n) = number_beside(e) { n } else {
        let found = search(&e.name)?;
        match same(&found, &e.name) {
            Some(id) => id,
            None if found.is_empty() => return Ok((String::new(), Found::Nowhere)),
            None => return Ok((String::new(), Found::Ask(found))),
        }
    };
    details(&id, again).map(|a| (id, Found::Game(Box::new(a))))
}

/// what's in the cache about it, however old
pub fn cached(id: &str) -> Option<(About, i64)> {
    let v = store::read_json(&join(&dir(), &format!("{id}.json"))).filter(|_| is_number(id))?;
    Some((read(id, &v["steam"], &v["play"]), v["at"].as_i64().unwrap_or(0)))
}

fn details(id: &str, again: bool) -> Result<About, String> {
    let had = cached(id);
    if let Some((a, at)) = &had {
        if !again && (0..DAYS * 86400).contains(&(util::now_secs() - at)) {
            return Ok(a.clone());
        }
    }
    let asked = (|| {
        let v = get(&format!("https://store.steampowered.com/api/appdetails?appids={id}&l=english"))?;
        let d = &v[id];
        if d["success"].as_bool() != Some(true) {
            return Err("Steam's shop doesn't show this one to everybody".to_string());
        }
        // (without it the page just doesn't say how long people play)
        let play = get(&format!("https://steamspy.com/api.php?request=appdetails&appid={id}")).unwrap_or_default();
        let play = json!({"median_forever": play["median_forever"]});
        let _ = fs::create_dir_all(dir());
        let _ = store::write_json(&join(&dir(), &format!("{id}.json")), &json!({"at": util::now_secs(), "steam": d["data"], "play": play}));
        Ok(read(id, &d["data"], &play))
    })();
    sweep();
    match (asked, had) {
        (Ok(a), _) | (Err(_), Some((a, _))) => Ok(a),
        (Err(e), None) => Err(e),
    }
}

/// Steam's texts have a few signs written out as in a web page
fn plain_text(s: &str) -> String {
    let tags = regex::Regex::new(r"<[^>]*>").unwrap();
    let mut t = tags.replace_all(s, " ").into_owned();
    for (a, b) in [("&quot;", "\""), ("&#39;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " "), ("&reg;", "®"), ("&trade;", "™"), ("&amp;", "&")] {
        t = t.replace(a, b);
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn read(id: &str, d: &Value, play: &Value) -> About {
    let text = |v: &Value| plain_text(v.as_str().unwrap_or(""));
    let names = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(plain_text).collect::<Vec<_>>().join(", ");
    let web = |v: &Value| v.as_str().filter(|u| u.starts_with("https://")).unwrap_or("").to_string();
    About {
        app: id.into(),
        name: text(&d["name"]),
        text: text(&d["short_description"]),
        makers: names(&d["developers"]),
        publishers: names(&d["publishers"]),
        genres: d["genres"].as_array().into_iter().flatten().map(|g| text(&g["description"])).filter(|g| !g.is_empty()).take(6).collect(),
        released: text(&d["release_date"]["date"]),
        score: d["metacritic"]["score"].as_i64().unwrap_or(0),
        adult: d["content_descriptors"]["ids"].as_array().into_iter().flatten().any(|i| matches!(i.as_i64(), Some(3 | 4))),
        shots: d["screenshots"].as_array().into_iter().flatten().map(|s| (web(&s["path_thumbnail"]), web(&s["path_full"]))).filter(|s| !s.0.is_empty()).take(12).collect(),
        wide: [format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/library_hero.jpg"), web(&d["header_image"])],
        achievements: d["achievements"]["total"].as_i64().unwrap_or(0),
        typical: play["median_forever"].as_i64().unwrap_or(0),
    }
}

/// a picture's file in the cache
fn file_of(url: &str) -> String {
    use sha2::Digest;
    join(&dir(), &format!("{}.pic", &hex::encode(sha2::Sha256::digest(url.as_bytes()))[..24]))
}

/// a picture from Steam: from the cache, else fetched into it
pub fn picture(url: &str) -> Option<image::RgbaImage> {
    let f = file_of(url);
    if let Ok(d) = fs::read(&f) {
        return crate::imaging::decode(&d);
    }
    if offline() || !url.starts_with("https://") {
        return None;
    }
    let d = net::http_get(url, &[], 30).ok()?;
    let img = crate::imaging::decode(&d)?;
    let tmp = format!("{f}.{}", util::random_hex(6));
    let _ = fs::create_dir_all(dir());
    if fs::write(&tmp, &d).and_then(|_| fs::rename(&tmp, &f)).is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Some(img)
}

/// how many of a game's players have each achievement, in percent, by its name
pub fn shares(id: &str) -> std::collections::HashMap<String, f64> {
    let f = join(&dir(), &format!("{id}-shares.json"));
    let fresh = fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() < DAYS as u64 * 86400);
    let mut v = store::read_json(&f);
    if v.is_none() || !fresh {
        if let Ok(n) = get(&format!("https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={id}")) {
            let _ = fs::create_dir_all(dir());
            let _ = store::write_json(&f, &n);
            v = Some(n);
        }
    }
    let v = v.unwrap_or_default();
    v["achievementpercentages"]["achievements"].as_array().into_iter().flatten()
        .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["percent"].as_f64().or_else(|| a["percent"].as_str()?.parse().ok())?))).collect()
}

/// takes out of the cache what wasn't fetched for long
fn sweep() {
    for n in util::listdir(&dir()) {
        let p = join(&dir(), &n);
        let old = fs::metadata(Path::new(&p)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > KEEP_DAYS * 86400);
        if old && (n.ends_with(".pic") || n.ends_with(".json")) {
            let _ = fs::remove_file(p);
        }
    }
}

/// for tests and pictures of the page: puts something into the cache
#[cfg(test)]
pub fn put(id: &str, steam: Value, play: Value) {
    fs::create_dir_all(dir()).unwrap();
    store::write_json(&join(&dir(), &format!("{id}.json")), &json!({"at": util::now_secs(), "steam": steam, "play": play})).unwrap();
}

#[cfg(test)]
pub fn put_picture(url: &str, img: &image::RgbaImage) {
    fs::create_dir_all(dir()).unwrap();
    img.save_with_format(file_of(url), image::ImageFormat::Png).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn a_shop_page_is_read() {
        let d = json!({"name": "Peak&amp;Co", "short_description": "Climb<br>the &quot;peak&quot;", "developers": ["A", "B"], "genres": [{"description": "Action"}, {}],
            "release_date": {"date": "17 Sep, 2020"}, "metacritic": {"score": 93}, "content_descriptors": {"ids": [3]},
            "screenshots": [{"path_thumbnail": "https://x/a.jpg", "path_full": "https://x/b.jpg"}, {"path_thumbnail": "file:///etc/passwd"}], "achievements": {"total": 49}});
        let a = read("7", &d, &json!({"median_forever": 1007}));
        assert_eq!((a.name.as_str(), a.text.as_str(), a.makers.as_str()), ("Peak&Co", "Climb the \"peak\"", "A, B"));
        assert_eq!((a.genres.len(), a.shots.len(), a.score, a.adult, a.achievements, a.typical), (1, 1, 93, true, 49, 1007));
        assert_eq!(read("7", &Value::Null, &Value::Null).shots.len(), 0);
    }

    #[test]
    fn a_game_is_recognised() {
        let h = scratch::home();
        let hits = [("1".to_string(), "Hollow Peak: Demo".to_string()), ("2".into(), "HOLLOW PEAK™".into())];
        assert_eq!(same(&hits, "Hollow  Peak"), Some("2".into()));
        assert_eq!((same(&hits, "Hollow"), same(&hits, "")), (None, None));
        let mut e = Entry { exe: scratch::put(&join(&h.dir, "g/bin/x64/g.exe"), "MZ"), name: "Hollow Peak".into(), ..Entry::new() };
        scratch::put(&join(&h.dir, "g/bin/steam_appid.txt"), "480");
        assert_eq!(number_beside(&e), None);
        scratch::put(&join(&h.dir, "g/steam_appid.txt"), "1234\r\n");
        assert_eq!(number_beside(&e), Some("1234".into()));
        // (no internet: an error, unless it's in the cache)
        assert!(look(&e, false).is_err());
        put("1234", json!({"name": "Hollow Peak"}), Value::Null);
        let Ok((id, Found::Game(a))) = look(&e, true) else { panic!() };
        assert_eq!((id.as_str(), a.name.as_str()), ("1234", "Hollow Peak"));
        e.steam = "-".into();
        assert_eq!(look(&e, false), Ok(("-".into(), Found::Nowhere)));
    }

    #[test]
    fn a_number_is_read_from_an_address() {
        for (s, n) in [("1145360", Some("1145360")), (" https://store.steampowered.com/app/1145360/Hades/ ", Some("1145360")), ("https://x/app/7?l=en", Some("7")), ("Hades 2", None), ("2 Hades", None), ("", None)] {
            assert_eq!(number_in(s).as_deref(), n, "{s}");
        }
    }

    /// asks the real shop: VESSEL_LIVE=1 cargo test about_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn about_live() {
        let _h = scratch::home();
        let a = look(&Entry { name: "Hades".into(), ..Entry::new() }, false).unwrap();
        let Found::Game(a) = a.1 else { panic!() };
        for url in [&a.wide[0], &a.wide[1], &a.shots[0].0, &a.shots[0].1] {
            let size = picture(url).map(|p| p.dimensions());
            println!("{size:?}, from the cache {:?}", fs::read(file_of(url)).map(|d| d.len()));
            assert!(size.is_some());
        }
        let list = saves::list(true).unwrap();
        println!("the list of save places: {} bytes, {:?}", list.len(), saves::find(&list, &a.app, ""));
        for name in ["Hades", "Celeste", "Portal 2", "Hades the game", "zzqqxx"] {
            match look(&Entry { name: name.into(), ..Entry::new() }, false) {
                Ok((id, Found::Game(a))) => println!("{id} {:?}\n   {} of its achievements' shares", About { shots: a.shots[..1].to_vec(), ..*a }, shares(&id).len()),
                other => println!("{name}: {other:?}"),
            }
        }
    }
}
