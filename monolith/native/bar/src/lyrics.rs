//! A song's lyrics, as the shell finds them (core/Lyrics.qml): the file you picked for it, else a
//! .lrc beside the song, else lrclib.net (synced lines, or plain words); timed lines parsed from LRC.

use std::process::Command;

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State { #[default] None, Loading, Ok, Missing }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Lyrics {
    pub key: String, pub state: State, pub lines: Vec<(f32, String)>, pub plain: String,
    /// each line's words with when they're sung, from a file that says (enhanced LRC's
    /// <mm:ss.xx> stamps): empty for a line without (`words_of` works them out then)
    pub words: Vec<Vec<Word>>,
}

/// a word of a line: when it's sung, its text, a space after it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word { pub t: f32, pub text: String, pub space: bool }

/// the shell's key for a song's picked file: djb2-xor over the UTF-16 of "artist\u{1}title"
fn hash(t: &str) -> String {
    let mut h: u32 = 5381;
    for c in t.encode_utf16() { h = (h.wrapping_mul(33)) ^ c as u32; }
    format!("{h:x}")
}

/// a stamp "01:02.34" in seconds
fn stamp(t: &str) -> Option<f32> {
    let (m, sec) = t.split_once(':')?;
    Some(m.trim().parse::<f32>().ok()? * 60.0 + sec.trim().replacen(':', ".", 1).parse::<f32>().ok()?)
}

/// timed lines out of LRC, and each line's word times when it has them ("<00:01.23>word")
pub fn parse_full(lrc: &str) -> (Vec<(f32, String)>, Vec<Vec<Word>>) {
    let mut out: Vec<(f32, String, Vec<Word>)> = Vec::new();
    for l in lrc.lines() {
        let mut rest = l.trim();
        let mut times = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let Some(t) = stamp(&r[..end]) else { break };
            times.push(t);
            rest = &r[end + 1..];
        }
        // (word stamps <00:01.23> out of the text, kept as the words' times)
        let mut text = String::new();
        let mut words: Vec<Word> = Vec::new();
        let mut cur: Option<(f32, String)> = None;
        let mut tag: Option<String> = None;
        for ch in rest.chars() {
            match (&mut tag, ch) {
                (None, '<') => tag = Some(String::new()),
                (Some(tg), '>') => {
                    let t = stamp(tg);
                    tag = None;
                    if let Some((wt, wtext)) = cur.take() { if !wtext.trim().is_empty() { words.push(Word { t: wt, text: wtext.trim().to_string(), space: wtext.ends_with(char::is_whitespace) }); } }
                    if let Some(t) = t { cur = Some((t, String::new())); }
                }
                (Some(tg), c) => tg.push(c),
                (None, c) => { text.push(c); if let Some((_, w)) = &mut cur { w.push(c); } }
            }
        }
        if let Some((wt, wtext)) = cur.take() { if !wtext.trim().is_empty() { words.push(Word { t: wt, text: wtext.trim().to_string(), space: true }); } }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // (word times belong to one stamp's line: a line sung several times has none)
        let words = if times.len() == 1 { words } else { Vec::new() };
        for t in times { out.push((t, text.clone(), words.clone())); }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let words = out.iter().map(|x| x.2.clone()).collect();
    (out.into_iter().map(|x| (x.0, x.1)).collect(), words)
}

fn cjk(ch: char) -> bool { matches!(ch as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff | 0xff66..=0xff9f | 0xac00..=0xd7af) }

/// line `i`'s words and when each is sung: the file's own times, else worked out (the shell's
/// LyricPop): in order, each taking time for its length (a Chinese or Japanese character about as
/// long as two or three letters), over about as long as it takes to sing them, never past the next
/// line. Chinese and Japanese have no spaces: they come two characters at a time
pub fn words_of(l: &Lyrics, i: usize) -> Vec<Word> {
    if let Some(w) = l.words.get(i).filter(|w| !w.is_empty()) { return w.clone(); }
    let Some((at, text)) = l.lines.get(i) else { return Vec::new() };
    let mut out: Vec<Word> = Vec::new();
    for word in text.split_whitespace() {
        let chars: Vec<char> = word.chars().collect();
        if !chars.iter().any(|c| cjk(*c)) { out.push(Word { t: 0.0, text: word.to_string(), space: true }); continue; }
        let mut cur = String::new();
        for (k, ch) in chars.iter().enumerate() {
            cur.push(*ch);
            let next = chars.get(k + 1);
            let lone = next.is_some_and(|n| "、。，！？!?,.…・〜~」』）)】〉》".contains(*n));
            if cur.chars().count() >= 2 && !lone && next.is_some() { out.push(Word { t: 0.0, text: std::mem::take(&mut cur), space: false }); }
        }
        if !cur.is_empty() { out.push(Word { t: 0.0, text: cur, space: true }); }
    }
    let total: f32 = out.iter().map(|w| weight(&w.text)).sum::<f32>().max(1.0);
    // (over as long as this singer takes for that many letters (the song's own pace), never past
    // the next line. A fixed 75 ms a letter ran ahead of anyone singing slower: a slow line's
    // words were all in with half of it still to sing)
    let end = l.lines.get(i + 1).map_or(at + 4.0, |n| n.0);
    let span = ((end - at).max(0.3) * 0.92).min(total * pace(l) * 1.1).max(0.3);
    let mut before = 0.0;
    for w in &mut out { w.t = at + span * before / total; before += weight(&w.text); }
    out
}

/// how long a letter's worth takes (letters 1, Chinese and Japanese characters 2.5)
fn weight(t: &str) -> f32 { t.chars().map(|c| if cjk(c) { 2.5 } else if c.is_whitespace() { 0.0 } else { 1.0 }).sum::<f32>().max(1.0) }

/// how long this song's singer takes for a letter, seconds: from the lines sung one straight after
/// another (a line's time to the next is then about as long as singing it; one before a pause or
/// a solo is far longer, so the quicker third of them is taken). 75 ms with too few lines to tell
pub fn pace(l: &Lyrics) -> f32 {
    let mut r: Vec<f32> = l.lines.windows(2).filter(|w| !w[0].1.trim().is_empty()).map(|w| (w[1].0 - w[0].0) / weight(&w[0].1)).filter(|r| r.is_finite() && *r > 0.0).collect();
    if r.len() < 4 { return 0.075; }
    r.sort_by(|a, b| a.total_cmp(b));
    r[r.len() / 3].clamp(0.045, 0.3)
}

/// how many of line `i`'s words have been sung by `pos` (seconds)
pub fn words_due(l: &Lyrics, i: usize, pos: f64) -> usize { words_of(l, i).iter().filter(|w| (w.t as f64) <= pos).count() }

/// when the next line or word comes after `pos` (seconds), for a timer
pub fn next_after(l: &Lyrics, i: Option<usize>, pos: f64, words: bool) -> Option<f64> {
    let line = l.lines.iter().map(|x| x.0 as f64 - 0.25).find(|t| *t > pos);
    let word = if words { i.and_then(|i| words_of(l, i).into_iter().map(|w| w.t as f64).find(|t| *t > pos)) } else { None };
    match (line, word) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }
}

fn picked(key: &str) -> Option<String> {
    let v: serde_json::Value = (*crate::settings::current()).clone();
    v["lyrics"]["files"][format!("k{}", hash(key))].as_str().map(String::from).filter(|s| !s.is_empty())
}

/// the lyrics for a song (on a thread: it may ask lrclib.net)
pub fn fetch(m: &crate::widgets::Media) -> Lyrics {
    let key = format!("{}\u{1}{}", m.artist, m.title);
    let mut out = Lyrics { key: key.clone(), state: State::Missing, ..Default::default() };
    // the file you picked, or the song's own .lrc
    let song = m.url.strip_prefix("file://").map(|u| percent_decode(u)).unwrap_or_default();
    let beside = std::path::Path::new(&song).with_extension("lrc");
    for f in [picked(&key).map(std::path::PathBuf::from), (!song.is_empty()).then_some(beside)].into_iter().flatten() {
        if let Ok(t) = std::fs::read_to_string(&f) {
            if t.trim().is_empty() { continue; }
            (out.lines, out.words) = parse_full(&t);
            if out.lines.is_empty() { out.plain = t.trim().to_string(); }
            out.state = State::Ok;
            return out;
        }
    }
    // (the song's name goes to lrclib.net: not when Settings has online lyrics off)
    let v: serde_json::Value = (*crate::settings::current()).clone();
    if v["lyrics"]["online"].as_bool() == Some(false) { out.state = State::Missing; return out; }
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let mut u = format!("https://lrclib.net/api/get?artist_name={}&track_name={}", enc(&m.artist), enc(&m.title));
    if !m.album.is_empty() { u += &format!("&album_name={}", enc(&m.album)); }
    if m.len > 0.0 { u += &format!("&duration={}", m.len.round()); }
    let Some(o) = Command::new("curl").args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "12", "-A", "monolith (https://github.com/apolloKapa/monolith)", &u]).output().ok() else { return out };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) else { return out };
    (out.lines, out.words) = v["syncedLyrics"].as_str().map(parse_full).unwrap_or_default();
    out.plain = v["plainLyrics"].as_str().unwrap_or("").to_string();
    out.state = if !out.lines.is_empty() || !out.plain.is_empty() { State::Ok } else { State::Missing };
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() { if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; } }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// the line playing at `pos` (seconds)
pub fn index_at(lines: &[(f32, String)], pos: f64) -> Option<usize> {
    let mut i = None;
    for (k, (t, _)) in lines.iter().enumerate() { if (*t as f64) <= pos + 0.25 { i = Some(k); } else { break; } }
    i
}

/// a lyrics file picked for this song (zenity or kdialog), kept as the shell keeps it
pub fn pick(m: &crate::widgets::Media) -> bool {
    let key = format!("{}\u{1}{}", m.artist, m.title);
    let o = Command::new("sh").args(["-c", "if command -v zenity >/dev/null; then zenity --file-selection --title='Lyrics for this song' --file-filter='Lyrics (.lrc, .txt) | *.lrc *.LRC *.txt' --file-filter='All files | *'; elif command -v kdialog >/dev/null; then kdialog --title 'Lyrics for this song' --getopenfilename \"$HOME\" 'Lyrics (*.lrc *.txt)'; else notify-send -a Monolith 'No file chooser' 'Install zenity or kdialog to pick a lyrics file'; fi"]).output();
    let Some(path) = o.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|p| !p.is_empty()) else { return false };
    crate::settings::write(&format!("lyrics.files.k{}", hash(&key)), path.into())
}

#[cfg(test)]
mod word_tests {
    use super::*;
    fn song(lines: &[(f32, &str)]) -> Lyrics { Lyrics { lines: lines.iter().map(|(t, x)| (*t, x.to_string())).collect(), ..Default::default() } }

    #[test]
    fn slow_singer_words_keep_pace() {
        // (30-letter lines 4 s apart: the last word comes near the end of the line, not halfway)
        let l = song(&[(10.0, "slowly the evening comes to me"), (14.0, "under a sky made of old songs"), (18.0, "nothing to say and all to hold"),
            (22.0, "every word sung like a promise"), (26.0, "and the night keeps all of it"), (30.0, "end")]);
        let w = words_of(&l, 1);
        let last = w.last().unwrap().t;
        assert!(last > 14.0 + 2.8 && last < 18.0, "last word at {last}");
        assert_eq!(words_due(&l, 1, 15.0), 3, "{w:?}");
    }

    #[test]
    fn line_before_a_solo_is_sung_at_the_songs_pace() {
        // (the same singer, then 20 s of guitar: the words don't crawl across the solo)
        let l = song(&[(10.0, "slowly the evening comes to me"), (14.0, "under a sky made of old songs"), (18.0, "nothing to say and all to hold"),
            (22.0, "every word sung like a promise"), (26.0, "and the night keeps all of it"), (46.0, "end")]);
        let last = words_of(&l, 4).last().unwrap().t;
        assert!(last > 26.0 + 2.5 && last < 26.0 + 4.5, "last word at {last}");
    }
    #[test]
    fn enhanced_lrc_words() {
        let (lines, words) = parse_full("[00:10.00]<00:10.00>Hello <00:10.50>big <00:11.20>world\n[00:12.00]plain line");
        assert_eq!(lines, vec![(10.0, "Hello big world".to_string()), (12.0, "plain line".to_string())]);
        assert_eq!(words[0].iter().map(|w| (w.t, w.text.as_str())).collect::<Vec<_>>(), vec![(10.0, "Hello"), (10.5, "big"), (11.2, "world")]);
        assert!(words[1].is_empty());
    }
    #[test]
    fn estimated_words_in_order_and_before_next_line() {
        let l = Lyrics { lines: vec![(10.0, "one two three".into()), (12.0, "我让这口味陶醉".into()), (20.0, "x".into())], words: vec![vec![], vec![], vec![]], ..Default::default() };
        let w = words_of(&l, 0);
        assert_eq!(w.len(), 3);
        assert!(w[0].t == 10.0 && w[1].t > w[0].t && w[2].t > w[1].t && w[2].t < 12.0);
        let c = words_of(&l, 1);
        assert_eq!(c.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["我让", "这口", "味陶", "醉"]);
        assert_eq!(words_due(&l, 0, 10.0), 1);
        assert_eq!(next_after(&l, Some(0), 10.0, true), Some(w[1].t as f64));
    }
}
