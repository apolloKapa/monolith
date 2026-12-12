//! Renaming many things at once (F2 with more than one selected): text swapped for other text,
//! numbered in order, capitals changed, words put before or after. Every new name is shown
//! before anything happens, with what is wrong with any; done as one step that can be undone.

use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Replace,
    Number,
    Case,
    Add,
    Date,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Replace, Mode::Number, Mode::Case, Mode::Add, Mode::Date];
    pub fn name(self) -> &'static str {
        match self {
            Mode::Replace => "Replace text",
            Mode::Number => "Number them",
            Mode::Case => "Capitals",
            Mode::Add => "Add text",
            Mode::Date => "Add a date",
        }
    }
}

/// which date Mode::Date puts in
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateFrom {
    /// when the file was last changed
    Modified,
    /// when the photo was taken (EXIF), else when it was changed
    Taken,
    Today,
}

impl DateFrom {
    pub const ALL: [DateFrom; 3] = [DateFrom::Taken, DateFrom::Modified, DateFrom::Today];
    pub fn name(self) -> &'static str {
        match self {
            DateFrom::Modified => "When it was changed",
            DateFrom::Taken => "When the photo was taken",
            DateFrom::Today => "Today",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Case {
    Lower,
    Upper,
    Title,
    Sentence,
}

impl Case {
    pub const ALL: [Case; 4] = [Case::Lower, Case::Upper, Case::Title, Case::Sentence];
    pub fn name(self) -> &'static str {
        match self {
            Case::Lower => "all small",
            Case::Upper => "ALL CAPITALS",
            Case::Title => "Each Word Capital",
            Case::Sentence => "First letter capital",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub mode: Mode,
    pub find: String,
    pub with: String,
    pub match_case: bool,
    /// Number: the name, # where the number goes (### for 001)
    pub template: String,
    pub start: u32,
    pub case: Case,
    pub before: String,
    pub after: String,
    /// the endings (.jpg) changed too
    pub ext_too: bool,
    /// Replace: `find` is a regular expression ($1… in `with` are its groups)
    pub regex: bool,
    /// Date: which date, written how (%Y %m %d %H %M %S), before the name or after it
    pub date: DateFrom,
    pub date_format: String,
    pub date_first: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Rule { mode: Mode::Replace, find: String::new(), with: String::new(), match_case: false, template: "Photo #".into(), start: 1, case: Case::Lower, before: String::new(), after: String::new(), ext_too: false, regex: false, date: DateFrom::Taken, date_format: "%Y-%m-%d ".into(), date_first: true }
    }
}

fn replace_any_case(s: &str, find: &str, with: &str) -> String {
    let low = s.to_lowercase();
    let f = find.to_lowercase();
    // (only when lowering keeps every place where it is: else as it is typed)
    if low.len() != s.len() || f.len() != find.len() {
        return s.replace(find, with);
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = low[at..].find(&f) {
        out.push_str(&s[at..at + i]);
        out.push_str(with);
        at += i + f.len();
    }
    out.push_str(&s[at..]);
    out
}

fn recase(s: &str, c: Case) -> String {
    match c {
        Case::Lower => s.to_lowercase(),
        Case::Upper => s.to_uppercase(),
        Case::Title => {
            let mut out = String::new();
            let mut start = true;
            for ch in s.chars() {
                if start { out.extend(ch.to_uppercase()) } else { out.extend(ch.to_lowercase()) }
                start = !ch.is_alphanumeric() && ch != '\'';
            }
            out
        }
        Case::Sentence => {
            let low = s.to_lowercase();
            let mut cs = low.chars();
            match cs.next() {
                Some(f) => f.to_uppercase().chain(cs).collect(),
                None => low,
            }
        }
    }
}

/// what is wrong with the rule itself (a regular expression that doesn't read)
pub fn rule_error(r: &Rule) -> Option<String> {
    (r.mode == Mode::Replace && r.regex && !r.find.is_empty()).then(|| regex::RegexBuilder::new(&r.find).case_insensitive(!r.match_case).build().err().map(|e| format!("That pattern doesn't read: {}", e.to_string().lines().last().unwrap_or("")))).flatten()
}

/// the new names, the things' dates read from `paths` (Mode::Date)
pub fn new_names_at(paths: &[PathBuf], names: &[String], r: &Rule) -> Vec<String> {
    if r.mode != Mode::Date {
        return new_names(names, r);
    }
    let today = crate::util::now();
    let dates: Vec<String> = paths
        .iter()
        .map(|p| {
            let modified = std::fs::metadata(p).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(today);
            let d = match r.date {
                DateFrom::Today => crate::exif::of_secs(today),
                DateFrom::Modified => crate::exif::of_secs(modified),
                DateFrom::Taken => crate::exif::taken(p).unwrap_or_else(|| crate::exif::of_secs(modified)),
            };
            crate::exif::format(d, &r.date_format)
        })
        .collect();
    names
        .iter()
        .zip(dates.iter().chain(std::iter::repeat(&String::new())))
        .map(|(name, date)| {
            let (stem, ext) = if r.ext_too { (name.as_str(), "") } else { crate::util::split_ext(name) };
            let stem = if r.date_first { format!("{date}{stem}") } else { format!("{stem}{date}") };
            if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
        })
        .collect()
}

/// the new names, in the order the old ones are given
pub fn new_names(names: &[String], r: &Rule) -> Vec<String> {
    let re = (r.mode == Mode::Replace && r.regex && !r.find.is_empty()).then(|| regex::RegexBuilder::new(&r.find).case_insensitive(!r.match_case).build().ok()).flatten();
    let digits = (r.start as usize + names.len().saturating_sub(1)).to_string().len();
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (stem, ext) = if r.ext_too { (name.as_str(), "") } else { crate::util::split_ext(name) };
            let stem = match r.mode {
                Mode::Replace if r.find.is_empty() => stem.to_string(),
                Mode::Replace if r.regex => match &re {
                    Some(re) => re.replace_all(stem, r.with.as_str()).into_owned(),
                    None => stem.to_string(),
                },
                Mode::Replace if r.match_case => stem.replace(&r.find, &r.with),
                Mode::Replace => replace_any_case(stem, &r.find, &r.with),
                Mode::Number => {
                    let n = r.start as usize + i;
                    let t = if r.template.contains('#') { r.template.clone() } else { format!("{} #", r.template.trim_end()) };
                    // (the first run of # is the number, at least as wide as it is)
                    let at = t.find('#').unwrap_or(0);
                    let run = t[at..].chars().take_while(|c| *c == '#').count();
                    // (one #: as wide as the biggest number, once there are ten or more)
                    let width = if run > 1 { run } else if names.len() >= 10 { digits } else { 1 };
                    format!("{}{:0width$}{}", &t[..at], n, &t[at + run..], width = width)
                }
                Mode::Case => recase(stem, r.case),
                Mode::Add => format!("{}{stem}{}", r.before, r.after),
                Mode::Date => stem.to_string(),
            };
            if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
        })
        .collect()
}

/// what is wrong with each new name (None: fine). `paths` are the things' paths now.
pub fn problems(paths: &[PathBuf], new: &[String]) -> Vec<Option<String>> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut twice: HashSet<PathBuf> = HashSet::new();
    let targets: Vec<Option<PathBuf>> = paths.iter().zip(new).map(|(p, n)| p.parent().map(|d| d.join(n.trim()))).collect();
    for t in targets.iter().flatten() {
        if !seen.insert(t.clone()) {
            twice.insert(t.clone());
        }
    }
    let renamed: HashSet<&PathBuf> = paths.iter().collect();
    paths
        .iter()
        .zip(new)
        .zip(&targets)
        .map(|((p, n), t)| {
            let n = n.trim();
            if n.is_empty() {
                return Some("no name".into());
            }
            if n.contains('/') || n == "." || n == ".." {
                return Some("can't have /".into());
            }
            if n.len() > 255 {
                return Some("too long".into());
            }
            let t = t.as_ref()?;
            if twice.contains(t) {
                return Some("two get this name".into());
            }
            // (taken by something not being renamed: one of these moving away frees its name)
            if t != p && !renamed.contains(t) && std::fs::symlink_metadata(t).is_ok() {
                return Some("taken".into());
            }
            None
        })
        .collect()
}

/// the renames done; (where each is now, where it was), for undoing. Each goes to a passing
/// name first, so names can be swapped round.
pub fn apply(paths: &[PathBuf], new: &[String]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if problems(paths, new).iter().any(|p| p.is_some()) {
        return Err("Some of the new names won't do".into());
    }
    let todo: Vec<(PathBuf, PathBuf)> = paths.iter().zip(new).filter_map(|(p, n)| {
        let to = p.parent()?.join(n.trim());
        (to != *p).then(|| (p.clone(), to))
    }).collect();
    let mut passing: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    let undo_passing = |done: &[(PathBuf, PathBuf, PathBuf)]| {
        for (from, mid, _) in done.iter().rev() {
            let _ = std::fs::rename(mid, from);
        }
    };
    for (i, (from, to)) in todo.iter().enumerate() {
        let mid = from.with_file_name(format!(".strata-renaming-{}-{i}", std::process::id()));
        if let Err(e) = std::fs::rename(from, &mid) {
            undo_passing(&passing);
            return Err(format!("Couldn't rename “{}”: {e}", from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        }
        passing.push((from.clone(), mid, to.clone()));
    }
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (k, (from, mid, to)) in passing.iter().enumerate() {
        // (never onto something: it was checked, but something may have come since)
        let r = if std::fs::symlink_metadata(to).is_ok() { Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "the name is taken now")) } else { std::fs::rename(mid, to) };
        if let Err(e) = r {
            // (what didn't go yet goes back to its old name; what did, stays renamed)
            for (f, m, _) in &passing[k..] {
                let _ = std::fs::rename(m, f);
            }
            return Err(format!("Renamed {} of {}, then: {e}", done.len(), passing.len()));
        }
        done.push((to.clone(), from.clone()));
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    #[test]
    fn patterns_and_dates() {
        let names: Vec<String> = ["IMG_0001.jpg", "IMG_0002.jpg"].iter().map(|s| s.to_string()).collect();
        let r = Rule { mode: Mode::Replace, regex: true, find: r"img_(\d+)".into(), with: "Trip-$1".into(), ..Default::default() };
        assert_eq!(new_names(&names, &r), ["Trip-0001.jpg", "Trip-0002.jpg"]);
        let bad = Rule { find: "(".into(), ..r.clone() };
        assert!(rule_error(&bad).is_some());
        assert_eq!(new_names(&names, &bad), names, "a pattern that doesn't read changes nothing");
        let d = std::env::temp_dir().join(format!("strata-rdate-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.txt");
        std::fs::write(&p, "x").unwrap();
        let r = Rule { mode: Mode::Date, date: DateFrom::Modified, date_format: "%Y ".into(), ..Default::default() };
        let got = new_names_at(&[p.clone()], &["a.txt".into()], &r);
        assert!(got[0].ends_with(" a.txt") && got[0].len() == "2026 a.txt".len(), "{got:?}");
        let r = Rule { date_first: false, date_format: " (%Y)".into(), ..r };
        assert!(new_names_at(&[p], &["a.txt".into()], &r)[0].starts_with("a ("));
        let _ = std::fs::remove_dir_all(&d);
    }

    use super::*;

    fn rule(f: impl FnOnce(&mut Rule)) -> Rule {
        let mut r = Rule::default();
        f(&mut r);
        r
    }

    #[test]
    fn the_new_names() {
        let names: Vec<String> = ["IMG_001.JPG", "img_002.jpg", "notes.tar.gz"].iter().map(|s| s.to_string()).collect();
        assert_eq!(new_names(&names, &rule(|r| { r.find = "img_".into(); r.with = "Trip ".into(); })), ["Trip 001.JPG", "Trip 002.jpg", "notes.tar.gz"]);
        assert_eq!(new_names(&names, &rule(|r| { r.find = "img_".into(); r.with = "x".into(); r.match_case = true; })), ["IMG_001.JPG", "x002.jpg", "notes.tar.gz"]);
        assert_eq!(new_names(&names, &rule(|r| { r.mode = Mode::Number; r.template = "Trip ###".into(); })), ["Trip 001.JPG", "Trip 002.jpg", "Trip 003.tar.gz"]);
        assert_eq!(new_names(&names, &rule(|r| { r.mode = Mode::Number; r.template = "Trip".into(); r.start = 9; })), ["Trip 9.JPG", "Trip 10.jpg", "Trip 11.tar.gz"]);
        assert_eq!(new_names(&names, &rule(|r| { r.mode = Mode::Case; r.case = Case::Lower; })), ["img_001.JPG", "img_002.jpg", "notes.tar.gz"]);
        assert_eq!(new_names(&names, &rule(|r| { r.mode = Mode::Case; r.case = Case::Lower; r.ext_too = true; })), ["img_001.jpg", "img_002.jpg", "notes.tar.gz"]);
        assert_eq!(new_names(&["my holiday photos.png".to_string()], &rule(|r| { r.mode = Mode::Case; r.case = Case::Title; })), ["My Holiday Photos.png"]);
        assert_eq!(new_names(&names[..1], &rule(|r| { r.mode = Mode::Add; r.before = "2026 ".into(); r.after = " (old)".into(); })), ["2026 IMG_001 (old).JPG"]);
        let ten: Vec<String> = (0..12).map(|i| format!("f{i}.txt")).collect();
        assert_eq!(new_names(&ten, &rule(|r| { r.mode = Mode::Number; r.template = "Page #".into(); }))[0], "Page 01.txt");
    }

    #[test]
    fn swapped_names_and_problems() {
        let d = std::env::temp_dir().join(format!("strata-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in [("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C")] {
            std::fs::write(d.join(n), t).unwrap();
        }
        let paths = vec![d.join("a.txt"), d.join("b.txt")];
        // a and b swap names
        let new = vec!["b.txt".to_string(), "a.txt".to_string()];
        assert_eq!(problems(&paths, &new), [None, None]);
        let done = apply(&paths, &new).unwrap();
        assert_eq!(done.len(), 2);
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "A");
        // onto c, which isn't being renamed; two the same; a slash
        let p = problems(&paths, &["c.txt".to_string(), "x/y".to_string()]);
        assert_eq!(p[0].as_deref(), Some("taken"));
        assert_eq!(p[1].as_deref(), Some("can't have /"));
        assert_eq!(problems(&paths, &["z".to_string(), "z".to_string()])[0].as_deref(), Some("two get this name"));
        assert!(apply(&paths, &["c.txt".to_string(), "q".to_string()]).is_err());
        assert!(d.join("a.txt").exists() && d.join("b.txt").exists(), "nothing happened");
        let _ = std::fs::remove_dir_all(&d);
    }
}
