//! Achievements, from what your own Steam keeps on this PC. It does that for the games you have there; nothing is
//! asked of Steam's servers for it, and nothing is made up for games it doesn't keep any for.

use crate::{runners, util};
use crate::util::{join, joins};
use std::fs;

#[derive(Clone, Debug, PartialEq)]
pub struct Achievement {
    /// its name inside the game (what the players' shares go by)
    pub key: String,
    pub name: String,
    pub text: String,
    /// what it's for is kept secret until you have it
    pub hidden: bool,
    pub icon: String,
    /// when you got it (0: have it, but not known when)
    pub got: Option<i64>,
}

/// Valve's binary key/values
#[derive(Debug, PartialEq)]
enum Node {
    Map(Vec<(String, Node)>),
    Text(String),
    Int(i64),
}

impl Node {
    fn get(&self, k: &str) -> Option<&Node> {
        self.items().iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v)
    }
    fn items(&self) -> &[(String, Node)] {
        if let Node::Map(m) = self { m } else { &[] }
    }
    fn text(&self) -> &str {
        if let Node::Text(s) = self { s } else { "" }
    }
    fn int(&self) -> i64 {
        match self {
            Node::Int(i) => *i,
            Node::Text(s) => s.trim().parse().unwrap_or(0),
            Node::Map(_) => 0,
        }
    }
}

/// None: it isn't one, or it ends too early
fn parse(b: &[u8]) -> Option<Node> {
    fn text<'a>(b: &mut &'a [u8]) -> Option<std::borrow::Cow<'a, str>> {
        let n = b.iter().position(|c| *c == 0)?;
        let s = String::from_utf8_lossy(&b[..n]);
        *b = &b[n + 1..];
        Some(s)
    }
    fn number(b: &mut &[u8], n: usize) -> Option<i64> {
        let v = b.get(..n)?;
        *b = &b[n..];
        Some(if n == 4 { i32::from_le_bytes(v.try_into().ok()?) as i64 } else { i64::from_le_bytes(v.try_into().ok()?) })
    }
    fn map(b: &mut &[u8], deep: usize) -> Option<Node> {
        let mut out = vec![];
        while let Some((kind, rest)) = b.split_first() {
            *b = rest;
            if *kind == 8 {
                return Some(Node::Map(out));
            }
            let k = text(b)?.into_owned();
            out.push((k, match kind {
                0 if deep < 32 => map(b, deep + 1)?,
                1 => Node::Text(text(b)?.into_owned()),
                2 | 3 | 4 | 6 => Node::Int(number(b, 4)?),
                7 | 10 => Node::Int(number(b, 8)?),
                _ => return None,
            }));
        }
        // (the outermost one may just end)
        (deep == 0).then_some(Node::Map(out))
    }
    map(&mut { b }, 0)
}

fn read(schema: &[u8], mine: Option<&[u8]>) -> Option<Vec<Achievement>> {
    let schema = parse(schema)?;
    let mine = mine.and_then(parse);
    let mine = mine.as_ref().and_then(|m| m.items().first()).map(|m| &m.1);
    let mut out = vec![];
    for (n, stat) in schema.items().first()?.1.get("stats")?.items() {
        let Some(bits) = stat.get("bits") else { continue };
        let have = mine.and_then(|m| m.get(n));
        let data = have.and_then(|h| h.get("data")).map_or(0, Node::int);
        let times = have.and_then(|h| h.get("AchievementTimes"));
        for (bit, a) in bits.items() {
            let Some(shown) = a.get("display") else { continue };
            let say = |k: &str| match shown.get(k) {
                Some(Node::Text(s)) => s.clone(),
                Some(m) => m.get("english").map_or(String::new(), |e| e.text().to_string()),
                None => String::new(),
            };
            let got = bit.parse::<u32>().is_ok_and(|b| b < 32 && data >> b & 1 == 1);
            let icon = shown.get(if got { "icon" } else { "icon_gray" }).map_or("", Node::text);
            out.push(Achievement {
                key: a.get("name").map_or(String::new(), |n| n.text().into()),
                name: say("name"),
                text: say("desc"),
                hidden: shown.get("hidden").is_some_and(|h| h.int() == 1),
                icon: icon.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect(),
                got: got.then(|| times.and_then(|t| t.get(bit)).map_or(0, Node::int)),
            });
        }
    }
    Some(out)
}

/// a game's achievements as Steam has them here, those you have first (the newest on top). None: it keeps none
pub fn of(app: &str) -> Option<Vec<Achievement>> {
    if !crate::about::is_number(app) {
        return None;
    }
    for root in runners::steam_roots() {
        let dir = joins(&[&root, "appcache", "stats"]);
        let Ok(schema) = fs::read(join(&dir, &format!("UserGameStatsSchema_{app}.bin"))) else { continue };
        // (more than one account on this PC: the one that played it last)
        let end = format!("_{app}.bin");
        let mine = util::listdir(&dir).into_iter().filter(|n| n.starts_with("UserGameStats_") && n.ends_with(&end)).map(|n| join(&dir, &n))
            .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
        let mine = mine.and_then(|p| fs::read(p).ok());
        if let Some(mut all) = read(&schema, mine.as_deref()).filter(|a| !a.is_empty()) {
            all.sort_by_key(|a| std::cmp::Reverse(a.got));
            return Some(all);
        }
    }
    None
}

pub fn icon_url(app: &str, icon: &str) -> String {
    format!("https://shared.steamstatic.com/community_assets/images/apps/{app}/{icon}")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::util::scratch;

    fn map(k: &str, inside: &[Vec<u8>]) -> Vec<u8> {
        [b"\0", k.as_bytes(), b"\0", &inside.concat(), b"\x08"].concat()
    }
    fn text(k: &str, v: &str) -> Vec<u8> {
        [b"\x01", k.as_bytes(), b"\0", v.as_bytes(), b"\0"].concat()
    }
    fn int(k: &str, v: i32) -> Vec<u8> {
        [b"\x02", k.as_bytes(), b"\0", &v.to_le_bytes()].concat()
    }

    /// Steam's two files about game 1234: `n` achievements, the first and the third are there
    pub fn put(home: &str, n: usize) {
        let bits: Vec<Vec<u8>> = (0..n).map(|i| map(&i.to_string(), &[
            text("name", &format!("ACH_{i}")),
            map("display", &[
                map("name", &[text("english", &format!("Peak number {}", i + 1)), text("german", "Gipfel")]),
                map("desc", &[text("english", "Climb it without a rope")]),
                text("hidden", if i == 3 { "1" } else { "0" }),
                text("icon", &format!("c{i}.jpg")), text("icon_gray", &format!("g{i}.jpg")),
            ])])).collect();
        let schema = [map("1234", &[text("gamename", "Hollow Peak"), map("stats", &[map("1", &[int("type_int", 1)]), map("2", &[map("bits", &bits)])])]), vec![8]].concat();
        let mine = [map("cache", &[int("crc", 5), map("2", &[int("data", 0b101), map("AchievementTimes", &[int("0", 1_700_000_000), int("2", 1_720_000_000)])])]), vec![8]].concat();
        let d = join(home, ".local/share/Steam/appcache/stats");
        fs::create_dir_all(&d).unwrap();
        fs::write(join(&d, "UserGameStatsSchema_1234.bin"), schema).unwrap();
        fs::write(join(&d, "UserGameStats_77_1234.bin"), mine).unwrap();
    }

    #[test]
    fn steams_own_files_are_read() {
        let h = scratch::home();
        assert_eq!(of("1234"), None);
        put(&h.dir, 4);
        let a = of("1234").unwrap();
        assert_eq!(a.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["ACH_2", "ACH_0", "ACH_1", "ACH_3"]);
        assert_eq!((a[0].got, a[0].name.as_str(), a[0].icon.as_str()), (Some(1_720_000_000), "Peak number 3", "c2.jpg"));
        assert_eq!((a[2].got, a[2].icon.as_str(), a[2].hidden, a[3].hidden), (None, "g1.jpg", false, true));
        assert_eq!(of("../1234"), None);
    }

    #[test]
    fn a_damaged_file_is_no_trouble() {
        let whole = [map("1", &[map("stats", &[map("2", &[int("data", 1)])])]), vec![8]].concat();
        assert!(parse(&whole).is_some());
        for n in 1..whole.len() - 2 {
            let _ = parse(&whole[..n]);
        }
        assert_eq!(parse(b"\x09x\0"), None);
        assert_eq!(parse(&b"\0a\0".repeat(5000)), None);
    }

    /// this PC's own files, counted only
    #[test]
    #[ignore]
    fn real_files() {
        let d = std::env::var("VESSEL_STATS").unwrap();
        let (mut n, mut got, mut all) = (0, 0, 0);
        for f in util::listdir(&d).iter().filter(|f| f.starts_with("UserGameStatsSchema_")) {
            let app = f.trim_start_matches("UserGameStatsSchema_").trim_end_matches(".bin");
            let mine = util::listdir(&d).into_iter().find(|m| m.starts_with("UserGameStats_") && m.ends_with(&format!("_{app}.bin")));
            let a = read(&fs::read(join(&d, f)).unwrap(), mine.map(|m| fs::read(join(&d, &m)).unwrap()).as_deref()).unwrap_or_default();
            n += 1;
            all += a.len();
            got += a.iter().filter(|a| a.got.is_some()).count();
        }
        println!("{n} games, {all} achievements, {got} there");
    }
}
