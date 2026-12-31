//! A translation under each line of the lyrics (the Media page's Lyrics tab, the lyrics widget's Mask).
//!
//! From a file of yours beside the .lrc (song.lrc → song.es.lrc) when there is one, else by the
//! translator the capture menu uses (Settings → Screenshots → Translate with: Google's, or an
//! Ollama model on this PC). Off unless switched on; a song's words are sent once, what comes back
//! is kept in ~/.cache/monolith/lyrics. No answer, or a song already in that language: no lines.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lyrics::Lyrics;

/// a song's lines in another language, one for each of its own (None: nothing to show under it)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set { pub lang: String, pub waiting: bool, pub lines: Vec<Option<String>> }

/// the language to translate to, of a setting ("auto" and "": the shell's own)
pub fn lang(v: &Value) -> String {
    let t = v.as_str().unwrap_or("");
    if crate::translate::TO.iter().any(|l| l.0 == t) { t.to_string() } else { crate::i18n::lang() }
}

/// the tab's own: on, and to which language
pub fn tab(v: &Value) -> (bool, String) { (v["lyrics"]["translate"].as_bool() == Some(true), lang(&v["lyrics"]["translateTo"])) }

/// a lyrics widget's own: the language, when it's on
pub fn widget(o: &Value) -> Option<String> { (o["lyricsTranslate"].as_bool() == Some(true)).then(|| lang(&o["lyricsTranslateTo"])) }
/// what a lyrics widget shows under its lines: the language's lines as they are so far (None: off)
pub fn under<'a>(o: &Value, l: &'a Lyrics) -> Option<Option<&'a Set>> { widget(o).map(|w| l.tr.iter().find(|t| t.lang == w)) }
/// line `i` of it, when it's there (the same words again aren't said twice)
pub fn line<'a>(set: Option<&'a Set>, l: &Lyrics, i: usize) -> Option<&'a str> {
    let t = set?.lines.get(i)?.as_deref()?.trim();
    (!t.is_empty() && l.lines.get(i).is_some_and(|x| x.1.trim() != t)).then_some(t)
}

/// by a model on this PC (nothing goes out)
pub fn local(v: &Value) -> bool { v["capture"]["translator"].as_str() == Some("ollama") }

/// THE ONE PLACE THE WORDS ARE SENT FROM. Every request for a translation goes through here, so
/// a rule about going online is one line at its top (`local(v)`: nothing leaves this PC).
fn ask(texts: &[String], to: &str, v: &Value) -> Option<(Vec<String>, String)> {
    crate::translate::translate(texts, to, v).ok()
}

/// the files a translation may be in: beside the lyrics, with the language before the .lrc
pub fn beside(lrc: &Path, lang: &str) -> Vec<PathBuf> {
    let Some(stem) = lrc.file_stem().and_then(|s| s.to_str()) else { return Vec::new() };
    let two = lang.split('-').next().unwrap_or(lang);
    let mut out: Vec<PathBuf> = Vec::new();
    for l in [lang.to_string(), lang.replace('-', "_"), two.to_string()] { for l in [l.clone(), l.to_lowercase()] {
        let f = lrc.with_file_name(format!("{stem}.{l}.lrc"));
        if !out.contains(&f) { out.push(f); }
    } }
    out
}

/// a translation file's lines put with the song's: by their times (0.4 s either way, the nearest),
/// or one for one when it has no times and as many lines
pub fn matched(lines: &[(f32, String)], file: &str) -> Vec<Option<String>> {
    let (theirs, _) = crate::lyrics::parse_full(file);
    if theirs.is_empty() {
        let plain: Vec<&str> = file.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('[')).collect();
        if plain.len() != lines.iter().filter(|l| !l.1.trim().is_empty()).count() { return vec![None; lines.len()]; }
        let mut it = plain.into_iter();
        return lines.iter().map(|l| if l.1.trim().is_empty() { None } else { it.next().map(String::from) }).collect();
    }
    lines.iter().map(|(t, own)| {
        if own.trim().is_empty() { return None; }
        let near = theirs.iter().filter(|x| !x.1.trim().is_empty() && (x.0 - t).abs() <= 0.4).min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))?;
        Some(near.1.trim().to_string()).filter(|x| !same(x, own))
    }).collect()
}

/// two texts with the same letters: nothing gained by showing the second
fn same(a: &str, b: &str) -> bool {
    let l = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    l(a) == l(b)
}

/// the lines to send: each text once (a chorus comes back many times), and where each line's is
pub fn once(lines: &[(f32, String)]) -> (Vec<String>, Vec<Option<usize>>) {
    let mut texts: Vec<String> = Vec::new();
    let at = lines.iter().map(|(_, t)| {
        let t = t.trim();
        if !t.chars().any(char::is_alphabetic) { return None; }
        Some(texts.iter().position(|x| x == t).unwrap_or_else(|| { texts.push(t.to_string()); texts.len() - 1 }))
    }).collect();
    (texts, at)
}

/// what came back put under its lines; a song in that language already, a line left as it was: none
pub fn laid(texts: &[String], at: &[Option<usize>], out: &[String], from: &str, to: &str) -> Vec<Option<String>> {
    let two = |l: &str| l.split('-').next().unwrap_or("").to_lowercase();
    if out.len() != texts.len() || two(from) == two(to) && !(from.starts_with("zh") && from != to) { return vec![None; at.len()]; }
    at.iter().map(|k| k.and_then(|k| { let t = out[k].trim(); (!t.is_empty() && !same(t, &texts[k])).then(|| t.to_string()) })).collect()
}

fn folder() -> Option<PathBuf> {
    let base = std::env::var("XDG_CACHE_HOME").ok().filter(|x| x.starts_with('/')).map(PathBuf::from).or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("monolith/lyrics"))
}

/// a song's lines in `to` (on a thread: it reads files and may ask the translator)
pub fn get(l: &Lyrics, to: &str) -> Vec<Option<String>> {
    // (a file of yours beside the lyrics' own)
    if l.file && !l.path.is_empty() {
        for f in beside(Path::new(&l.path), to) {
            let Ok(t) = std::fs::read(&f) else { continue };
            let got = matched(&l.lines, &String::from_utf8_lossy(&t));
            if got.iter().any(Option::is_some) { return got; }
        }
    }
    let none = vec![None; l.lines.len()];
    let (texts, at) = once(&l.lines);
    if texts.is_empty() { return none; }
    let v: Value = (*crate::settings::current()).clone();
    // (kept from last time: by the words themselves, the language and who translated)
    let by = if local(&v) { format!("ollama {}", v["capture"]["translateModel"].as_str().unwrap_or("")) } else { "google".into() };
    let name = format!("{:x}.json", md5::compute(format!("{to}\u{1}{by}\u{1}{}", texts.join("\n"))));
    let kept = folder().map(|d| d.join(&name));
    if let Some(k) = kept.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        let out: Vec<String> = k["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        if out.len() == texts.len() { return laid(&texts, &at, &out, k["from"].as_str().unwrap_or(""), to); }
    }
    let Some((out, from)) = ask(&texts, to, &v) else { return none };
    if let Some(f) = &kept { keep(f, &json!({ "from": from, "lines": out })); }
    laid(&texts, &at, &out, &from, to)
}

/// kept on disk, the oldest let go past 300 songs
fn keep(f: &Path, v: &Value) {
    let Some(d) = f.parent() else { return };
    if std::fs::create_dir_all(d).is_err() { return; }
    let part = f.with_extension(format!("part{}", std::process::id()));
    if std::fs::write(&part, v.to_string()).is_err() || std::fs::rename(&part, f).is_err() { let _ = std::fs::remove_file(&part); return; }
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if all.len() > 300 { all.sort(); for (_, p) in all.iter().take(all.len() - 300) { let _ = std::fs::remove_file(p); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(l: &[(f32, &str)]) -> Vec<(f32, String)> { l.iter().map(|(t, x)| (*t, x.to_string())).collect() }

    #[test]
    fn the_file_beside_the_lyrics() {
        let f = beside(Path::new("/m/a.b/My song.lrc"), "es");
        assert_eq!(f, [PathBuf::from("/m/a.b/My song.es.lrc")]);
        let f = beside(Path::new("/m/song.lrc"), "zh-CN");
        assert!(f.contains(&"/m/song.zh-CN.lrc".into()) && f.contains(&"/m/song.zh_cn.lrc".into()) && f.contains(&"/m/song.zh.lrc".into()));
    }
    #[test]
    fn a_translation_file_goes_by_its_times() {
        let l = lines(&[(1.0, "one"), (4.0, ""), (6.0, "two"), (9.0, "three"), (20.0, "la la")]);
        let got = matched(&l, "[00:01.10]uno\n[00:06.30]dos\n[00:12.00]nada\n[00:20.00]La la!");
        assert_eq!(got, [Some("uno".into()), None, Some("dos".into()), None, None]);
        // (no times: one for one, or not at all)
        assert_eq!(matched(&l, "uno\n\ndos\ntres\ntra la")[3], Some("tres".into()));
        assert!(matched(&l, "uno\ndos").iter().all(Option::is_none));
    }
    #[test]
    fn a_chorus_is_sent_once() {
        let (t, at) = once(&lines(&[(1.0, "Hello"), (2.0, ""), (3.0, "you "), (4.0, "Hello"), (5.0, "♪ 12")]));
        assert_eq!(t, ["Hello", "you"]);
        assert_eq!(at, [Some(0), None, Some(1), Some(0), None]);
        let out = ["Hola".to_string(), "YOU".to_string()];
        assert_eq!(laid(&t, &at, &out, "en", "es"), [Some("Hola".into()), None, None, Some("Hola".into()), None]);
        assert!(laid(&t, &at, &out, "es", "es").iter().all(Option::is_none), "in that language already");
        assert!(laid(&t, &at, &out[..1], "en", "es").iter().all(Option::is_none), "a wrong count");
        assert!(laid(&t, &at, &out, "zh-CN", "zh-TW")[0].is_some() && laid(&t, &at, &out, "zh-CN", "zh-CN")[0].is_none());
    }
    #[test]
    fn off_until_it_is_switched_on() {
        assert!(!tab(&json!({})).0 && tab(&json!({"lyrics": {"translate": true, "translateTo": "de"}})) == (true, "de".into()));
        assert_eq!(widget(&json!({"lyricsStyle": "mask"})), None);
        assert_eq!(widget(&json!({"lyricsStyle": "pop"})), None);
        assert_eq!(widget(&json!({"lyricsStyle": "pop", "lyricsTranslate": true, "lyricsTranslateTo": "de"})), Some("de".into()));
        let l = Lyrics { lines: lines(&[(1.0, "Hello"), (2.0, "Ah")]), ..Lyrics::default() };
        let s = Set { lang: "es".into(), waiting: false, lines: vec![Some("Hola".into()), Some("Ah".into())] };
        assert_eq!((line(Some(&s), &l, 0), line(Some(&s), &l, 1), line(None, &l, 0), line(Some(&s), &l, 9)), (Some("Hola"), None, None, None));
        assert_eq!(widget(&json!({"lyricsStyle": "mask", "lyricsTranslate": true, "lyricsTranslateTo": "el"})), Some("el".into()));
    }
}
