//! Strata in the desktop's language (#63).
//!
//! Monolith's language (Settings → General → Language, `general.language` in next.json), else the
//! system's (LC_ALL, LC_MESSAGES, LANG). One catalogue per language in `strata/i18n/<code>.json`,
//! built into the program (Strata is also installed without Monolith): each entry is the English
//! words as they are in the code, and what they are in that language. The English is the key:
//! `tr("Paste")` is "Paste" until a catalogue says otherwise, and what a catalogue lacks stays
//! English (never blank). Words with something put in them use `{}` in both:
//! `trf("{} selected", &[&n])`.
//!
//! `cargo test i18n` checks that every text the code asks for is in Spanish's catalogue (the first
//! one finished; add a language to WHOLE once it is), that translations keep the same `{}`s, and that no text drawn is left out of tr()/trf() (`python3 tools/i18n_check.py strata`
//! says the same from the Monolith folder).

use std::collections::HashMap;

/// a text in a table that can't call tr() (a `const`): the same text, marked as words for the
/// check; tr() it where it is drawn
macro_rules! words {
    ($s:literal) => {
        $s
    };
}
use std::sync::RwLock;

/// the languages, as Monolith has them: (code, its catalogue)
pub const CATALOGUES: &[(&str, &str)] = &[
    ("en", include_str!("../i18n/en.json")),
    ("cs", include_str!("../i18n/cs.json")),
    ("de", include_str!("../i18n/de.json")),
    ("el", include_str!("../i18n/el.json")),
    ("es", include_str!("../i18n/es.json")),
    ("fr", include_str!("../i18n/fr.json")),
    ("it", include_str!("../i18n/it.json")),
    ("ja", include_str!("../i18n/ja.json")),
    ("ko", include_str!("../i18n/ko.json")),
    ("nl", include_str!("../i18n/nl.json")),
    ("pl", include_str!("../i18n/pl.json")),
    ("pt", include_str!("../i18n/pt.json")),
    ("ro", include_str!("../i18n/ro.json")),
    ("ru", include_str!("../i18n/ru.json")),
    ("tr", include_str!("../i18n/tr.json")),
    ("uk", include_str!("../i18n/uk.json")),
    ("zh-CN", include_str!("../i18n/zh-CN.json")),
];

struct Cat {
    code: String,
    map: HashMap<String, &'static str>,
}
static CAT: RwLock<Option<Cat>> = RwLock::new(None);

/// the language to speak, as one of CATALOGUES' codes: STRATA_LANG, else Monolith's, else the system's
pub fn lang() -> String {
    if let Ok(l) = std::env::var("STRATA_LANG") {
        return of(&l);
    }
    // (tests find buttons by their English names, whatever this computer speaks)
    if cfg!(test) {
        return "en".into();
    }
    let conf = std::fs::read_to_string(crate::util::monolith_settings()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    if let Some(want) = conf.as_ref().and_then(|c| c["general"]["language"].as_str()).filter(|w| !w.is_empty() && *w != "auto") {
        return of(want);
    }
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty() && v != "C" && v != "POSIX").unwrap_or_default();
    of(&raw)
}

/// "es_ES.UTF-8", "zh_CN", "pt-BR" → a code Strata has ("en" when it has none)
fn of(raw: &str) -> String {
    let base = raw.split(['.', '@']).next().unwrap_or("").replace('_', "-");
    if base.eq_ignore_ascii_case("zh-CN") || base.eq_ignore_ascii_case("zh-SG") || base.eq_ignore_ascii_case("zh") {
        return "zh-CN".into();
    }
    let two = base.split('-').next().unwrap_or("").to_lowercase();
    CATALOGUES.iter().find(|l| l.0 == two).map_or("en".into(), |l| l.0.to_string())
}

/// a catalogue's entries, the empty ones and "_meta" left out
pub fn read(code: &str) -> HashMap<String, String> {
    let Some((_, text)) = CATALOGUES.iter().find(|c| c.0 == code) else { return HashMap::new() };
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    v.as_object()
        .map(|o| o.iter().filter(|(k, _)| !k.starts_with('_')).filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).filter(|(_, x)| !x.is_empty()).collect())
        .unwrap_or_default()
}

static CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Monolith's settings changed: the language is looked at again before the next word
pub fn refresh() {
    CHECKED.store(false, std::sync::atomic::Ordering::Relaxed);
}

fn ensure() {
    if CHECKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let code = lang();
    if CAT.read().ok().is_some_and(|c| c.as_ref().is_some_and(|c| c.code == code)) {
        return;
    }
    // (kept for the life of the program: read again only when the language changes)
    let map = if code == "en" { HashMap::new() } else { read(&code).into_iter().map(|(k, v)| (k, &*Box::leak(v.into_boxed_str()))).collect() };
    if let Ok(mut c) = CAT.write() {
        *c = Some(Cat { code, map });
    }
}

/// the language spoken now (as lang() said when it was last looked at: no file read)
pub fn code() -> String {
    ensure();
    CAT.read().ok().and_then(|c| c.as_ref().map(|c| c.code.clone())).unwrap_or_else(|| "en".into())
}

/// whether `tag` ("es", "pt_BR") is the language spoken, when that isn't English
pub fn speaks(tag: &str) -> bool {
    let code = code();
    code != "en" && of(tag) == code
}

/// `s` in the language spoken; `s` itself when there's no translation
pub fn tr(s: &str) -> &str {
    if s.is_empty() {
        return s;
    }
    ensure();
    let Ok(c) = CAT.read() else { return s };
    match c.as_ref().and_then(|c| c.map.get(s)) {
        Some(t) => t,
        None => s,
    }
}

/// `s` translated, then each `{}` in it filled from `args` in turn (what is put in is left as it
/// is: a file called "Music" stays "Music")
pub fn trf(s: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(s), args)
}

/// `{}`s filled in turn; `{0}`, `{1}`… by number (a language that says them in another order)
fn fill(t: &str, args: &[&dyn std::fmt::Display]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(t.len() + 16);
    let mut next = 0;
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if after[digits..].starts_with('}') && digits <= 2 {
            let k = if digits == 0 {
                next += 1;
                next - 1
            } else {
                after[..digits].parse().unwrap_or(usize::MAX)
            };
            match args.get(k) {
                Some(a) => {
                    let _ = write!(out, "{a}");
                }
                None => out.push_str(&rest[i..i + digits + 2]),
            }
            rest = &after[digits + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// how many things are put in a text: its `{}`s, or its `{0}`, `{1}`…
#[cfg(test)]
fn holes(t: &str) -> usize {
    t.matches("{}").count() + (0..10).filter(|k| t.contains(&format!("{{{k}}}"))).count()
}

/// "1 folder" / "3 folders": the words for one, or for more (each a text of its own, `{}` the number)
pub fn count(n: usize, one: &str, more: &str) -> String {
    trf(if n == 1 { one } else { more }, &[&n])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn load(text: &str) -> serde_json::Map<String, serde_json::Value> {
        serde_json::from_str::<serde_json::Value>(text).expect("a catalogue isn't valid JSON").as_object().cloned().unwrap()
    }

    /// every literal text the code puts in tr()/trf()/count(), and the plain-looking texts it
    /// draws without them (the tool does the reading: tools/i18n_check.py, the same rules)
    fn asked() -> (BTreeSet<String>, Vec<String>) {
        let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/i18n_check.py");
        let out = std::process::Command::new("python3").arg(&tool).arg("strata").arg("--list").output().expect("python3 runs tools/i18n_check.py");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mut keys = BTreeSet::new();
        let mut bare = Vec::new();
        for l in text.lines() {
            if let Some(k) = l.strip_prefix("K\t") {
                keys.insert(k.replace('⏎', "\n"));
            } else if let Some(b) = l.strip_prefix("B\t") {
                bare.push(b.to_string());
            }
        }
        (keys, bare)
    }

    /// the languages with every text translated; the others may lack some (those stay English)
    const WHOLE: &[&str] = &["es"];

    /// what the code asks for is in en.json, and in the languages that are complete; each
    /// translation, in any of them, keeps the English's `{}`s; nothing drawn is left English by
    /// being outside tr() (#63)
    #[test]
    fn i18n_every_text_is_translated() {
        let (keys, bare) = asked();
        assert!(keys.len() > 500, "the texts were read from the code ({})", keys.len());
        assert!(bare.is_empty(), "texts drawn without tr()/trf() (wrap them, or mark the line `// (not words)`):\n{}", bare.join("\n"));
        let en = load(CATALOGUES[0].1);
        let mut wrong = Vec::new();
        for k in &keys {
            if !en.contains_key(k) {
                wrong.push(format!("en: no \"{k}\""));
            }
        }
        for (code, text) in &CATALOGUES[1..] {
            let c = load(text);
            for k in &keys {
                match c.get(k).and_then(|v| v.as_str()) {
                    None | Some("") if WHOLE.contains(code) => wrong.push(format!("{code}: no \"{k}\"")),
                    None | Some("") => {}
                    Some(v) if holes(v) != k.matches("{}").count() => wrong.push(format!("{code}: \"{k}\" → \"{v}\": the {{}}s differ")),
                    _ => {}
                }
            }
            for k in c.keys() {
                if !k.starts_with('_') && !en.contains_key(k) {
                    wrong.push(format!("{code}: \"{k}\" isn't in en.json"));
                }
            }
        }
        assert!(wrong.is_empty(), "{} catalogue problems:\n{}", wrong.len(), wrong.iter().take(80).cloned().collect::<Vec<_>>().join("\n"));
    }

    /// a text a language lacks (an empty entry, or none) is said in English, not left blank
    #[test]
    fn i18n_what_is_missing_stays_english() {
        for (code, _) in CATALOGUES {
            assert!(read(code).values().all(|v| !v.trim().is_empty()), "{code} has a blank text");
        }
        assert_eq!(tr("no such text anywhere"), "no such text anywhere");
        assert_eq!(trf("no such text: {}", &[&3]), "no such text: 3");
        // (a job's title and its past tense go together: "Moviendo 3 elementos" → "Movido: …")
        let es = read("es");
        for v in ["Moving", "Copying", "Deleting", "Converting", "Extracting", "Installing", "Restoring", "Emptying", "Undoing", "Making"] {
            let verb = &es[v];
            for (k, x) in es.iter().filter(|(k, _)| k.starts_with(&format!("{v} ")) && !k.contains(": ") && *k != "Converting files") {
                assert!(x.starts_with(verb.as_str()), "\"{k}\" → \"{x}\" doesn't start with \"{verb}\"");
            }
        }
    }

    #[test]
    fn i18n_languages_and_fill_ins() {
        assert_eq!(of("es_ES.UTF-8"), "es");
        assert_eq!(of("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(of("pt_BR"), "pt");
        assert_eq!(of("xx_YY"), "en");
        assert_eq!(fill("{} of {}", &[&3, &"ten"]), "3 of ten");
        assert_eq!(fill("no blanks", &[]), "no blanks");
        assert_eq!(fill("{1} の {0}", &[&"a", &"b"]), "b の a");
        assert_eq!(fill("{x} {}", &[&1]), "{x} 1");
        assert_eq!(holes("{1} の {0}"), 2);
        // (Spanish has the side bar's words, the reporter's own screenshot: #63)
        let es = read("es");
        for k in ["Trash", "Drives", "Network", "Recent", "Connect…", "On the network…", "Home", "{} free", "New folder", "Paste", "Properties"] {
            assert!(es.get(k).is_some_and(|v| !v.is_empty()), "es: no \"{k}\"");
        }
    }
}
