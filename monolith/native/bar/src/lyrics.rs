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
    /// out of a file of yours (the one picked, or the .lrc beside the song), not from lrclib
    pub file: bool,
    /// lrclib couldn't be asked (no connection): nothing known about the song, not "it has none"
    pub unheard: bool,
    /// the file they're out of, when they are (a translation may lie beside it)
    pub path: String,
    /// told while the lookup goes on: other lines may still take their place
    pub more: bool,
    /// the lines whose words' times are only worked out (`words_of`), not known
    pub guessed: Vec<bool>,
    /// the lines in other languages, as far as they were asked for (lyrtrans.rs)
    pub tr: Vec<crate::lyrtrans::Set>,
}

/// a word of a line: when it's sung, its text, a space after it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word { pub t: f32, pub text: String, pub space: bool }

/// a recording's lyrics key: artist, title and where it plays from. Two recordings of one song
/// (the album's, a live one) shared one key, and the first one's timings stayed (#155)
/// the song by its own words (`i18n::theirs`)
fn real(m: &crate::widgets::Media) -> crate::widgets::Media {
    let o = |s: &str| crate::i18n::ours(s).to_string();
    crate::widgets::Media { title: o(&m.title), artist: o(&m.artist), album: o(&m.album), ..m.clone() }
}
pub fn key_of(m: &crate::widgets::Media) -> String { format!("{}\u{1}{}\u{1}{}", m.artist, m.title, m.url) }

/// Which lookup the lyrics shown may come from: the last one asked for. Two could be out at once for
/// one song (its own, and the file you had just picked), and the slower, older one's words took
/// the place of the newer one's (#812). And how long the song was said to be when it was asked
#[derive(Default)]
pub struct Asked { n: u64, len: f64, times: u32 }
impl Asked {
    /// a new lookup, the only one listened to from now on: its number
    pub fn ask(&mut self, len: f64) -> u64 { self.n += 1; self.len = len; self.times += 1; self.n }
    /// another song: its lookups counted from none
    pub fn song(&mut self) { self.times = 0; }
    /// what lookup `n` found still counts
    pub fn current(&self, n: u64) -> bool { n == self.n }
    /// the song's length came after its lyrics were looked for, or turned out another one: without
    /// it any recording of the song was taken, a shorter cut's words under a long live one (#813).
    /// (A few times at most: a live stream grows all the while.)
    pub fn other_length(&self, len: f64) -> bool { len > 0.0 && (self.len - len).abs() > 2.0 && self.times < 4 }
}

/// what a lookup's thread tells the shell: what lookup `.0` found, or that a file was picked for a song;
/// or a song's lines in another language (whose lines: `Lyrics::stamp`)
pub enum Told { Found(u64, Lyrics), Picked(crate::widgets::Media), Translated(u64, crate::lyrtrans::Set) }

impl Lyrics {
    /// which lines these are (a translation belongs to just these)
    pub fn stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (t, x) in &self.lines { (t.to_bits(), x).hash(&mut h); }
        h.finish()
    }
}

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

/// a text without the invisible mark some editors start a file with (a byte order mark): it stood
/// before the first line's "[", and that line had no time (#814)
fn unmarked(t: &str) -> &str { t.strip_prefix('\u{feff}').unwrap_or(t) }

/// a word's text ended (`cur`: its time and what came after its stamp), put with the line's words.
/// A space before it belongs to the word before
fn word_end(words: &mut Vec<Word>, cur: Option<(f32, String)>) {
    let Some((t, w)) = cur else { return };
    if w.starts_with(char::is_whitespace) { if let Some(p) = words.last_mut() { p.space = true; } }
    if !w.trim().is_empty() { words.push(Word { t, text: w.trim().to_string(), space: w.ends_with(char::is_whitespace) }); }
}

/// the words before a line's first word stamp: from the line's own time, spread up to that stamp.
/// They were left out, and word by word the line began in its middle (#811)
fn lead_in(text: &str, at: f32, first: f32) -> Vec<Word> {
    let mut out = chunks(text);
    let all: f32 = out.iter().map(|w| weight(&w.text)).sum::<f32>().max(1.0);
    let (at, mut before) = (at.min(first), 0.0);
    // (no slower than anyone sings: a stamp long after them comes after a rest)
    let span = (first - at).min(all * 0.3);
    for w in &mut out { w.t = at + span * before / all; before += weight(&w.text); }
    if let Some(l) = out.last_mut() { l.space = text.ends_with(char::is_whitespace); }
    out
}

/// timed lines out of LRC, and each line's word times when it has them ("<00:01.23>word")
pub fn parse_full(lrc: &str) -> (Vec<(f32, String)>, Vec<Vec<Word>>) {
    let mut out: Vec<(f32, String, Vec<Word>)> = Vec::new();
    // ([offset:±ms]: more is sooner, for the whole file)
    let mut off = 0.0f32;
    for l in unmarked(lrc).lines() {
        let mut rest = l.trim();
        if let Some(o) = rest.strip_prefix("[offset:").and_then(|r| r.strip_suffix(']')).and_then(|o| o.trim().parse::<f32>().ok()).filter(|o| o.is_finite()) { off = o / 1000.0; continue; }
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
                    // (not a time: the words as written, "<3" and all. They went (#157))
                    let Some(t) = t else {
                        let lit = format!("<{tg}>");
                        tag = None;
                        text.push_str(&lit); if let Some((_, w)) = &mut cur { w.push_str(&lit); }
                        continue;
                    };
                    tag = None;
                    // (the first stamp, with words before it: they're the line's beginning)
                    if cur.is_none() { if let [at] = times[..] { words = lead_in(&text, at, t); } }
                    word_end(&mut words, cur.take());
                    cur = Some((t, String::new()));
                }
                // (a "<" inside what looked like a stamp: the first one was a letter)
                (Some(tg), '<') => { let lit = format!("<{tg}"); text.push_str(&lit); if let Some((_, w)) = &mut cur { w.push_str(&lit); } tg.clear(); }
                (Some(tg), c) => tg.push(c),
                (None, c) => { text.push(c); if let Some((_, w)) = &mut cur { w.push(c); } }
            }
        }
        // (a "<" never closed: kept as typed, with what followed)
        if let Some(tg) = tag.take() { let lit = format!("<{tg}"); text.push_str(&lit); if let Some((_, w)) = &mut cur { w.push_str(&lit); } }
        word_end(&mut words, cur.take());
        if let Some(w) = words.last_mut() { w.space = true; }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // (word times belong to one stamp's line: a line sung several times has none)
        let words = if times.len() == 1 { words } else { Vec::new() };
        for t in times { out.push((t, text.clone(), words.clone())); }
    }
    if off != 0.0 { for l in &mut out { l.0 = (l.0 - off).max(0.0); for w in &mut l.2 { w.t = (w.t - off).max(0.0); } } }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let words = out.iter().map(|x| x.2.clone()).collect();
    (out.into_iter().map(|x| (x.0, x.1)).collect(), words)
}

fn cjk(ch: char) -> bool { matches!(ch as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff | 0xff66..=0xff9f | 0xac00..=0xd7af) }

/// a line's words as they're shown, no times yet: at the spaces; Chinese and Japanese have none,
/// so they come two characters at a time
fn chunks(text: &str) -> Vec<Word> {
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
    out
}

/// line `i`'s words and when each is sung: the times that came with the lyrics (the file's own,
/// or lrclib's: `borrow`), else worked out (the shell's LyricPop): in order, each taking time for
/// its length (a Chinese or Japanese character about as long as two or three letters), the last
/// one held half as long again, over about as long as it takes to sing them, never past the next
/// line. That is a guess: line times alone don't say where the singer waits (measured against
/// 53 songs' real word times it is 0.47 s off a word on average, and no better guess gets under
/// 0.45), which is why real times are looked for first
pub fn words_of(l: &Lyrics, i: usize) -> Vec<Word> {
    if let Some(w) = l.words.get(i).filter(|w| !w.is_empty()) { return w.clone(); }
    let Some((at, text)) = l.lines.get(i) else { return Vec::new() };
    let mut out = chunks(text);
    let n = out.len();
    let wt = |k: usize, w: &Word| weight(&w.text) * if k + 1 == n && n > 1 { 1.5 } else { 1.0 };
    let total: f32 = out.iter().enumerate().map(|(k, w)| wt(k, w)).sum::<f32>().max(1.0);
    // (over as long as this singer takes for that many letters (the song's own pace), never past
    // the next line. A fixed 75 ms a letter ran ahead of anyone singing slower: a slow line's
    // words were all in with half of it still to sing)
    let end = after(&l.lines, i).unwrap_or(at + 4.0);
    let span = ((end - at).max(0.3) * 0.92).min(total * pace(l)).max(0.3);
    let mut before = 0.0;
    for (k, w) in out.iter_mut().enumerate() { w.t = at + span * before / total; before += wt(k, w); }
    out
}

/// when the line after line `i` starts: the next one at a later time (lyrics in two languages
/// give both lines the same time; the second isn't the first one's end)
fn after(lines: &[(f32, String)], i: usize) -> Option<f32> { let at = lines.get(i)?.0; lines[i + 1..].iter().map(|l| l.0).find(|t| *t > at + 0.05) }
fn after_timed(th: &[Timed], i: usize) -> Option<f32> { let at = th.get(i)?.start; th[i + 1..].iter().map(|l| l.start).find(|t| *t > at + 0.05) }

/// how long a letter's worth takes (letters 1, Chinese and Japanese characters 2.5)
fn weight(t: &str) -> f32 { t.chars().map(|c| if cjk(c) { 2.5 } else if c.is_whitespace() { 0.0 } else { 1.0 }).sum::<f32>().max(1.0) }

/// how long this song's singer takes for a letter, seconds. From the lines whose words have real
/// times, when some do: that is the singer. Else from the line times: a line's time to the next
/// is about as long as singing it when they come one straight after another, and far longer
/// before a pause or a solo, so the quicker third is taken, and no more than 0.13 s a letter (a
/// song whose every line is followed by a rest reads as slow as you like). 75 ms with too few
/// lines to tell
pub fn pace(l: &Lyrics) -> f32 {
    let mut real: Vec<f32> = l.words.iter().filter(|w| w.len() >= 3).filter_map(|w| {
        let before: f32 = w[..w.len() - 1].iter().map(|x| weight(&x.text)).sum();
        let d = w[w.len() - 1].t - w[0].t;
        (d > 0.0).then_some(d / before.max(1.0))
    }).collect();
    if real.len() >= 4 { real.sort_by(|a, b| a.total_cmp(b)); return real[real.len() / 2].clamp(0.03, 0.3); }
    let mut r: Vec<f32> = l.lines.iter().enumerate().filter(|(_, x)| !x.1.trim().is_empty()).filter_map(|(i, x)| Some((after(&l.lines, i)? - x.0) / weight(&x.1))).filter(|r| r.is_finite() && *r > 0.0).collect();
    if r.len() < 4 { return 0.075; }
    r.sort_by(|a, b| a.total_cmp(b));
    r[r.len() / 3].clamp(0.045, 0.12) * 1.1
}

/// a line of lyrics that say when each word is sung (lrclib's "lyricsfile"): its words as that
/// upload splits them, a space kept at a word's end
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timed { pub start: f32, pub end: f32, pub text: String, pub toks: Vec<(f32, String)> }

/// lrclib's lyricsfile (YAML it writes itself: lines of text, start_ms, end_ms, and words of
/// text, start_ms) read for just that. Lines and words without a time are left out
pub fn parse_lyricsfile(y: &str) -> Vec<Timed> {
    fn scalar(v: &str) -> String {
        let b = v.as_bytes();
        if b.len() >= 2 && b[0] == b'\'' && b[b.len() - 1] == b'\'' { return v[1..v.len() - 1].replace("''", "'"); }
        if b.len() >= 2 && b[0] == b'"' && b[b.len() - 1] == b'"' { return serde_json::from_str::<String>(v).unwrap_or_else(|_| v[1..v.len() - 1].to_string()); }
        v.to_string()
    }
    let ms = |v: &str| v.trim().parse::<f32>().map_or(f32::NAN, |x| x / 1000.0);
    let mut out: Vec<Timed> = Vec::new();
    let (mut inside, mut word) = (false, false);
    for raw in y.lines() {
        if raw.starts_with("lines:") { inside = true; continue; }
        if !inside || raw.trim().is_empty() { continue; }
        if !raw.starts_with([' ', '-']) { break; }
        let ind = raw.len() - raw.trim_start_matches(' ').len();
        let mut s = raw.trim();
        let item = s.starts_with("- ");
        if item { s = s[2..].trim_start(); }
        match (ind, item) {
            (0, true) => { out.push(Timed { start: f32::NAN, end: f32::NAN, ..Default::default() }); word = false; }
            (2, true) => { let Some(l) = out.last_mut() else { continue }; l.toks.push((f32::NAN, String::new())); word = true; }
            (2, false) => word = false,
            (4, false) if word => {}
            _ => continue,
        }
        let Some(line) = out.last_mut() else { continue };
        let Some((k, v)) = s.split_once(':') else { continue };
        let v = v.trim();
        if word {
            let Some(w) = line.toks.last_mut() else { continue };
            match k { "text" => w.1 = scalar(v), "start_ms" => w.0 = ms(v), _ => {} }
        } else {
            match k { "text" => line.text = scalar(v), "start_ms" => line.start = ms(v), "end_ms" => line.end = ms(v), _ => {} }
        }
    }
    out.retain(|l| l.start.is_finite());
    for l in &mut out { l.toks.retain(|w| w.0.is_finite() && !w.1.trim().is_empty()); }
    out
}

/// about how many syllables (a run of vowels each; a Chinese or Japanese character each)
fn syllables(t: &str) -> f32 {
    let (mut n, mut prev) = (0, false);
    for c in t.chars().flat_map(|c| c.to_lowercase()) {
        if cjk(c) { n += 1; prev = false; continue; }
        let v = "aeiouyáéíóúàèìòùâêîôûäëïöüãõåœæ".contains(c);
        if v && !prev { n += 1; }
        prev = v;
    }
    (n.max(1)) as f32
}

/// a line's word times look sung: in order, not all at one moment, not evenly ruled out, not
/// crammed faster than anyone sings, not the first word alone and the rest seconds later (its
/// line stamped early), not past the next line
fn sung(l: &Timed, next: Option<f32>) -> bool {
    let t: Vec<f32> = l.toks.iter().map(|w| w.0).collect();
    if t.len() < 2 { return t.len() == 1; }
    if t.windows(2).any(|w| w[1] < w[0]) { return false; }
    let span = t[t.len() - 1] - t[0];
    if span <= 0.0 { return false; }
    let syl: f32 = l.toks[..l.toks.len() - 1].iter().map(|w| syllables(&w.1)).sum();
    if t.len() >= 4 && span / syl < 0.07 { return false; }
    let d: Vec<f32> = t.windows(2).map(|w| w[1] - w[0]).collect();
    if d.len() >= 3 {
        let (lo, hi) = d.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        if hi - lo < 0.012 { return false; }
        let mut rest = d[1..].to_vec();
        rest.sort_by(|a, b| a.total_cmp(b));
        if d[0] > 2.5 && d[0] > 4.0 * rest[rest.len() / 2] * syllables(&l.toks[0].1) { return false; }
    }
    !next.is_some_and(|n| t[t.len() - 1] > n + 0.3)
}

/// How good an upload's word timing looks: how much of it is junk (0..1); how far into a line's
/// time its last word comes on the whole (the median); and the share of its words that follow
/// the one before faster than anyone sings (under 90 ms a syllable). Timings made by a machine
/// cram a line's words into its start, in bursts: over 53 songs with several uploads each, the
/// uploads that agree with one another rush 0 to 10 % of their words, the crammed ones 20 to
/// 70 % (and so does fast rap, real: there the guess is close anyway, its lines are full)
fn quality(th: &[Timed]) -> (f32, f32, f32) {
    let (mut n, mut bad, mut steps, mut rushed) = (0, 0, 0, 0);
    let mut fr = Vec::new();
    for (i, l) in th.iter().enumerate() {
        if l.toks.len() < 2 { continue; }
        let next = after_timed(th, i);
        n += 1;
        if !sung(l, next) { bad += 1; }
        if let Some(nx) = next.filter(|nx| *nx > l.start) { fr.push((l.toks[l.toks.len() - 1].0 - l.start) / (nx - l.start)); }
        if l.toks.len() >= 3 { for w in l.toks.windows(2) { steps += 1; if (w[1].0 - w[0].0) / syllables(&w[0].1) < 0.09 { rushed += 1; } } }
    }
    if n < 6 { return (1.0, 0.0, 1.0); }
    fr.sort_by(|a, b| a.total_cmp(b));
    (bad as f32 / n as f32, fr.get(fr.len() / 2).copied().unwrap_or(0.0), rushed as f32 / steps.max(1) as f32)
}

/// a text's letters and digits, lower case: what two uploads of the same words have in common
fn letters(t: &str) -> Vec<char> { t.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect() }

/// how alike two lines are (0..1): the pairs of letters they share
fn alike(a: &[(char, char)], b: &[(char, char)]) -> f32 {
    if a.is_empty() || b.is_empty() { return 0.0; }
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() { match a[i].cmp(&b[j]) { std::cmp::Ordering::Equal => { n += 1; i += 1; j += 1; } std::cmp::Ordering::Less => i += 1, _ => j += 1 } }
    2.0 * n as f32 / (a.len() + b.len()) as f32
}
fn pairs_of(t: &str) -> Vec<(char, char)> {
    let l = letters(t);
    let mut p: Vec<(char, char)> = if l.len() == 1 { vec![(l[0], ' ')] } else { l.windows(2).map(|w| (w[0], w[1])).collect() };
    p.sort();
    p
}

/// the longest run of things two lists share in order: (place in a, place in b)
fn common<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    if a == b { return (0..a.len()).map(|i| (i, i)).collect(); }
    let (n, m) = (a.len(), b.len());
    let mut t = vec![0u16; (n + 1) * (m + 1)];
    for i in (0..n).rev() { for j in (0..m).rev() {
        t[i * (m + 1) + j] = if a[i] == b[j] { t[(i + 1) * (m + 1) + j + 1] + 1 } else { t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1]) };
    } }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i] == b[j] { out.push((i, j)); i += 1; j += 1; }
        else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] { i += 1 } else { j += 1 }
    }
    out
}

/// our line's words given their line's times: each word at its first letter's moment in theirs
/// (letter by letter, so it doesn't matter how either splits its words), counted from the line's
/// start and at `speed` (our seconds for one of theirs). Words theirs hasn't come in between
/// their neighbours. None when the two lines aren't the same words
fn words_from(at: f32, text: &str, next: Option<f32>, th: &Timed, speed: f32, pace: f32) -> Option<Vec<Word>> {
    let mut out = chunks(text);
    if out.is_empty() || th.toks.is_empty() { return None; }
    // (their letters, each with its time: a word's letters run on to the next word, but no
    // longer than it takes to sing them: a rest after a word isn't the word)
    let mut theirs: Vec<(char, f32)> = Vec::new();
    for (k, (t, w)) in th.toks.iter().enumerate() {
        let ls = letters(w);
        let end = th.toks.get(k + 1).map(|x| x.0).or(Some(th.end).filter(|e| e.is_finite())).unwrap_or(t + 0.3);
        let dur = (end - t).clamp(0.0, (weight(w) * 0.3).max(0.2));
        for (j, c) in ls.iter().enumerate() { theirs.push((*c, t + dur * j as f32 / ls.len() as f32)); }
    }
    let mut ours: Vec<(char, usize)> = Vec::new();
    for (k, w) in out.iter().enumerate() { for c in letters(&w.text) { ours.push((c, k)); } }
    let m = common(&ours.iter().map(|x| x.0).collect::<Vec<_>>(), &theirs.iter().map(|x| x.0).collect::<Vec<_>>());
    if ours.is_empty() || (m.len() as f32) < 0.6 * ours.len() as f32 { return None; }
    // (a word's moment: its first letter's, or the first of its letters theirs has)
    let mut known: Vec<Option<f32>> = vec![None; out.len()];
    for (a, b) in m {
        let k = ours[a].1;
        if known[k].is_none() { known[k] = Some(at + (theirs[b].1 - th.start).max(0.0) * speed); }
    }
    if known.iter().all(|k| k.is_none()) { return None; }
    // (the words theirs hasn't: between the ones on either side, by length; before the first,
    // from the line's start; after the last, at the singer's pace)
    let w: Vec<f32> = out.iter().map(|x| weight(&x.text)).collect();
    let n = out.len();
    let mut k = 0;
    while k < n {
        if known[k].is_some() { k += 1; continue; }
        let mut z = k;
        while z < n && known[z].is_none() { z += 1; }
        let before = if k == 0 { None } else { known[k - 1] };
        let after = known.get(z).copied().flatten();
        let run: f32 = w[k..z].iter().sum();
        match (before, after) {
            (Some(a), Some(b)) => { let all = w[k - 1] + run; let mut acc = w[k - 1]; for i in k..z { known[i] = Some(a + (b - a) * acc / all); acc += w[i]; } }
            (None, Some(b)) => { let a = at.min(b); let mut acc = 0.0; for i in k..z { known[i] = Some(a + (b - a) * acc / run); acc += w[i]; } }
            (Some(a), None) => { let mut acc = w[k - 1]; for i in k..z { known[i] = Some(a + acc * pace); acc += w[i]; } }
            (None, None) => return None,
        }
        k = z;
    }
    // (in order, and not past the next line. Well past it: theirs takes longer over this line
    // than ours has for it, so it isn't this line as ours is sung)
    let cap = next.filter(|n| *n > at).map_or(f32::MAX, |n| n - 0.02);
    if known.iter().flatten().any(|t| *t > cap + 0.3) { return None; }
    let mut last = f32::MIN;
    for (wd, t) in out.iter_mut().zip(known) { wd.t = t.unwrap_or(at).min(cap).max(last); last = wd.t; }
    Some(out)
}

/// What `borrow` found: our lines' words (empty: none for that line), how many lines got theirs
/// from the same place in the song, how many from the same words sung elsewhere in it, and the
/// speed (our seconds for one of theirs: 1 the same recording, 0.8 ours sped up)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Borrowed { pub words: Vec<Vec<Word>>, pub direct: usize, pub again: usize, pub speed: f32 }

/// Word times for our lines from another upload of the song that has them (`th`), whatever
/// version it is: the same recording, a shorter or longer cut, one sped up or slowed down. The
/// lines are matched by their words, in order; how fast ours runs against theirs comes from the
/// times between lines both have one after another; each word is then as far into its line as in
/// theirs, at that speed. A line of ours theirs hasn't there (a chorus sung once more in our
/// cut) takes its words from the same line elsewhere in theirs: a line is sung alike each time.
/// None when the two don't go together (other words, or a performance with other timing)
pub fn borrow(lines: &[(f32, String)], th: &[Timed]) -> Option<Borrowed> {
    let th: Vec<(&Timed, bool)> = th.iter().enumerate().filter(|(_, l)| !l.text.trim().is_empty()).map(|(i, l)| (l, sung(l, after_timed(th, i)))).collect();
    let (n, m) = (lines.len(), th.len());
    if n == 0 || m == 0 { return None; }
    let po: Vec<Vec<(char, char)>> = lines.iter().map(|l| pairs_of(&l.1)).collect();
    let pt: Vec<Vec<(char, char)>> = th.iter().map(|l| pairs_of(&l.0.text)).collect();
    let sim: Vec<f32> = (0..n * m).map(|k| alike(&po[k / m], &pt[k % m])).collect();
    let s = |i: usize, j: usize| sim[i * m + j];
    // (the lines both have, in order: the most alike in all)
    let mut t = vec![0f32; (n + 1) * (m + 1)];
    for i in (0..n).rev() { for j in (0..m).rev() {
        let both = if s(i, j) >= 0.6 { t[(i + 1) * (m + 1) + j + 1] + s(i, j) } else { f32::MIN };
        t[i * (m + 1) + j] = both.max(t[(i + 1) * (m + 1) + j]).max(t[i * (m + 1) + j + 1]);
    } }
    let (mut i, mut j, mut pairs) = (0, 0, Vec::new());
    while i < n && j < m {
        if s(i, j) >= 0.6 && (t[i * (m + 1) + j] - (t[(i + 1) * (m + 1) + j + 1] + s(i, j))).abs() < 1e-4 { pairs.push((i, j)); i += 1; j += 1; }
        else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] { i += 1 } else { j += 1 }
    }
    let ours_n = lines.iter().filter(|l| !l.1.trim().is_empty()).count();
    if pairs.len() < 4 || (pairs.len() as f32) < 0.25 * ours_n as f32 { return None; }
    // (the speed: over stretches both have line after line, the longer the surer)
    let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
    for (k, (i, j)) in pairs.iter().enumerate() {
        if k > 0 && (pairs[k - 1].0 + 1 != *i || pairs[k - 1].1 + 1 != *j) { runs.push(Vec::new()); }
        runs.last_mut().unwrap().push((lines[*i].0, th[*j].0.start));
    }
    let slopes = |least: f32| -> Vec<f32> {
        let mut v = Vec::new();
        for r in &runs { for a in 0..r.len() { for b in a + 1..r.len() {
            let (dx, dy) = (r[b].1 - r[a].1, r[b].0 - r[a].0);
            if dx >= least && dy > 0.0 { v.push(dy / dx); }
        } } }
        v
    };
    let mut sl = slopes(8.0);
    if sl.len() < 6 { sl = slopes(1.0); }
    if sl.len() < 3 { return None; }
    sl.sort_by(|a, b| a.total_cmp(b));
    let mut speed = sl[sl.len() / 2];
    if (speed - 1.0).abs() < 0.03 { speed = 1.0; }
    if !(0.45..=2.2).contains(&speed) { return None; }
    // (the same performance: line to line, ours is theirs at that speed, give or take a tap)
    let mut off: Vec<f32> = runs.iter().flat_map(|r| r.windows(2).map(|w| ((w[1].0 - w[0].0) - (w[1].1 - w[0].1) * speed).abs()).collect::<Vec<_>>()).collect();
    if off.len() < 3 { return None; }
    off.sort_by(|a, b| a.total_cmp(b));
    if off[off.len() / 2] > 0.45 { return None; }
    // (their singer's pace, for a word of ours theirs hasn't at a line's end)
    let mut ps: Vec<f32> = th.iter().filter(|(l, ok)| *ok && l.toks.len() >= 3).map(|(l, _)| {
        let before: f32 = l.toks[..l.toks.len() - 1].iter().map(|w| weight(w.1.trim())).sum();
        (l.toks[l.toks.len() - 1].0 - l.toks[0].0) / before.max(1.0) * speed
    }).collect();
    ps.sort_by(|a, b| a.total_cmp(b));
    let pace = ps.get(ps.len() / 2).copied().unwrap_or(0.075).clamp(0.03, 0.3);
    let mut out = Borrowed { words: vec![Vec::new(); n], speed, ..Default::default() };
    let next = |i: usize| after(lines, i);
    for (i, j) in &pairs {
        if !th[*j].1 { continue; }
        if let Some(w) = words_from(lines[*i].0, &lines[*i].1, next(*i), th[*j].0, speed, pace) { out.words[*i] = w; out.direct += 1; }
    }
    for i in 0..n {
        if !out.words[i].is_empty() || lines[i].1.trim().is_empty() { continue; }
        // (the same line sung elsewhere in theirs: the most alike first, the first that fits.
        // The same but for a few letters, or theirs with more after it in ours, an aside in
        // brackets: not a line that merely shares most of its words)
        let mine = letters(&lines[i].1);
        let mut same: Vec<(f32, usize)> = (0..m).filter(|j| th[*j].1).map(|j| (s(i, j), j)).filter(|x| x.0 >= 0.85 || (x.0 >= 0.7 && mine.starts_with(&letters(&th[x.1].0.text)))).collect();
        same.sort_by(|a, b| b.0.total_cmp(&a.0));
        if let Some(w) = same.iter().find_map(|(_, j)| words_from(lines[i].0, &lines[i].1, next(i), th[*j].0, speed, pace)) { out.words[i] = w; out.again += 1; }
    }
    (out.direct + out.again > 0).then_some(out)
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

/// lrclib.net asked (None: no answer, or not JSON)
fn lrclib(path: &str) -> Option<serde_json::Value> {
    let u = format!("https://lrclib.net/api/{path}");
    let o = crate::net::curl().args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "12", "-A", "monolith (https://github.com/apolloKapa/monolith)", &u]).output().ok()?;
    serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()
}

/// a song's name without what marks a version of it ("Song - Sped Up", "Song (2011 Remaster)",
/// "Song [Live]" are all "Song"): the name its other uploads go by
fn plain_title(t: &str, artist: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in t.chars() {
        match c { '(' | '[' => depth += 1, ')' | ']' => depth = (depth - 1).max(0), _ if depth == 0 => out.push(c), _ => {} }
    }
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // (a video's title naming its artist: "ARTIST - SONG" kept the artist (the part before the
    // dash) and "SONG 🔥 ARTIST" kept it glued on, and lrclib found nothing for either (#49))
    let a = artist.trim().to_lowercase();
    // (the signs between a song and the artist glued to it: dashes, bars, emoji. Not a song's
    // own ending (? ! ' ")
    let glue = |c: char| !c.is_alphanumeric() && !"?!'\")".contains(c);
    if !a.is_empty() {
        // (by letters, not bytes: a letter's lowercase can be another size)
        let cs: Vec<char> = out.chars().collect();
        let n = a.chars().count();
        let same = |part: &[char]| part.iter().collect::<String>().to_lowercase() == a;
        if cs.len() > n && same(&cs[..n]) && !cs[n].is_alphanumeric() {
            let rest = cs[n..].iter().collect::<String>().trim_start_matches(|c: char| glue(c) || c.is_whitespace()).to_string();
            if !rest.is_empty() { out = rest; }
        } else if cs.len() > n && same(&cs[cs.len() - n..]) && !cs[cs.len() - n - 1].is_alphanumeric() {
            let rest = cs[..cs.len() - n].iter().collect::<String>().trim_end_matches(|c: char| glue(c) || c.is_whitespace()).to_string();
            if !rest.is_empty() { out = rest; }
        }
    }
    let out = [" - ", " – ", " — "].iter().fold(out, |o, d| o.split(d).next().unwrap_or("").to_string()).trim().to_string();
    if out.is_empty() { t.trim().to_string() } else { out }
}

/// how many of the lines with words have their words' times
fn timed(l: &Lyrics) -> (usize, usize) {
    let all = l.lines.iter().filter(|x| !x.1.trim().is_empty()).count();
    (l.lines.iter().enumerate().filter(|(i, x)| !x.1.trim().is_empty() && l.words.get(*i).is_some_and(|w| !w.is_empty())).count(), all)
}

/// an upload's word timing is worth showing: this little junk in it, this few words rushed
/// (`quality`). Past that the guess is as near, and doesn't run ahead of the singer
const WORTH: (f32, f32) = (0.15, 0.1);

/// The best word times for our lines out of some uploads' (each already read): the one that
/// covers the most lines; then the better timed (fewer words rushed, lines filled more), in
/// rough steps; then one at our speed (the same recording) before another version; then the
/// better timed still. Uploads that aren't worth it aren't looked at
fn best_words(lines: &[(f32, String)], uploads: &[Vec<Timed>]) -> Option<Borrowed> {
    let ours = lines.iter().filter(|l| !l.1.trim().is_empty()).count().max(1) as f32;
    let mut best: Option<((i32, i32, bool, i32, i32), Borrowed)> = None;
    for th in uploads {
        let (junk, fill, rushed) = quality(th);
        if junk > WORTH.0 || rushed > WORTH.1 { continue; }
        let Some(b) = borrow(lines, th) else { continue };
        let cover = (b.direct as f32 + 0.5 * b.again as f32) / ours;
        let mark = fill - rushed;
        let key = ((cover * 10.0).round() as i32, (mark / 0.15) as i32, b.speed == 1.0, (mark * 100.0) as i32, -(junk * 100.0).round() as i32);
        if best.as_ref().is_none_or(|x| key > x.0) { best = Some((key, b)); }
    }
    best.map(|x| x.1)
}

/// Their lines fall where ours do: the same recording, timed by someone else. Most of their lines
/// start within a second or so of a line of ours that begins with the same word (two timings of
/// one recording differ by how early each tapper is, a few tenths; another cut, or one sped up,
/// drifts off within half a minute; a video with an intro is seconds off from the start)
fn same_timeline(lines: &[(f32, String)], th: &[Timed]) -> bool {
    let first = |t: &str| letters(t.split_whitespace().next().unwrap_or(""));
    let ours: Vec<(f32, Vec<char>)> = lines.iter().filter(|l| !l.1.trim().is_empty()).map(|l| (l.0, first(&l.1))).collect();
    let theirs: Vec<(f32, Vec<char>)> = th.iter().filter(|l| !l.text.trim().is_empty()).map(|l| (l.start, first(&l.text))).collect();
    if ours.len() < 6 || theirs.len() < 6 { return false; }
    let hit = theirs.iter().filter(|(t, w)| !w.is_empty() && ours.iter().any(|(o, ow)| (o - t).abs() <= 1.2 && ow == w)).count();
    hit as f32 >= 0.6 * theirs.len() as f32
}

/// a word-timed upload shown as it is: its own lines and their words (a line whose times aren't
/// sung ones keeps its place, its words worked out), a rest marked where it waits five seconds
/// or more for the next line
fn adopt(th: &[Timed]) -> (Vec<(f32, String)>, Vec<Vec<Word>>) {
    let (mut lines, mut words) = (Vec::new(), Vec::new());
    for (i, l) in th.iter().enumerate() {
        let text = l.text.trim();
        if text.is_empty() { continue; }
        let next = after_timed(th, i);
        let ws: Vec<Word> = if sung(l, next) { l.toks.iter().map(|(t, w)| Word { t: *t, text: w.trim().to_string(), space: w.ends_with(char::is_whitespace) }).collect() } else { Vec::new() };
        // (the line as its words spell it, so the two never differ by a letter)
        let shown = if ws.is_empty() { text.to_string() } else { ws.iter().map(|w| if w.space { format!("{} ", w.text) } else { w.text.clone() }).collect::<String>().trim().to_string() };
        lines.push((l.start, shown));
        words.push(ws);
        if l.end.is_finite() && l.end > l.start && next.is_none_or(|n| n - l.end >= 5.0) { lines.push((l.end, String::new())); words.push(Vec::new()); }
    }
    (lines, words)
}

/// The best of some uploads to show as it is in place of our lines: one worth it (`quality`)
/// that is on our lines' timeline (`same_timeline`); the better timed first
fn best_whole(lines: &[(f32, String)], uploads: &[Vec<Timed>]) -> Option<(Vec<(f32, String)>, Vec<Vec<Word>>)> {
    let mut best: Option<(i32, &Vec<Timed>)> = None;
    for th in uploads {
        let (junk, fill, rushed) = quality(th);
        if junk > WORTH.0 || rushed > WORTH.1 || !same_timeline(lines, th) { continue; }
        let mark = ((fill - rushed - junk) * 100.0) as i32;
        if best.as_ref().is_none_or(|b| mark > b.0) { best = Some((mark, th)); }
    }
    best.map(|b| adopt(b.1))
}

/// every line's words settled (the real times where there are some, the rest worked out at the
/// pace the real ones show), so nothing is worked out again while drawing
fn settle(l: &mut Lyrics) {
    let all: Vec<Vec<Word>> = (0..l.lines.len()).map(|i| words_of(l, i)).collect();
    l.guessed = (0..l.lines.len()).map(|i| l.words.get(i).is_none_or(|w| w.is_empty())).collect();
    l.words = all;
}

/// The lyrics for a song (on a thread: it may ask lrclib.net), told as they come: the lines as
/// soon as they're there, then once more when real word times were found for them.
/// The lines: the file you picked, or the song's own .lrc, else lrclib's for this very song, else
/// its upload of the song under its plain name that is as long as ours.
/// The words: the file's own (enhanced LRC), else lrclib's for this song, else from any other
/// upload of it that has them (`borrow`), else worked out (`words_of`)
pub fn fetch(m: &crate::widgets::Media, tell: &mut dyn FnMut(Lyrics)) {
    let of = key_of(m);
    let m = &real(m);
    let key = format!("{}\u{1}{}", m.artist, m.title);
    let mut out = Lyrics { key: of, state: State::Missing, ..Default::default() };
    // (the song's name goes to lrclib.net: not when Settings has online lyrics off)
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let online = v["lyrics"]["online"].as_bool() != Some(false) && !crate::net::off();
    // the file you picked, or the song's own .lrc
    let song = m.url.strip_prefix("file://").map(|u| percent_decode(u)).unwrap_or_default();
    let beside = std::path::Path::new(&song).with_extension("lrc");
    // (the file picked for this recording, else for any with its name)
    let mine = (!m.url.is_empty()).then(|| picked(&format!("{key}\u{1}{}", m.url))).flatten();
    for f in [mine.or_else(|| picked(&key)).map(std::path::PathBuf::from), (!song.is_empty()).then_some(beside)].into_iter().flatten() {
        if let Ok(t) = std::fs::read_to_string(&f) {
            let t = unmarked(&t);
            if t.trim().is_empty() { continue; }
            (out.lines, out.words) = parse_full(t);
            if out.lines.is_empty() { out.plain = t.trim().to_string(); }
            out.state = State::Ok;
            out.file = true;
            out.path = f.to_string_lossy().into_owned();
            break;
        }
    }
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let mut uploads: Vec<Vec<Timed>> = Vec::new();
    let file = out.file;
    if !file {
        if !online { tell(out); return; }
        let mut u = format!("get?artist_name={}&track_name={}", enc(&m.artist), enc(&m.title));
        if !m.album.is_empty() { u += &format!("&album_name={}", enc(&m.album)); }
        if m.len > 0.0 { u += &format!("&duration={}", m.len.round()); }
        if let Some(v) = lrclib(&u) {
            (out.lines, out.words) = v["syncedLyrics"].as_str().map(parse_full).unwrap_or_default();
            out.plain = v["plainLyrics"].as_str().unwrap_or("").to_string();
            if !out.lines.is_empty() || !out.plain.is_empty() { out.state = State::Ok; }
            // (this very upload's word times, when it has good ones: nothing more to ask)
            if v["hasWordSync"].as_bool() == Some(true) {
                let th = parse_lyricsfile(v["lyricsfile"].as_str().unwrap_or(""));
                let (junk, _, rushed) = quality(&th);
                if junk <= 0.05 && rushed <= 0.1 { if let Some(b) = borrow(&out.lines, &th) { if (b.direct as f32) >= 0.8 * timed(&out).1 as f32 { out.words = b.words; } } }
                uploads.push(th);
            }
        }
    }
    let (have, all) = timed(&out);
    let enough = !out.lines.is_empty() && have as f32 >= 0.8 * all as f32;
    // (a file with no times at all is just read; nothing to time)
    if enough || !online || (file && out.lines.is_empty()) { settle(&mut out); tell(out); return; }
    // (shown now with what there is; the song's other uploads asked for word times, and for
    // the lines themselves when this song's name had none)
    if !out.lines.is_empty() { let mut now = out.clone(); now.more = true; settle(&mut now); tell(now); }
    let artist = m.artist.split(", ").next().unwrap_or("");
    // (the name with the artist taken out of it, then as it is (cleaned): the first that finds
    // the song)
    let mut names = vec![plain_title(&m.title, artist)];
    let bare = plain_title(&m.title, "");
    if !names.contains(&bare) { names.push(bare); }
    let mut found: Vec<serde_json::Value> = Vec::new();
    out.unheard = true;
    for n in &names {
        let said = lrclib(&format!("search?track_name={}&artist_name={}", enc(n), enc(artist))).and_then(|v| v.as_array().cloned());
        out.unheard &= said.is_none();
        found = said.unwrap_or_default();
        if !found.is_empty() { break; }
    }
    // (a player that doesn't say the length yet: its first upload with times, one with word
    // times first. The search was never looked at, and the card said there were no lyrics)
    if out.lines.is_empty() && m.len <= 0.0 {
        let synced = |x: &&serde_json::Value| x["syncedLyrics"].as_str().is_some_and(|s| !s.trim().is_empty());
        let pick = found.iter().filter(synced).find(|x| x["hasWordSync"].as_bool() == Some(true)).or_else(|| found.iter().find(synced));
        if let Some(x) = pick {
            (out.lines, out.words) = parse_full(x["syncedLyrics"].as_str().unwrap_or(""));
            if out.plain.is_empty() { out.plain = x["plainLyrics"].as_str().unwrap_or("").to_string(); }
            if !out.lines.is_empty() { out.state = State::Ok; }
        }
    }
    if out.lines.is_empty() && m.len > 0.0 {
        // (the upload as long as ours: the same recording under another name. One with word
        // times before one without, then the nearest in length)
        let near = found.iter().filter(|x| x["syncedLyrics"].as_str().is_some_and(|s| !s.trim().is_empty()))
            .filter_map(|x| { let d = (x["duration"].as_f64()? - m.len).abs(); (d <= 2.0).then_some((x["hasWordSync"].as_bool() != Some(true), d, x)) })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        // (none: ours a little longer than every upload, up to 8 s. A song saved from a video
        // runs on in silence after the music, and lrclib's "as long as ours" is 2 s either way,
        // so such a song had no lyrics at all. The nearest in length; never a shorter cut of ours)
        let near = near.or_else(|| found.iter().filter(|x| x["syncedLyrics"].as_str().is_some_and(|s| !s.trim().is_empty()))
            .filter_map(|x| { let d = m.len - x["duration"].as_f64()?; (d > 2.0 && d <= 8.0).then_some((x["hasWordSync"].as_bool() != Some(true), d, x)) })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))));
        if let Some((_, _, x)) = near {
            (out.lines, out.words) = parse_full(x["syncedLyrics"].as_str().unwrap_or(""));
            if out.plain.is_empty() { out.plain = x["plainLyrics"].as_str().unwrap_or("").to_string(); }
            if !out.lines.is_empty() { out.state = State::Ok; }
        }
    }
    if out.lines.is_empty() { tell(out); return; }
    for x in &found {
        if x["hasWordSync"].as_bool() != Some(true) { continue; }
        // (lrclib hands the same word timing out with every upload of a song: read once)
        let th = parse_lyricsfile(x["lyricsfile"].as_str().unwrap_or(""));
        if !uploads.contains(&th) { uploads.push(th); }
    }
    if let Some(b) = best_words(&out.lines, &uploads) {
        if out.words.len() < out.lines.len() { out.words.resize(out.lines.len(), Vec::new()); }
        for (i, w) in b.words.into_iter().enumerate() { if out.words[i].is_empty() { out.words[i] = w; } }
    }
    // (our lines got few word times or none from them: the upload as long as ours was written
    // out differently (its lines cut elsewhere, other words heard) from the one timed word by
    // word. That one shown as it is, when it's the same recording: a careless upload that
    // happened to be our length (a video's, silence after the song) had its lines 0.3 to 0.9 s
    // early and its words guessed, with a careful timing of the song right beside it)
    let (have, all) = timed(&out);
    if (have as f32) < 0.5 * all as f32 {
        if let Some((lines, words)) = best_whole(&out.lines, &uploads) { out.lines = lines; out.words = words; }
    }
    settle(&mut out);
    tell(out);
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        // (two hex digits read as bytes: a slice of the text could cut a letter in two ("%aé") and
        // take the shell down)
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) { out.push(v); i += 3; continue; }
        }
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
    let m = &real(m);
    // (for this recording when the player says which: a live one and the album one each their own)
    let key = if m.url.is_empty() { format!("{}\u{1}{}", m.artist, m.title) } else { format!("{}\u{1}{}\u{1}{}", m.artist, m.title, m.url) };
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
        // (30-letter lines 4 s apart: the words take most of the line, not the first half of it
        // as at a fixed 75 ms a letter; and not all of it: singers leave a rest before the next)
        let l = song(&[(10.0, "slowly the evening comes to me"), (14.0, "under a sky made of old songs"), (18.0, "nothing to say and all to hold"),
            (22.0, "every word sung like a promise"), (26.0, "and the night keeps all of it"), (30.0, "end")]);
        let w = words_of(&l, 1);
        let last = w.last().unwrap().t;
        assert!(last > 14.0 + 2.2 && last < 14.0 + 3.3, "last word at {last}");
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
    /// a line's words put together again
    fn joined(w: &[Word]) -> String { w.iter().map(|w| format!("{}{}", w.text, if w.space { " " } else { "" })).collect::<String>().trim().to_string() }

    #[test]
    fn words_before_the_first_stamp_are_kept() {
        // (#811: "First" was left out)
        let (lines, words) = parse_full("[00:02.00]First <00:02.50>second");
        assert_eq!(lines, vec![(2.0, "First second".to_string())]);
        assert_eq!(words[0].iter().map(|w| (w.t, w.text.as_str())).collect::<Vec<_>>(), vec![(2.0, "First"), (2.5, "second")]);
        // (several of them: in order, up to the stamp; a word cut by a stamp; a space after one; a
        // stamp before its line's own time)
        for (lrc, line, n) in [("[00:02.00]one two six<00:03.00>teen <00:03.50>men", "one two sixteen men", 5), ("[00:02.00]First<00:02.50> second<00:03.00> third", "First second third", 3),
            ("[00:02.00]early <00:01.50>bird", "early bird", 2), ("[00:02.00]I <3 <00:02.50>you", "I <3 you", 3), ("[00:02.00]<00:02.00>as <00:02.50>ever", "as ever", 2), ("[00:02.00]夜の匂いに<00:03.00>君", "夜の匂いに君", 4)] {
            let (lines, words) = parse_full(lrc);
            assert_eq!(lines[0].1, line);
            assert_eq!(joined(&words[0]), line, "{:?}", words[0]);
            assert_eq!(words[0].len(), n, "{:?}", words[0]);
            assert!(words[0].windows(2).all(|w| w[0].t <= w[1].t), "{:?}", words[0]);
        }
    }

    #[test]
    fn a_marked_file_keeps_its_first_line() {
        // (#814: the invisible mark before the first "[")
        for lrc in ["[00:01.00]one", "[00:01.00]one\n[00:02.00]two\n"] {
            let plain = parse_full(lrc);
            assert_eq!(plain.0[0], (1.0, "one".to_string()));
            assert_eq!(parse_full(&format!("\u{feff}{lrc}")), plain);
        }
        assert_eq!(unmarked("\u{feff}just words"), "just words");
    }

    #[test]
    fn only_the_last_lookup_counts() {
        // (the song's own lookup is out, a file is picked: what the first one finds late is
        // left (#812))
        let mut a = Asked::default();
        a.song();
        let auto = a.ask(200.0);
        let picked = a.ask(200.0);
        assert!(!a.current(auto) && a.current(picked));
    }

    #[test]
    fn a_length_said_late_is_looked_up_with() {
        // (#813: no length at first, then 412 s)
        let mut a = Asked::default();
        a.song();
        a.ask(0.0);
        assert!(!a.other_length(0.0));
        assert!(a.other_length(412.0));
        a.ask(412.0);
        assert!(!a.other_length(412.4) && !a.other_length(0.0));
        // (the last song's length under this one's name at first)
        assert!(a.other_length(180.0));
        // (a live stream, longer each time it's asked: not forever)
        for k in 0..9 { if a.other_length(500.0 + 10.0 * k as f64) { a.ask(500.0 + 10.0 * k as f64); } }
        assert_eq!(a.n, 4);
        a.song();
        a.ask(0.0);
        assert!(a.other_length(99.0));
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
    /// an upload with word times: lines (start, words as (seconds into the line, text))
    fn upload(lines: &[(f32, &[(f32, &str)])]) -> Vec<Timed> {
        lines.iter().map(|(at, ws)| Timed { start: *at, end: f32::NAN, text: ws.iter().map(|w| w.1).collect::<Vec<_>>().join(" "),
            toks: ws.iter().enumerate().map(|(k, w)| (at + w.0, format!("{}{}", w.1, if k + 1 < ws.len() { " " } else { "" }))).collect() }).collect()
    }
    const VERSE: &[(f32, &[(f32, &str)])] = &[
        (10.0, &[(0.0, "I"), (0.4, "get"), (0.8, "messages"), (1.3, "from"), (1.5, "the"), (1.6, "stars")]),
        (14.0, &[(0.0, "When"), (0.2, "you're"), (0.5, "making"), (0.9, "love,"), (2.4, "maybe")]),
        (18.0, &[(0.0, "You"), (0.2, "must"), (0.4, "be"), (0.6, "from"), (0.8, "another"), (1.4, "galaxy")]),
        (22.0, &[(0.0, "When"), (0.2, "I'm"), (0.3, "out"), (0.5, "there"), (0.7, "all"), (0.9, "alone")]),
        (26.0, &[(0.0, "And"), (0.1, "feeling"), (0.6, "far"), (0.9, "from"), (2.0, "home")]),
        (30.0, &[(0.0, "I'm"), (0.3, "fading"), (0.9, "into"), (1.4, "blue")]),
        (34.0, &[(0.0, "And"), (0.1, "there's"), (0.3, "nothing"), (0.8, "I"), (0.9, "can"), (1.1, "do")]),
    ];

    #[test]
    fn lyricsfile_is_read() {
        let y = "version: '1.0'\nmetadata:\n  title: x\nlines:\n- text: I've been tryna call\n  start_ms: 27880\n  end_ms: 28978\n  words:\n  - text: 'I''ve '\n    start_ms: 27919\n  - text: 'been '\n    start_ms: 28308\n  - text: \"tryna \"\n    start_ms: 28599\n  - text: call\n    start_ms: 28910\n- text: ''\n  start_ms: 30000\n- text: no\n  start_ms: 31000\n  end_ms: 32000\n  words:\n  - text: no\n    start_ms: 31020\nplain: |-\n  I've been tryna call\n";
        let l = parse_lyricsfile(y);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].text, "I've been tryna call");
        assert_eq!(l[0].toks, vec![(27.919, "I've ".to_string()), (28.308, "been ".to_string()), (28.599, "tryna ".to_string()), (28.91, "call".to_string())]);
        assert!((l[0].start - 27.88).abs() < 1e-4 && (l[0].end - 28.978).abs() < 1e-4);
        assert!(l[1].toks.is_empty() && l[1].text.is_empty());
        // (YAML's own "no" is a word here)
        assert_eq!(l[2].toks, vec![(31.02, "no".to_string())]);
    }

    #[test]
    fn words_come_from_another_upload_of_the_same_recording() {
        // (our lines are someone else's taps: a little off theirs, other commas, a word spelt out)
        let ours = song(&[(10.1, "I get messages from the stars"), (13.9, "When you are making love maybe"), (18.05, "You must be from another galaxy"),
            (22.0, "When I'm out there all alone"), (26.1, "And feeling far from home"), (29.9, "I'm fading into blue"), (34.0, "And there's nothing I can do")]);
        let b = borrow(&ours.lines, &upload(VERSE)).expect("the same song");
        assert_eq!((b.speed, b.direct, b.again), (1.0, 7, 0));
        // (each word as far into its line as in theirs: "maybe" after the wait, not spread evenly)
        let t: Vec<f32> = b.words[1].iter().map(|w| w.t - 13.9).collect();
        assert_eq!(b.words[1].iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["When", "you", "are", "making", "love", "maybe"]);
        assert!((t[0]).abs() < 0.01 && (t[1] - 0.2).abs() < 0.01 && (t[3] - 0.5).abs() < 0.01 && (t[4] - 0.9).abs() < 0.01 && (t[5] - 2.4).abs() < 0.01, "{t:?}");
        // ("are" isn't in theirs: between its neighbours)
        assert!(t[2] > 0.2 && t[2] < 0.5, "{t:?}");
        // (shown by words_of as they are)
        let l = Lyrics { words: b.words.clone(), ..ours };
        assert_eq!(words_of(&l, 4).last().unwrap().t, 26.1 + 2.0);
    }

    #[test]
    fn words_come_from_the_song_at_another_speed() {
        // (ours sped up: every second of theirs is 0.8 of ours, starting elsewhere; the first
        // line sung once more at the end, which theirs hasn't there)
        let mut lines: Vec<(f32, String)> = VERSE.iter().map(|(at, ws)| (3.0 + at * 0.8, ws.iter().map(|w| w.1).collect::<Vec<_>>().join(" "))).collect();
        lines.push((40.0, "I get messages from the stars".into()));
        lines.push((44.0, "something nobody ever wrote down".into()));
        let b = borrow(&lines, &upload(VERSE)).expect("the same song");
        assert!((b.speed - 0.8).abs() < 0.005, "{}", b.speed);
        assert_eq!((b.direct, b.again), (7, 1));
        let t: Vec<f32> = b.words[4].iter().map(|w| w.t - lines[4].0).collect();
        assert!((t[4] - 1.6).abs() < 0.02 && (t[2] - 0.48).abs() < 0.02, "{t:?}");
        let again: Vec<f32> = b.words[7].iter().map(|w| w.t - 40.0).collect();
        assert!((again[2] - 0.64).abs() < 0.02 && (again[5] - 1.28).abs() < 0.02, "{again:?}");
        // (the line no upload has is worked out, at the pace the real ones show)
        assert!(b.words[8].is_empty());
        let l = Lyrics { lines, words: b.words, ..Default::default() };
        let real = pace(&l);
        assert!(real > 0.05 && real < 0.12, "{real}");
        let w = words_of(&l, 8);
        assert_eq!(w.len(), 5);
        assert!(w[4].t > 44.0 + 1.0 && w[4].t < 44.0 + 3.5, "{w:?}");
    }

    #[test]
    fn another_song_or_another_performance_gives_nothing() {
        let other = song(&[(10.0, "Hear the drums echoing tonight"), (14.0, "But she hears only whispers"), (18.0, "She's coming in on the late flight"),
            (22.0, "The moonlit wings reflect the stars"), (26.0, "I stopped an old man along the way"), (30.0, "Hoping to find some old forgotten words")]);
        assert!(borrow(&other.lines, &upload(VERSE)).is_none());
        // (the same words, each line a different while after the last than in theirs: live)
        let live: Vec<(f32, String)> = VERSE.iter().zip([0.0, 1.5, 0.2, 2.6, 0.9, 3.4, 1.1]).map(|((at, ws), d)| (at + d, ws.iter().map(|w| w.1).collect::<Vec<_>>().join(" "))).collect();
        assert!(borrow(&live, &upload(VERSE)).is_none());
    }

    #[test]
    fn junk_word_times_are_told_apart() {
        let good = upload(VERSE);
        let (junk, fill, rushed) = quality(&good);
        assert!(junk == 0.0 && fill > 0.3 && rushed < 0.1, "{junk} {fill} {rushed}");
        // (every word at its line's start; words ruled out evenly; a line crammed into a blink)
        let same: Vec<Timed> = good.iter().map(|l| Timed { toks: l.toks.iter().map(|w| (l.start, w.1.clone())).collect(), ..l.clone() }).collect();
        assert_eq!(quality(&same).0, 1.0);
        let even: Vec<Timed> = good.iter().map(|l| Timed { toks: l.toks.iter().enumerate().map(|(k, w)| (l.start + 0.3 * k as f32, w.1.clone())).collect(), ..l.clone() }).collect();
        assert_eq!(quality(&even).0, 1.0);
        let crammed: Vec<Timed> = good.iter().map(|l| Timed { toks: l.toks.iter().enumerate().map(|(k, w)| (l.start + 0.04 * k as f32 + 0.01 * (k % 2) as f32, w.1.clone())).collect(), ..l.clone() }).collect();
        assert_eq!(quality(&crammed).0, 1.0);
        // (and none of them is taken for the words)
        let ours = song(&VERSE.iter().map(|(at, _)| (*at, "x")).collect::<Vec<_>>());
        let lines: Vec<(f32, String)> = VERSE.iter().map(|(at, ws)| (*at, ws.iter().map(|w| w.1).collect::<Vec<_>>().join(" "))).collect();
        let _ = ours;
        assert!(best_words(&lines, &[same, even, crammed.clone()]).is_none());
        let b = best_words(&lines, &[crammed, good]).expect("the good one");
        assert!((b.words[1][4].t - 16.4).abs() < 0.01);
    }

    #[test]
    fn japanese_words_spread_through_their_phrase() {
        // (theirs gives a whole phrase one time; ours shows it two characters at a time)
        let th = vec![Timed { start: 10.0, end: 13.0, text: "夜の匂いに (I'll spend)".into(), toks: vec![(10.0, "夜の匂いに ".into()), (11.5, "(I'll ".into()), (12.0, "spend)".into())] }];
        let w = words_from(20.0, "夜の匂いに (I'll spend)", Some(24.0), &th[0], 1.0, 0.1).unwrap();
        assert_eq!(w.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), vec!["夜の", "匂い", "に", "(I'll", "spend)"]);
        assert!(w[0].t == 20.0 && w[1].t > 20.3 && w[2].t > w[1].t && w[2].t < 21.5 && (w[3].t - 21.5).abs() < 0.01 && (w[4].t - 22.0).abs() < 0.01, "{w:?}");
    }

    #[test]
    fn two_languages_at_one_time_each_have_their_line() {
        // (the words and their translation stamped alike: neither is crammed into no time, and
        // an upload written that way isn't junk for it)
        let l = song(&[(10.0, "muteki no egao de arasu media"), (10.0, "with an unrivalled smile she stirs the media"), (14.0, "shiritai sono himitsu"), (14.0, "the secret everyone wants to know"),
            (18.0, "nuketeru toko sae"), (18.0, "even her airhead moments"), (22.0, "end"), (22.0, "end")]);
        let w = words_of(&l, 0);
        assert!(w.last().unwrap().t > 10.0 + 1.2, "{w:?}");
        let mut twice: Vec<Timed> = Vec::new();
        for l in upload(VERSE) { twice.push(l.clone()); twice.push(Timed { text: "its translation here".into(), toks: Vec::new(), ..l }); }
        assert_eq!(quality(&twice).0, 0.0);
        let lines: Vec<(f32, String)> = twice.iter().map(|l| (l.start, l.text.clone())).collect();
        let b = borrow(&lines, &twice).expect("itself");
        assert!((b.words[2][4].t - 16.4).abs() < 0.01, "{:?}", b.words[2]);
    }

    #[test]
    fn version_marks_leave_the_name() {
        assert_eq!(plain_title("Messages from the Stars - Sped Up", ""), "Messages from the Stars");
        assert_eq!(plain_title("Yellow (2011 Remaster) [Live]", ""), "Yellow");
        assert_eq!(plain_title("(What's the Story) Morning Glory?", ""), "Morning Glory?");
        assert_eq!(plain_title("(Intro)", ""), "(Intro)");
        // (#49: a video's title naming its artist, in front or behind)
        assert_eq!(plain_title("Rafa Espino - No hay canción que te defina (Lyric Vídeo)", "Rafa Espino"), "No hay canción que te defina");
        assert_eq!(plain_title("NO QUERÍA ACORDARME 🔥 Brock Ansiolitiko [Incendio]", "Brock Ansiolitiko"), "NO QUERÍA ACORDARME");
        assert_eq!(plain_title("Messages from the Stars - Sped Up", "The Midnight"), "Messages from the Stars");
        assert_eq!(plain_title("Morning Glory?", "Oasis"), "Morning Glory?");
        // (an artist's name that's only the start of a word isn't cut)
        assert_eq!(plain_title("Abbaland", "Abba"), "Abbaland");
    }

    /// How far the words are from real ones, over uploads lrclib has (MONOLITH_LYRICS_DATA: a
    /// folder of its /api/search answers, one song a file). Each upload with word times is taken
    /// as the truth in turn, its lines alone given to the shell: worked out (the guess), and
    /// borrowed from the song's other uploads that aren't a copy of it
    #[test]
    #[ignore]
    fn measured_against_real_word_times() {
        let Ok(dir) = std::env::var("MONOLITH_LYRICS_DATA") else { return };
        let (mut guess, mut lent, mut songs, mut covered, mut lines_all) = (Vec::new(), Vec::new(), 0, 0, 0);
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        for f in files {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&std::fs::read(&f).unwrap()) else { continue };
            let ups: Vec<Vec<Timed>> = v.as_array().into_iter().flatten().filter(|x| x["hasWordSync"].as_bool() == Some(true)).map(|x| parse_lyricsfile(x["lyricsfile"].as_str().unwrap_or(""))).filter(|t| quality(t).0 <= 0.05).collect();
            // (the truth: the one best_words itself would rate highest, lines that look sung)
            let Some(truth) = ups.iter().filter(|t| quality(t).2 <= 0.1).max_by_key(|t| ((quality(t).1 - quality(t).2) * 100.0) as i32) else { continue };
            let lines: Vec<(f32, String)> = truth.iter().map(|l| (l.start, l.text.trim().to_string())).collect();
            let rel = |t: &Vec<Timed>| -> Vec<f32> { t.iter().take(30).flat_map(|l| l.toks.iter().map(|w| w.0 - l.start).collect::<Vec<_>>()).collect() };
            let own = rel(truth);
            let others: Vec<Vec<Timed>> = ups.iter().filter(|t| { let r = rel(t); r.len() != own.len() || r.iter().zip(&own).map(|(a, b)| (a - b).abs()).sum::<f32>() / own.len().max(1) as f32 > 0.05 }).cloned().collect();
            let blind = Lyrics { lines: lines.clone(), ..Default::default() };
            // (MONOLITH_LYRICS_ANY: any upload at all taken, to see what the worse ones are worth)
            let b = if std::env::var("MONOLITH_LYRICS_ANY").is_ok() { others.iter().filter_map(|t| borrow(&lines, t).map(|b| (quality(t).2, b))).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| { print!("[rushed {:.2}] ", x.0); x.1 }) } else { best_words(&lines, &others) };
            songs += 1;
            let mut errs = (Vec::new(), Vec::new());
            for (i, l) in truth.iter().enumerate() {
                if l.toks.len() < 2 || !sung(l, truth.get(i + 1).map(|x| x.start)) { continue; }
                // (word for word only where both split the line alike)
                let real: Vec<f32> = l.toks.iter().map(|w| w.0).collect();
                let g = words_of(&blind, i);
                if g.len() != real.len() { continue; }
                lines_all += 1;
                for (a, t) in g.iter().zip(&real).skip(1) { errs.0.push(a.t - t); }
                if let Some(w) = b.as_ref().map(|b| &b.words[i]).filter(|w| w.len() == real.len()) { covered += 1; for (a, t) in w.iter().zip(&real).skip(1) { errs.1.push(a.t - t); } }
            }
            let mae = |e: &Vec<f32>| if e.is_empty() { f32::NAN } else { e.iter().map(|x| x.abs()).sum::<f32>() / e.len() as f32 };
            println!("{:42} guess {:.2}  borrowed {:.2} ({} words, {} other uploads, speed {:?})", f.file_stem().unwrap().to_string_lossy(), mae(&errs.0), mae(&errs.1), errs.1.len(), others.len(), b.as_ref().map(|b| b.speed));
            guess.extend(errs.0); lent.extend(errs.1);
        }
        let say = |name: &str, e: &Vec<f32>| {
            let n = e.len().max(1) as f32;
            println!("{name}: {} words, {:.3} s off on average; within 0.25 s {:.0} %; over 0.4 s early {:.0} %, late {:.0} %", e.len(), e.iter().map(|x| x.abs()).sum::<f32>() / n,
                100.0 * e.iter().filter(|x| x.abs() <= 0.25).count() as f32 / n, 100.0 * e.iter().filter(|x| **x < -0.4).count() as f32 / n, 100.0 * e.iter().filter(|x| **x > 0.4).count() as f32 / n);
        };
        println!("{songs} songs, {covered} of {lines_all} lines given borrowed words");
        say("worked out", &guess);
        say("borrowed", &lent);
    }

    fn tl(start: f32, end: f32, words: &[(&str, f32)]) -> Timed {
        Timed { start, end, text: words.iter().map(|w| w.0).collect::<Vec<_>>().join(" "), toks: words.iter().enumerate().map(|(k, (w, t))| (*t, if k + 1 < words.len() { format!("{w} ") } else { w.to_string() })).collect() }
    }

    /// The upload as long as ours cuts its lines elsewhere and hears other words than the one
    /// timed word by word, so nothing can be borrowed line for line; it is the same recording
    /// all the same (their lines start where ours do, a tap apart), and theirs is shown as it
    /// is. Not when theirs is another cut (seconds off) or runs at another speed
    #[test]
    fn a_word_timed_upload_of_the_same_recording_is_shown_whole() {
        // (theirs: eight long lines, 6 s apart from 20 s, words spread unevenly)
        let firsts = ["I", "These", "More", "Was", "Gimme", "Who", "Never", "Always"];
        let th: Vec<Timed> = firsts.iter().enumerate().map(|(k, f)| {
            let t = 20.0 + 6.0 * k as f32;
            tl(t, t + 5.2, &[(f, t), ("really", t + 0.5), ("know", t + 0.9), ("what", t + 1.3), ("it", t + 2.4), ("was,", t + 2.6), ("but", t + 3.4), ("not", t + 3.9), ("this", t + 4.4)])
        }).collect();
        assert!(quality(&th).0 <= WORTH.0 && quality(&th).2 <= WORTH.1, "{:?}", quality(&th));
        // (ours: the same song written as two short lines each, other words in the second, 0.7 s early)
        let ours: Vec<(f32, String)> = firsts.iter().enumerate().flat_map(|(k, f)| {
            let t = 20.0 + 6.0 * k as f32 - 0.7;
            [(t, format!("{f} surely knew")), (t + 3.2, "And nothing else".to_string())]
        }).collect();
        assert!(best_words(&ours, std::slice::from_ref(&th)).is_none_or(|b| b.direct + b.again < 8));
        assert!(same_timeline(&ours, &th));
        let (lines, words) = best_whole(&ours, std::slice::from_ref(&th)).expect("shown whole");
        assert_eq!(lines.len(), 9, "{lines:?}");
        assert_eq!(lines[0], (20.0, "I really know what it was, but not this".to_string()));
        assert_eq!(words[0].iter().map(|w| w.t).collect::<Vec<_>>(), vec![20.0, 20.5, 20.9, 21.3, 22.4, 22.6, 23.4, 23.9, 24.4]);
        assert!(words[0][0].space && !words[0][8].space);
        // (after its last line, a rest)
        assert_eq!(lines[8], (67.2, String::new()));
        // (a video with a 7 s intro: ours is 7 s on throughout. Not the same timeline)
        let late: Vec<(f32, String)> = ours.iter().map(|l| (l.0 + 7.0, l.1.clone())).collect();
        assert!(!same_timeline(&late, &th) && best_whole(&late, std::slice::from_ref(&th)).is_none());
        // (ours sped up by a fifth: off within a few lines)
        let fast: Vec<(f32, String)> = ours.iter().map(|l| (l.0 / 1.2, l.1.clone())).collect();
        assert!(!same_timeline(&fast, &th));
        // (other words altogether at the same moments: not the same song)
        let other: Vec<(f32, String)> = ours.iter().map(|l| (l.0, "La la la".to_string())).collect();
        assert!(!same_timeline(&other, &th));
    }

    /// One song's lines (a search answer and the id of the upload playing) given word times
    /// from its other uploads: MONOLITH_LYRICS_SONG=file.json:id
    #[test]
    #[ignore]
    fn one_song_borrows() {
        let Ok(arg) = std::env::var("MONOLITH_LYRICS_SONG") else { return };
        let (file, id) = arg.rsplit_once(':').unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let recs = v.as_array().unwrap();
        let ours = recs.iter().find(|x| x["id"].as_i64() == id.parse().ok()).expect("that id");
        let (lines, _) = parse_full(ours["syncedLyrics"].as_str().unwrap());
        let ups: Vec<Vec<Timed>> = recs.iter().filter(|x| x["hasWordSync"].as_bool() == Some(true)).map(|x| parse_lyricsfile(x["lyricsfile"].as_str().unwrap_or(""))).collect();
        for u in &ups { println!("an upload with word times: {} lines, junk, fill, rushed {:.2?}", u.len(), quality(u)); }
        let b = best_words(&lines, &ups).expect("word times");
        println!("speed {:.4}; {} lines from the same place, {} from the same words elsewhere, of {}", b.speed, b.direct, b.again, lines.iter().filter(|l| !l.1.is_empty()).count());
        let mut l = Lyrics { lines, words: b.words.clone(), ..Default::default() };
        println!("pace from the real words {:.3} s a letter", pace(&l));
        settle(&mut l);
        for (i, (at, text)) in l.lines.iter().enumerate().take(40) {
            if text.is_empty() { continue; }
            println!("{:7.2} {} {}", at, if b.words[i].is_empty() { "guess" } else { "real " }, l.words[i].iter().map(|w| format!("{}@{:.2}", w.text, w.t - at)).collect::<Vec<_>>().join(" "));
        }
    }
    /// The lyrics as the shell would get them now, lrclib asked for real (reads Settings, writes
    /// nothing): MONOLITH_LYRICS_FETCH="artist<tab>title<tab>album<tab>seconds"
    #[test]
    #[ignore]
    fn fetched_for_real() {
        let Ok(arg) = std::env::var("MONOLITH_LYRICS_FETCH") else { return };
        let p: Vec<&str> = arg.split('\t').collect();
        let m = crate::widgets::Media { artist: p[0].into(), title: p[1].into(), album: p.get(2).unwrap_or(&"").to_string(), len: p.get(3).and_then(|x| x.parse().ok()).unwrap_or(0.0), ..Default::default() };
        let t0 = std::time::Instant::now();
        let mut n = 0;
        fetch(&m, &mut |l| {
            n += 1;
            println!("told {n} after {:.1} s: {:?}, {} lines, {} with words", t0.elapsed().as_secs_f32(), l.state, l.lines.len(), l.words.iter().filter(|w| !w.is_empty()).count());
            if n > 1 || std::env::var("MONOLITH_LYRICS_ALL").is_ok() { for (i, (at, text)) in l.lines.iter().enumerate().take(24) { if !text.is_empty() { println!("{:7.2} {}", at, l.words[i].iter().map(|w| format!("{}@{:.2}", w.text, w.t - at)).collect::<Vec<_>>().join(" ")); } } }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_files_own_offset() {
        let (l, w) = super::parse_full("[offset: +500]\n[00:01.00]<00:01.00>one <00:01.50>two\n[00:00.20]zero");
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), [0.0, 0.5]);
        assert_eq!(w[1].iter().map(|x| x.t).collect::<Vec<_>>(), [0.5, 1.0]);
        assert_eq!(super::parse_full("[offset:-1000]\n[00:01.00]a").0[0].0, 2.0);
        assert_eq!(super::parse_full("[offset:soon]\n[00:01.00]a").0[0].0, 1.0);
    }
    // (a "<" that isn't a word's time stays as written (#157))
    #[test]
    fn less_than_kept() {
        let (l, _) = super::parse_full("[00:01.00]I <3 you\n[00:02.00]a <b> c\n[00:03.00]<00:03.10>word <00:03.50>two");
        assert_eq!(l[0].1, "I <3 you");
        assert_eq!(l[1].1, "a <b> c");
        assert_eq!(l[2].1, "word two");
    }
}
