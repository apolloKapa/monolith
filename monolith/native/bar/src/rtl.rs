//! Words written from right to left (Hebrew, Arabic, Persian, Urdu), put in the order they're seen.
//! The painter writes letters from left to right as they come, so such a word came out backwards
//! and Arabic's letters stood apart. Here: a line's direction, its words' places in a row, and a
//! word as it's drawn (its letters turned round, Arabic's in their joined shapes). For the lyrics.

/// a letter of a script written from right to left
pub fn is(c: char) -> bool { matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc) }

/// the text reads from right to left: its first letter does
pub fn line(t: &str) -> bool { t.chars().find(|c| c.is_alphabetic()).is_some_and(is) }

/// where a row's words stand, from the left: their numbers. `rtl`: each one's own direction
/// (None: a number, a sign: goes with the word before it); `base`: the line's
pub fn order(rtl: &[Option<bool>], base: bool) -> Vec<usize> {
    let mut dir = base;
    let dirs: Vec<bool> = rtl.iter().map(|d| { if let Some(d) = d { dir = *d; } dir }).collect();
    let mut runs: Vec<(bool, Vec<usize>)> = Vec::new();
    for (i, d) in dirs.iter().enumerate() {
        match runs.last_mut() { Some(r) if r.0 == *d => r.1.push(i), _ => runs.push((*d, vec![i])) }
    }
    if base { runs.reverse(); }
    runs.into_iter().flat_map(|(d, mut r)| { if d { r.reverse(); } r }).collect()
}

/// a word's own direction (None: it has no letters)
pub fn word(t: &str) -> Option<bool> { t.chars().find(|c| c.is_alphabetic()).map(is) }

/// the letter's joined shapes start here in Unicode's presentation forms, and how many it has
/// (4: alone, at the end, at the start, in the middle; 2: alone, at the end; 1: alone)
fn forms(c: char) -> Option<(u32, u32)> {
    Some(match c as u32 {
        0x621 => (0xfe80, 1), 0x622 => (0xfe81, 2), 0x623 => (0xfe83, 2), 0x624 => (0xfe85, 2), 0x625 => (0xfe87, 2), 0x626 => (0xfe89, 4),
        0x627 => (0xfe8d, 2), 0x628 => (0xfe8f, 4), 0x629 => (0xfe93, 2), n @ 0x62a..=0x62e => (0xfe95 + (n - 0x62a) * 4, 4),
        n @ 0x62f..=0x632 => (0xfea9 + (n - 0x62f) * 2, 2), n @ 0x633..=0x63a => (0xfeb1 + (n - 0x633) * 4, 4),
        n @ 0x641..=0x647 => (0xfed1 + (n - 0x641) * 4, 4), 0x648 => (0xfeed, 2), 0x649 => (0xfeef, 2), 0x64a => (0xfef1, 4),
        0x679 => (0xfb66, 4), 0x67e => (0xfb56, 4), 0x686 => (0xfb7a, 4), 0x688 => (0xfb88, 2), 0x691 => (0xfb8c, 2), 0x698 => (0xfb8a, 2),
        0x6a9 => (0xfb8e, 4), 0x6af => (0xfb92, 4), 0x6ba => (0xfb9e, 2), 0x6be => (0xfbaa, 4), 0x6c1 => (0xfba6, 4), 0x6cc => (0xfbfc, 4), 0x6d2 => (0xfbae, 2),
        _ => return None,
    })
}
/// a mark over or under a letter (a vowel): not drawn, the letters read without
fn mark(c: char) -> bool { matches!(c as u32, 0x591..=0x5bd | 0x5bf | 0x5c1 | 0x5c2 | 0x5c4 | 0x5c5 | 0x5c7 | 0x610..=0x61a | 0x64b..=0x65f | 0x670 | 0x6d6..=0x6dc | 0x6df..=0x6e4 | 0x6e7 | 0x6e8 | 0x6ea..=0x6ed) }

/// Arabic letters as they join; anything else as it is
fn joined(t: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(t.len());
    let mut before = false; // the letter before joins on to this one
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        // (a stretched join, tatweel: letters join through it)
        if c == '\u{640}' { out.push(c); before = true; i += 1; continue; }
        let Some((at, n)) = forms(c) else { out.push(c); before = false; i += 1; continue };
        // (lam and alef are one letter)
        if c == '\u{644}' {
            if let Some(k) = t.get(i + 1).and_then(|a| match *a as u32 { 0x622 => Some(0), 0x623 => Some(1), 0x625 => Some(2), 0x627 => Some(3), _ => None }) {
                out.push(char::from_u32(0xfef5 + k * 2 + before as u32).unwrap_or(c));
                before = false; i += 2;
                continue;
            }
        }
        let on = n == 4 && t.get(i + 1).is_some_and(|x| *x == '\u{640}' || forms(*x).is_some_and(|f| f.1 > 1));
        let k = match (before && n > 1, on) { (false, false) => 0, (true, false) => 1, (false, true) => 2, (true, true) => 3 };
        out.push(char::from_u32(at + k).unwrap_or(c));
        before = on;
        i += 1;
    }
    out
}

/// a word as it's drawn from left to right. `shapes`: Arabic's letters joined (a font may lack them)
pub fn shown(t: &str, shapes: bool) -> String {
    if !t.chars().any(is) { return t.to_string(); }
    let plain: Vec<char> = t.chars().filter(|c| !mark(*c)).collect();
    let l = if shapes { joined(&plain) } else { plain };
    // (turned round, a number or a Latin name in it left as it reads; brackets face the other way)
    let mut out: Vec<char> = Vec::with_capacity(l.len());
    let mut k = l.len();
    while k > 0 {
        let c = l[k - 1];
        let ltr = |c: char| c.is_alphanumeric() && !is(c) || matches!(c as u32, 0x660..=0x669 | 0x6f0..=0x6f9);
        if ltr(c) {
            let mut a = k;
            while a > 0 && (ltr(l[a - 1]) || (".,:'’-".contains(l[a - 1]) && a > 1 && ltr(l[a - 2]))) { a -= 1; }
            out.extend(&l[a..k]);
            k = a;
            continue;
        }
        out.push(match c { '(' => ')', ')' => '(', '[' => ']', ']' => '[', '{' => '}', '}' => '{', '<' => '>', '>' => '<', '«' => '»', '»' => '«', c => c });
        k -= 1;
    }
    out.into_iter().collect()
}

/// a line that is already in the order it's seen begins with one of these (never drawn, no
/// width): the first when the line reads from left to right, the second from right to left
pub const SEEN: char = '\u{200e}';
pub const SEEN_RTL: char = '\u{200f}';
/// `t` was put in order already
pub fn is_seen(t: &str) -> bool { t.starts_with([SEEN, SEEN_RTL]) }

/// a whole line as it's drawn from left to right: its words where they're read, each as `shown`
/// gives it. None: nothing in it reads from right to left, or it was done already. `lacks`: a
/// letter no font has (a word's Arabic letters stay apart then, as they came)
pub fn seen(t: &str, lacks: &mut dyn FnMut(char) -> bool) -> Option<String> {
    if is_seen(t) || !t.chars().any(is) { return None; }
    let words: Vec<&str> = t.split(' ').collect();
    let dirs: Vec<Option<bool>> = words.iter().map(|w| word(w)).collect();
    let base = line(t);
    let mut out = String::with_capacity(t.len() + 4);
    out.push(if base { SEEN_RTL } else { SEEN });
    for (n, i) in order(&dirs, base).into_iter().enumerate() {
        if n > 0 { out.push(' '); }
        let j = shown(words[i], true);
        if j.chars().any(&mut *lacks) { out.push_str(&shown(words[i], false)); } else { out.push_str(&j); }
    }
    Some(out)
}

thread_local! { static KEPT: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::new(std::collections::HashMap::new()); }
/// a line put in order before (the same titles are drawn for every picture)
pub fn kept(t: &str) -> Option<String> { KEPT.with(|k| k.borrow().get(t).cloned()) }
pub fn keep(t: &str, v: &str) { KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() >= 256 { k.clear(); } k.insert(t.to_string(), v.to_string()); }) }

#[cfg(test)]
mod tests {
    use super::*;
    /// a line is put in the order it's seen once, and marked: put in again, it stays
    #[test]
    fn a_line_is_put_in_order_once() {
        let mut none = |_: char| false;
        assert_eq!(seen("hello world", &mut none), None);
        // (Hebrew: the words change places and each is turned round)
        assert_eq!(seen("שלום עולם", &mut none).as_deref(), Some("\u{200f}םלוע םולש"));
        // (a line that begins in English keeps its order, the Hebrew word in it turned round)
        assert_eq!(seen("Song שלום (live)", &mut none).as_deref(), Some("\u{200e}Song םולש (live)"));
        let once = seen("مرحبا بالعالم - Track 2", &mut none).unwrap();
        assert!(once.starts_with(SEEN_RTL) && once.contains("Track 2") && once.chars().any(|c| (0xfe70..=0xfefc).contains(&(c as u32))), "{once}");
        assert_eq!(seen(&once, &mut none), None);
        // (a font without the joined shapes: the letters as they came, still turned round)
        let mut all = |c: char| (0xfe70..=0xfefc).contains(&(c as u32));
        let apart = seen("مرحبا", &mut all).unwrap();
        assert_eq!(apart, "\u{200f}ابحرم");
    }
    #[test]
    fn which_way_a_line_reads() {
        assert!(line("שלום עולם") && line("«مرحبا» hi") && line("12 שלום"));
        assert!(!line("hello שלום") && !line("123 !") && !line("こんにちは"));
    }
    #[test]
    fn words_stand_where_they_are_read() {
        let w = |l: &[&str]| l.iter().map(|t| word(t)).collect::<Vec<_>>();
        assert_eq!(order(&w(&["a", "b", "c"]), false), [0, 1, 2]);
        assert_eq!(order(&w(&["א", "ב", "ג"]), true), [2, 1, 0]);
        // (an English name of two words in a Hebrew line reads on from left to right)
        assert_eq!(order(&w(&["א", "New", "York", "ב"]), true), [3, 1, 2, 0]);
        assert_eq!(order(&w(&["say", "שלום", "עולם", "now"]), false), [0, 2, 1, 3]);
        assert_eq!(order(&w(&["א", "7", "ב"]), true), [2, 1, 0]);
    }
    #[test]
    fn a_word_as_it_is_drawn() {
        assert_eq!(shown("hello", true), "hello");
        assert_eq!(shown("שלום", true), "םולש");
        assert_eq!(shown("(שלום)", true), "(םולש)");
        assert_eq!(shown("ב2024", true), "2024ב");
        // beh joins on, alef only back, beh stands alone after it
        assert_eq!(shown("باب", true).chars().rev().map(|c| c as u32).collect::<Vec<_>>(), [0xfe91, 0xfe8e, 0xfe8f]);
        // seen between two: in the middle; lam and alef one letter; the vowel marks left out
        assert_eq!(shown("سَلام", true).chars().rev().map(|c| c as u32).collect::<Vec<_>>(), [0xfeb3, 0xfefc, 0xfee1]);
        assert_eq!(shown("سلام", false).chars().rev().collect::<String>(), "سلام");
    }
}
