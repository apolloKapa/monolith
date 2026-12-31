//! Monolith in your language (Settings → General → Language, `general.language`).
//!
//! One catalogue per language in the shell's folder, `i18n/<code>.json`: each entry is the
//! English words as they appear in the code, and what they are in that language. The English is
//! the key, so there's nothing to look up while writing code: `tr("Settings")` is "Settings" until
//! a catalogue says otherwise, and anything a catalogue lacks stays English (never blank, never a
//! key). Changing the language takes effect at once: the catalogue is read again when the setting
//! changes, and everything is drawn again (palette_check).
//!
//! Words with something put in them use `{}` in both: `trf("{} updates", &[n])`.
//!
//! Contributors: dev/TRANSLATING.md; `cargo test i18n` checks every catalogue (valid, no stray
//! keys, the same `{}`s as the English) and prints how much of each is done.

use std::collections::HashMap;
use std::sync::RwLock;

/// The languages Monolith comes in: (code, its name in English, its own name)
pub const LANGS: &[(&str, &str, &str)] = &[
    ("en", "English", "English"),
    ("el", "Greek", "Ελληνικά"),
    ("tr", "Turkish", "Türkçe"),
    ("es", "Spanish", "Español"),
    ("cs", "Czech", "Čeština"),
    ("it", "Italian", "Italiano"),
    ("fr", "French", "Français"),
    ("de", "German", "Deutsch"),
    ("pt", "Portuguese", "Português"),
    ("pl", "Polish", "Polski"),
    ("nl", "Dutch", "Nederlands"),
    ("ro", "Romanian", "Română"),
    ("uk", "Ukrainian", "Українська"),
    ("ru", "Russian", "Русский"),
    ("ja", "Japanese", "日本語"),
    ("ko", "Korean", "한국어"),
    ("zh-CN", "Chinese (Simplified)", "简体中文"),
];

struct Cat { code: String, map: HashMap<String, &'static str> }
static CAT: RwLock<Option<Cat>> = RwLock::new(None);

/// the language picked (or the system's, from LANG, when none is: "auto"), as one of LANGS
pub fn lang() -> String {
    let v = crate::settings::current();
    let want = v["general"]["language"].as_str().unwrap_or("auto").to_string();
    if want != "auto" && !want.is_empty() { return want; }
    system()
}

/// the system's language (LC_ALL, LC_MESSAGES, LANG), as one of LANGS; English when it isn't one
pub fn system() -> String {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty() && v != "C" && v != "POSIX").unwrap_or_default();
    let base = raw.split(['.', '@']).next().unwrap_or("").replace('_', "-");
    if base.eq_ignore_ascii_case("zh-CN") || base.eq_ignore_ascii_case("zh-SG") || base.eq_ignore_ascii_case("zh") { return "zh-CN".into(); }
    let two = base.split('-').next().unwrap_or("").to_lowercase();
    LANGS.iter().find(|l| l.0 == two).map_or("en".into(), |l| l.0.to_string())
}

fn dir() -> Option<std::path::PathBuf> { crate::helper::shell_dir().map(|d| d.join("i18n")) }

/// a catalogue's entries (the "_meta" entry left out)
pub fn read(code: &str) -> HashMap<String, String> {
    let Some(d) = dir() else { return HashMap::new() };
    let Ok(t) = std::fs::read_to_string(d.join(format!("{code}.json"))) else { return HashMap::new() };
    let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
    v.as_object().map(|o| o.iter().filter(|(k, _)| !k.starts_with('_')).filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).filter(|(_, x)| !x.is_empty()).collect()).unwrap_or_default()
}

static CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the settings changed: the language is looked at again (before the next word is written)
pub fn refresh() { CHECKED.store(false, std::sync::atomic::Ordering::Relaxed); }

/// the catalogue for the language now (read again when it changes)
fn ensure() {
    if CHECKED.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
    let code = lang();
    if CAT.read().ok().is_some_and(|c| c.as_ref().is_some_and(|c| c.code == code)) { return; }
    crate::wmanga::forget();
    let map: HashMap<String, &'static str> = if code == "en" { HashMap::new() } else {
        // (each translation kept for the life of the shell: a few hundred short strings, read
        // again only when the language changes)
        read(&code).into_iter().map(|(k, v)| (k, &*Box::leak(v.into_boxed_str()))).collect()
    };
    if let Ok(mut c) = CAT.write() { *c = Some(Cat { code, map }); }
}

/// called each second: whether the language picked isn't the one shown (then everything is drawn
/// again, in it)
pub fn tick() -> bool {
    let code = lang();
    let shown = CAT.read().ok().and_then(|c| c.as_ref().map(|c| c.code.clone()));
    if shown.as_deref() == Some(code.as_str()) { return false; }
    refresh();
    ensure();
    shown.is_some()
}

thread_local! { static AS_IT_IS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// `f` with nothing of what it draws looked up (words that aren't the shell's own: a screenshot
/// translated into English says "Settings", and the shell in Greek mustn't make it Greek)
pub fn as_it_is<T>(f: impl FnOnce() -> T) -> T { let was = AS_IT_IS.with(|a| a.replace(true)); let r = f(); AS_IT_IS.with(|a| a.set(was)); r }

/// "Clear" on a button (empty this), and "Clear" of the sky: one word in English, two in most
/// languages. Every button said the weather's ("快晴", a cloudless sky, over the notifications),
/// and see-through glass too, which "Clear" itself is for
pub fn clear() -> &'static str { apart("Clear (button)", "Clear") }
pub fn clear_sky() -> &'static str { apart("Clear sky", "Clear") }
fn apart(key: &'static str, english: &'static str) -> &'static str {
    ensure();
    CAT.read().ok().and_then(|c| c.as_ref().and_then(|c| c.map.get(key).copied())).unwrap_or(english)
}

/// a word in capitals, as your language writes them: Greek ones have no accent ("ΔΕΚΕΜΒΡΙΟΣ", not
/// "ΔΕΚΈΜΒΡΙΟΣ"), and Turkish i is İ
pub trait Caps { fn caps(&self) -> String; }
impl Caps for str {
    fn caps(&self) -> String {
        if self.is_ascii() && !self.contains('i') { return self.to_uppercase(); }
        let turkish = self.contains('i') && lang_now() == "tr";
        let up = if turkish { self.replace('i', "İ").to_uppercase() } else { self.to_uppercase() };
        // (Ϊ and Ϋ keep their dots: they say the two letters are apart)
        up.chars().map(|c| match c { 'Ά' => 'Α', 'Έ' => 'Ε', 'Ή' => 'Η', 'Ί' => 'Ι', 'Ό' => 'Ο', 'Ύ' => 'Υ', 'Ώ' => 'Ω', c => c }).filter(|c| *c != '\u{301}' || !self.chars().any(|x| matches!(x, 'ΐ' | 'ΰ'))).collect()
    }
}
/// the language the words in use are of ("en" when there are none)
fn lang_now() -> String { ensure(); CAT.read().ok().and_then(|c| c.as_ref().map(|c| c.code.clone())).unwrap_or_else(|| "en".into()) }

/// what's drawn: looked up, unless it's drawn as it is (`as_it_is`)
pub fn drawn(s: &str) -> &str { if AS_IT_IS.with(|a| a.get()) { s } else { tr(s) } }

/// a text that isn't the shell's (a song's title, an app's button, a window's) and is one of its
/// words by chance: an invisible mark after it, so it's never looked up. A song called "Home" was
/// "Accueil" in French, and an app's "Clear" the weather's
pub fn theirs(s: &str) -> String { if tr(s) == s { s.to_string() } else { format!("{s}{MARK}") } }
/// the text itself again (to look a song's lyrics up by)
pub fn ours(s: &str) -> &str { s.trim_end_matches(MARK) }
const MARK: char = '\u{2060}';

/// `s` in the language picked; `s` itself when there's no translation (also inside `as_it_is`:
/// asked for by name. "5 min" beside a notification stayed English in the bell's list)
pub fn tr<'a>(s: &'a str) -> &'a str {
    if s.is_empty() { return s; }
    ensure();
    let Ok(c) = CAT.read() else { return s };
    let Some(cat) = c.as_ref().filter(|c| !c.map.is_empty()) else { return s };
    match cat.map.get(s) { Some(t) => t, None => renamed(cat, s).or_else(|| numbered(cat, s)).unwrap_or_else(|| { missed(s); s }) }
}

/// MONOLITH_I18N_MISSES=FILE: every text asked for that this language hasn't, once each, a line
/// each (what Settings really draws, whichever way the code puts it together)
fn missed(s: &str) {
    static TO: std::sync::OnceLock<Option<std::sync::Mutex<(std::fs::File, std::collections::HashSet<String>)>>> = std::sync::OnceLock::new();
    let to = TO.get_or_init(|| std::fs::File::create(std::env::var_os("MONOLITH_I18N_MISSES")?).ok().map(|f| std::sync::Mutex::new((f, Default::default()))));
    let Some(Ok(mut m)) = to.as_ref().map(|m| m.lock()) else { return };
    if s.chars().filter(|c| c.is_ascii_lowercase()).count() > 2 && m.1.insert(s.to_string()) { use std::io::Write; let _ = writeln!(m.0, "{}", s.replace('\n', "⏎")); }
}

/// a text Settings says with the desktop's name in place of niri's ("DriftWM can't mirror screens
/// yet"): the niri one's translation, the name put back in it. Kept once made
fn renamed(cat: &Cat, s: &str) -> Option<&'static str> {
    static MADE: std::sync::Mutex<Option<std::collections::HashMap<String, &'static str>>> = std::sync::Mutex::new(None);
    let wm = crate::prefs::wm_name()?;
    if !s.contains(wm) { return None; }
    let mut g = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(Default::default);
    let key = format!("{}\u{1}{s}", cat.code);
    if let Some(t) = m.get(&key) { return Some(t); }
    let t = cat.map.get(&s.replace(wm, "niri"))?;
    let made: &'static str = Box::leak(t.replace("niri", wm).into_boxed_str());
    m.insert(key, made);
    Some(made)
}

/// a text with its numbers in it ("Workspace 3", as a shortcut's name comes from keys.py; "2 h 5
/// min"): the translation of "Workspace {}" / "{} h {} min", the numbers put back. Kept once made
/// (short numbers only, so what's kept stays small)
fn numbered(cat: &Cat, s: &str) -> Option<&'static str> {
    static MADE: std::sync::Mutex<Option<std::collections::HashMap<String, &'static str>>> = std::sync::Mutex::new(None);
    let (key, nums) = numbers_out(s)?;
    let t = cat.map.get(&key)?;
    let mut g = MADE.lock().unwrap_or_else(|e| e.into_inner());
    Some(g.get_or_insert_with(Default::default).entry(format!("{}\u{1}{s}", cat.code)).or_insert_with(|| {
        Box::leak(nums.iter().fold(t.to_string(), |t, n| t.replacen("{}", n, 1)).into_boxed_str())
    }))
}

/// "2 h 5 min" → "{} h {} min" and its numbers; None with none in it, or one of 4 digits or more
fn numbers_out(s: &str) -> Option<(String, Vec<&str>)> {
    if s.contains("{}") { return None; }
    let (mut key, mut nums, mut rest) = (String::with_capacity(s.len() + 4), Vec::new(), s);
    while let Some(i) = rest.find(|c: char| c.is_ascii_digit()) {
        let n = rest[i..].bytes().take_while(|b| b.is_ascii_digit()).count();
        if n > 3 { return None; }
        key.push_str(&rest[..i]);
        key.push_str("{}");
        nums.push(&rest[i..i + n]);
        rest = &rest[i + n..];
    }
    key.push_str(rest);
    (!nums.is_empty()).then_some((key, nums))
}

/// `s` translated, then each `{}` in it filled from `args` in turn
pub fn trf(s: &str, args: &[&dyn std::fmt::Display]) -> String {
    let t = tr(s);
    let mut out = String::with_capacity(t.len() + 16);
    let mut it = args.iter();
    let mut rest = t;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        // (what's put in is translated too when it's one of the shell's words: "minutes")
        match it.next() { Some(a) => { let v = a.to_string(); out.push_str(tr(&v)); } None => out.push_str("{}") }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// whether a line may break before `c` with no space (Chinese and Japanese are written without
/// spaces between words: a line breaks between any two of their characters)
pub fn cjk(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef | 0x3000..=0x303f)
}

/// `t` in the pieces a line may break between: (a space before it, the piece). Words, as
/// split_whitespace gives them, with Chinese/Japanese characters each a piece of their own
/// (punctuation like 。、 stays with the character before it: never at the start of a line)
pub fn units(t: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    for w in t.split_whitespace() {
        if !w.chars().any(cjk) { out.push((true, w)); continue; }
        let mut first = true;
        let mut start = 0;
        let idx: Vec<(usize, char)> = w.char_indices().collect();
        for (n, &(i, c)) in idx.iter().enumerate() {
            let next = idx.get(n + 1).map(|x| x.1);
            let closing = |c: char| matches!(c, '。' | '、' | '，' | '．' | '：' | '；' | '！' | '？' | '）' | '」' | '』' | '・' | 'ー' | '々' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ' | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ッ' | 'ャ' | 'ュ' | 'ョ' | ')' | ',' | '.' | ':' | '!' | '?');
            let opening = |c: char| matches!(c, '（' | '「' | '『' | '(');
            // (a break after c when c or the next one is CJK, the next isn't closing punctuation,
            // and c isn't an opening bracket)
            let brk = match next { None => true, Some(nx) => (cjk(c) || cjk(nx)) && !closing(nx) && !opening(c) };
            if brk {
                let end = i + c.len_utf8();
                out.push((first, &w[start..end]));
                first = false;
                start = end;
            }
        }
    }
    out
}

/// the line so far with `piece` added (a space between when it had one)
pub fn join(cur: &str, (space, piece): (bool, &str)) -> String { if cur.is_empty() { piece.to_string() } else if space { format!("{cur} {piece}") } else { format!("{cur}{piece}") } }

/// whether the language now writes in a script the usual text fonts may lack (CJK): the shell
/// then finds a font for those letters itself (Painter's spare fonts), as it does for song titles
#[allow(dead_code)]
pub fn needs_cjk() -> bool { matches!(lang().as_str(), "ja" | "ko" | "zh-CN") }

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn capitals_without_accents() {
        use super::Caps;
        assert_eq!("Δεκέμβριος".caps(), "ΔΕΚΕΜΒΡΙΟΣ");
        assert_eq!("Μπαταρία".caps(), "ΜΠΑΤΑΡΙΑ");
        assert_eq!("Mär".caps(), "MÄR");
        assert_eq!("Déc".caps(), "DÉC");
    }

    fn catalogue_dir() -> std::path::PathBuf { std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../shell/i18n") }
    fn load(code: &str) -> serde_json::Map<String, serde_json::Value> {
        let t = std::fs::read_to_string(catalogue_dir().join(format!("{code}.json"))).unwrap_or_else(|_| panic!("{code}.json missing"));
        serde_json::from_str::<serde_json::Value>(&t).unwrap_or_else(|e| panic!("{code}.json isn't valid JSON: {e}")).as_object().cloned().unwrap()
    }

    /// every language has a catalogue; each is valid, has only keys the English one has, keeps
    /// each entry's `{}`s, and says its own name; how much of each is done is printed
    #[test]
    fn catalogues_complete_and_consistent() {
        let en = load("en");
        let keys: Vec<&String> = en.keys().filter(|k| !k.starts_with('_')).collect();
        assert!(keys.len() > 100, "the English catalogue lists the shell's words ({})", keys.len());
        for (code, _, native) in LANGS {
            let c = load(code);
            assert_eq!(c["_meta"]["native"].as_str(), Some(*native), "{code}: _meta.native");
            let mut done = 0;
            for (k, v) in &c {
                if k.starts_with('_') { continue; }
                assert!(en.contains_key(k), "{code}: \"{k}\" isn't in en.json");
                let v = v.as_str().unwrap_or_else(|| panic!("{code}: \"{k}\" isn't text"));
                if v.is_empty() { continue; }
                assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "{code}: \"{k}\" → \"{v}\": the {{}}s differ");
                done += 1;
            }
            eprintln!("i18n {code}: {done}/{} ({:.0} %)", keys.len(), done as f32 * 100.0 / keys.len() as f32);
        }
    }

    /// every title, description and button of Settings' rows is in the catalogues (the English one;
    /// Spanish has them all). Two dozen never got in, and stayed English in every language
    #[test]
    fn settings_rows_are_in_the_catalogue() {
        let (en, es) = (load("en"), load("es"));
        let src = include_str!("prefs.rs");
        let mut left = Vec::new();
        for mark in ["title: \"", "desc: \"", "label: \""] {
            for (i, _) in src.match_indices(mark) {
                let rest = &src[i + mark.len()..];
                let (mut t, mut esc) = (String::new(), false);
                for ch in rest.chars() {
                    if esc { t.push(ch); esc = false; } else if ch == '\\' { esc = true; } else if ch == '"' { break; } else { t.push(ch); }
                }
                // (a command and nothing else; a name or a sign)
                let words = t.chars().filter(|c| c.is_ascii_lowercase()).count() > 2;
                let command = t.split("  ·  ").all(|c| c.starts_with("monolith ") && !c.contains('('));
                // (escapes other than quotes: \u{…}, \n. Not looked at)
                if !words || command || rest[..rest.find("\", ").unwrap_or(0)].contains("\\u{") { continue; }
                if t == "GitHub" { continue; }
                if [&en, &es].iter().any(|c| c.get(&t).and_then(|v| v.as_str()).is_none_or(str::is_empty)) { left.push(t); }
            }
        }
        left.sort(); left.dedup();
        assert!(left.is_empty(), "not in en.json or es.json: {left:#?}");
    }

    /// dates are put together from these names, whole and short: every language has them all.
    /// (The side panel and the widget clocks wrote the English ones, or cut the short ones out
    /// of them: #56)
    #[test]
    fn every_language_names_the_days_and_the_months() {
        let names = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat",
            "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
            "Jan", "Feb", "Mar", "Apr", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        for (code, _, _) in LANGS {
            let c = load(code);
            for n in names {
                assert!(c[n].as_str().is_some_and(|v| !v.trim().is_empty()), "{code}: no \"{n}\"");
            }
        }
        // (and the helpers the dates use give them, by number)
        assert_eq!((crate::wfaces::DAYS[1], crate::wfaces::MONTHS[11]), ("Monday", "December"));
    }

    #[test]
    fn cjk_lines_break_between_characters() {
        let u = units("設定を開く。次へ");
        assert!(u.len() >= 5, "{u:?}");
        assert!(u.iter().all(|(_, p)| !p.starts_with('。')), "a line never starts with 。: {u:?}");
        assert_eq!(units("two words"), vec![(true, "two"), (true, "words")]);
        let mut line = String::new();
        for x in units("Hello 世界") { line = join(&line, x); }
        assert_eq!(line, "Hello 世界");
    }

    #[test]
    fn fill_ins() {
        assert_eq!(trf("{} of {}", &[&3, &"ten"]), "3 of ten");
        assert_eq!(trf("no blanks", &[]), "no blanks");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_come_out_of_a_text() {
        let f = |s| super::numbers_out(s);
        assert_eq!(f("Workspace 3"), Some(("Workspace {}".into(), vec!["3"])));
        assert_eq!(f("2 h 5 min"), Some(("{} h {} min".into(), vec!["2", "5"])));
        assert_eq!(f("Απριλίου 12·"), Some(("Απριλίου {}·".into(), vec!["12"])));
        assert_eq!(f("no number"), None);
        assert_eq!(f("2026"), None);
        assert_eq!(f("{} of 3"), None);
    }
}
