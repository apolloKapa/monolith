//! Renaming many things at once (F2 with more than one selected): text swapped for other text,
//! numbered in order, capitals changed, words put before or after. Every new name is shown
//! before anything happens, with what is wrong with any; done as one step that can be undone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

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
            DateFrom::Taken => "When the photo was taken (else its file time)",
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
    /// Date, when the photo was taken: one without a capture date keeps its name (else it gets
    /// its EXIF write date or the file's time, which may be an export's or a copy's (#346))
    pub skip_undated: bool,
}

/// where a Date rename's date came from, said beside each name in the preview (#346)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateSaid {
    /// the photo's capture date
    Taken,
    /// the EXIF date the picture was last written (an edit or an export)
    Written,
    /// the file's own time
    FileTime,
    Today,
    /// no capture date, and those are skipped: the name is kept
    Skipped,
}

impl DateSaid {
    pub fn words(self) -> &'static str {
        match self {
            DateSaid::Taken => "taken",
            DateSaid::Written => "EXIF date: edited or exported",
            DateSaid::FileTime => "file time",
            DateSaid::Today => "today",
            DateSaid::Skipped => "kept: no capture date",
        }
    }
}

impl Default for Rule {
    fn default() -> Self {
        Rule { mode: Mode::Replace, find: String::new(), with: String::new(), match_case: false, template: "Photo #".into(), start: 1, case: Case::Lower, before: String::new(), after: String::new(), ext_too: false, regex: false, date: DateFrom::Taken, date_format: "%Y-%m-%d ".into(), date_first: true, skip_undated: false }
    }
}

fn replace_any_case(s: &str, find: &str, with: &str) -> String {
    // (letter by letter, each lowered on its own: places in the name kept even where lowering
    // changes a letter's length ("İ_PHOTO": "photo" was missed) (#342))
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let f: Vec<char> = find.chars().collect();
    if f.is_empty() {
        return s.to_string();
    }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if i + f.len() <= chars.len() && chars[i..i + f.len()].iter().zip(&f).all(|((_, a), b)| same(*a, *b)) {
            out.push_str(with);
            i += f.len();
        } else {
            out.push(chars[i].1);
            i += 1;
        }
    }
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
        // (the first letter: past a leading dot or number, ".NOTES" is ".Notes" (#343))
        Case::Sentence => {
            let mut out = String::new();
            let mut done = false;
            for ch in s.to_lowercase().chars() {
                if !done && ch.is_alphabetic() {
                    out.extend(ch.to_uppercase());
                    done = true;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
}

/// what is wrong with the rule itself (a regular expression that doesn't read)
pub fn rule_error(r: &Rule) -> Option<String> {
    (r.mode == Mode::Replace && r.regex && !r.find.is_empty()).then(|| regex::RegexBuilder::new(&r.find).case_insensitive(!r.match_case).build().err().map(|e| format!("That pattern doesn't read: {}", e.to_string().lines().last().unwrap_or("")))).flatten()
}

/// when a photo was taken, read once for each file as it is (its size and time): the preview is
/// drawn again and again as the format is typed, and each time read every photo's start (#344)
fn taken_kept(p: &Path, meta: Option<&std::fs::Metadata>) -> Option<(crate::exif::Taken, bool)> {
    use std::os::unix::fs::MetadataExt;
    type Kept = std::collections::HashMap<(PathBuf, i64, i64, u64), Option<(crate::exif::Taken, bool)>>;
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let key = meta.map(|m| (p.to_path_buf(), m.mtime(), m.mtime_nsec(), m.len()));
    if let Some(k) = &key {
        if let Some(v) = KEPT.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(k).copied())) {
            return v;
        }
    }
    let v = crate::exif::taken_how(p);
    if let (Some(k), Ok(mut g)) = (key, KEPT.lock()) {
        let m = g.get_or_insert_with(Default::default);
        if m.len() > 20_000 {
            m.clear();
        }
        m.insert(k, v);
    }
    v
}

/// the new names, the things' dates read from `paths` (Mode::Date)
#[cfg(test)]
pub fn new_names_at(paths: &[PathBuf], names: &[String], r: &Rule) -> Vec<String> {
    new_names_said(paths, names, r).0
}

/// …and, renaming by date, where each one's date came from
pub fn new_names_said(paths: &[PathBuf], names: &[String], r: &Rule) -> (Vec<String>, Vec<Option<DateSaid>>) {
    if r.mode != Mode::Date {
        return (new_names(names, r), Vec::new());
    }
    use std::os::unix::fs::MetadataExt;
    let today = crate::util::now();
    let dates: Vec<(String, DateSaid)> = paths
        .iter()
        .map(|p| {
            // (the time as it is, before 1970 too: it went to today (#345))
            let meta = std::fs::metadata(p).ok();
            let modified = meta.as_ref().map(|m| m.mtime()).unwrap_or(today);
            let (d, said) = match r.date {
                DateFrom::Today => (crate::exif::of_secs(today), DateSaid::Today),
                DateFrom::Modified => (crate::exif::of_secs(modified), DateSaid::FileTime),
                DateFrom::Taken => match taken_kept(p, meta.as_ref()) {
                    Some((d, true)) => (d, DateSaid::Taken),
                    _ if r.skip_undated => return (String::new(), DateSaid::Skipped),
                    Some((d, false)) => (d, DateSaid::Written),
                    None => (crate::exif::of_secs(modified), DateSaid::FileTime),
                },
            };
            (crate::exif::format(d, &r.date_format), said)
        })
        .collect();
    let blank = (String::new(), DateSaid::Today);
    names
        .iter()
        .zip(dates.iter().chain(std::iter::repeat(&blank)))
        .map(|(name, (date, said))| {
            if *said == DateSaid::Skipped {
                return (name.clone(), Some(*said));
            }
            let (stem, ext) = if r.ext_too { (name.as_str(), "") } else { crate::util::split_ext(name) };
            let stem = if r.date_first { format!("{date}{stem}") } else { format!("{stem}{date}") };
            (if ext.is_empty() { stem } else { format!("{stem}.{ext}") }, Some(*said))
        })
        .unzip()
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
    // (the names exactly as shown: a space at an end is part of the name. Trimmed here only,
    // " draft.txt" untouched by the rule was renamed "draft.txt" too, and Undo gave back another
    // spelling (#340, #341))
    let targets: Vec<Option<PathBuf>> = paths.iter().zip(new).map(|(p, n)| p.parent().map(|d| d.join(n))).collect();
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
            if n.trim().is_empty() {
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
#[cfg(test)]
pub fn apply(paths: &[PathBuf], new: &[String]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    match apply_partly(paths, new) {
        (done, None) => Ok(done),
        (_, Some(e)) => Err(e),
    }
}

/// a rename that never goes onto something there (it was checked, but something may have come
/// since): the kernel's own no-replace where there is one
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let (a, b) = (std::ffi::CString::new(from.as_os_str().as_bytes())?, std::ffi::CString::new(to.as_os_str().as_bytes())?);
        let r = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
        if r == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        // (a drive that can't do it (some network ones): asked the plain way)
        if !matches!(e.raw_os_error(), Some(libc::EINVAL) | Some(libc::ENOSYS)) {
            return Err(e);
        }
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "the name is taken now"));
    }
    std::fs::rename(from, to)
}

// (tests: the final rename that fails, as if something got in the way)
#[cfg(test)]
thread_local! {
    static FAIL_AT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// …as far as it gets: what was renamed (now, was), even when it then fails, so it can be taken
/// back (#97)
pub fn apply_partly(paths: &[PathBuf], new: &[String]) -> (Vec<(PathBuf, PathBuf)>, Option<String>) {
    if problems(paths, new).iter().any(|p| p.is_some()) {
        return (Vec::new(), Some("Some of the new names won't do".into()));
    }
    let todo: Vec<(PathBuf, PathBuf)> = paths.iter().zip(new).filter_map(|(p, n)| {
        let to = p.parent()?.join(n);
        (to != *p).then(|| (p.clone(), to))
    }).collect();
    let mut passing: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (what didn't get its new name: back to its old one, or (when a renamed one has that now) a
    // free name beside it; never onto anything (#97))
    let put_back = |left: &[(PathBuf, PathBuf, PathBuf)], done: &mut Vec<(PathBuf, PathBuf)>| -> Vec<String> {
        let mut said = Vec::new();
        for (from, mid, _) in left.iter().rev() {
            match rename_new(mid, from) {
                Ok(()) => {}
                Err(_) => {
                    let free = crate::util::unique(from.parent().unwrap_or(Path::new("/")), &name(from));
                    match rename_new(mid, &free) {
                        Ok(()) => {
                            said.push(format!("“{}” is “{}” now (its name was taken)", name(from), name(&free)));
                            done.push((free, from.clone()));
                        }
                        Err(e) => said.push(format!("“{}” is left as “{}”: {e}", name(from), name(mid))),
                    }
                }
            }
        }
        said
    };
    for (i, (from, to)) in todo.iter().enumerate() {
        let mid = from.with_file_name(format!(".strata-renaming-{}-{i}", std::process::id()));
        if let Err(e) = rename_new(from, &mid) {
            let mut done = Vec::new();
            let said = put_back(&passing, &mut done);
            let mut msg = format!("Couldn't rename “{}”: {e}", name(from));
            for x in said {
                msg += &format!(". {x}");
            }
            return (done, Some(msg));
        }
        passing.push((from.clone(), mid, to.clone()));
    }
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (k, (from, mid, to)) in passing.iter().enumerate() {
        #[cfg(test)]
        let r = if FAIL_AT.with(|f| f.get()) == Some(k) { Err(std::io::Error::other("made to fail")) } else { rename_new(mid, to) };
        #[cfg(not(test))]
        let r = rename_new(mid, to);
        if let Err(e) = r {
            let n = done.len();
            let said = put_back(&passing[k..], &mut done);
            let mut msg = format!("Renamed {n} of {}, then: {e}", passing.len());
            for x in said {
                msg += &format!(". {x}");
            }
            return (done, Some(msg));
        }
        done.push((to.clone(), from.clone()));
    }
    (done, None)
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
        assert!(new_names_at(&[p.clone()], &["a.txt".into()], &r)[0].starts_with("a ("));
        // (no capture date: the file's time, said so; or left as it is when asked (#346))
        let r = Rule { mode: Mode::Date, date: DateFrom::Taken, date_format: "%Y ".into(), ..Default::default() };
        let (n, said) = new_names_said(&[p.clone()], &["a.txt".into()], &r);
        assert_ne!(n[0], "a.txt");
        assert_eq!(said[0], Some(DateSaid::FileTime));
        let r = Rule { skip_undated: true, ..r };
        let (n, said) = new_names_said(&[p], &["a.txt".into()], &r);
        assert_eq!(n[0], "a.txt");
        assert_eq!(said[0], Some(DateSaid::Skipped));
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
        // (any case, with a letter that changes length when lowered (#342); the first letter past
        // a dot (#343))
        assert_eq!(replace_any_case("İ_PHOTO", "photo", "pic"), "İ_pic");
        assert_eq!(recase(".NOTES", Case::Sentence), ".Notes");
        assert_eq!(recase("2024 TRIP", Case::Sentence), "2024 Trip");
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
        // (a name with a space at its start, left as it is by the rule, isn't renamed (#340))
        let sp = paths[0].parent().unwrap().join(" draft.txt");
        std::fs::write(&sp, "").unwrap();
        assert!(apply(std::slice::from_ref(&sp), &[" draft.txt".to_string()]).unwrap().is_empty());
        assert!(sp.exists());
        assert!(d.join("a.txt").exists() && d.join("b.txt").exists(), "nothing happened");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a batch that fails part way: nothing is renamed onto anything, and what was renamed is
    /// given back for Undo (#97)
    #[test]
    fn a_failed_batch_never_renames_onto_a_file() {
        let d = std::env::temp_dir().join(format!("strata-rfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in [("a", "A"), ("b", "B")] {
            std::fs::write(d.join(n), t).unwrap();
        }
        let read = |n: &str| std::fs::read_to_string(d.join(n)).unwrap();
        // (a and b swapped, the second rename failing: b's old name is a's now, so b gets a free
        // name instead of going over it)
        let paths = vec![d.join("a"), d.join("b")];
        let names = vec!["b".to_string(), "a".to_string()];
        FAIL_AT.with(|f| f.set(Some(1)));
        let (done, e) = apply_partly(&paths, &names);
        FAIL_AT.with(|f| f.set(None));
        assert!(e.unwrap().contains("its name was taken"));
        assert_eq!(read("b"), "A");
        assert_eq!(read("b (1)"), "B", "not written over");
        assert_eq!(done, vec![(d.join("b"), d.join("a")), (d.join("b (1)"), d.join("b"))], "given back for Undo");
        // (Undo: each back to its old name)
        let now: Vec<PathBuf> = done.iter().map(|x| x.0.clone()).collect();
        let was: Vec<String> = done.iter().map(|x| x.1.file_name().unwrap().to_string_lossy().into_owned()).collect();
        apply(&now, &was).unwrap();
        assert_eq!((read("a"), read("b")), ("A".into(), "B".into()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
