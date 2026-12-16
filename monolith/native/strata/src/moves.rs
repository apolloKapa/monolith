//! Moves and renames told to the other Strata windows at once: a small note under
//! $XDG_RUNTIME_DIR that each window watches. With it they put the moved rows right without
//! reading the two folders again first; they still read them after, to be sure (#118).

use std::path::{Path, PathBuf};

/// the most moves a note carries (more: the windows read the folders, as before)
const MOST: usize = 2000;

/// the folder the note is in (watched by every window)
pub fn dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| crate::util::cache_dir().join("strata")).join("strata-moves")
}

/// a stamp no two notes share (time in ms, this window's number)
fn stamp() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{ms}-{}", std::process::id())
}

/// moved or renamed (was, now): told to the other windows
pub fn tell(pairs: &[(PathBuf, PathBuf)]) {
    let pairs: Vec<[&str; 2]> = pairs.iter().filter_map(|(a, b)| Some([a.to_str()?, b.to_str()?])).take(MOST).collect();
    if pairs.is_empty() {
        return;
    }
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    let text = serde_json::json!({ "from": std::process::id(), "stamp": stamp(), "pairs": pairs }).to_string();
    // (written beside it and put in place whole: a window never reads half of one)
    let tmp = d.join(format!(".last-{}", std::process::id()));
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, d.join("last")).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// the note, if it is another window's and not seen yet (`seen`: the last stamp read)
pub fn heard(seen: &mut String) -> Option<Vec<(PathBuf, PathBuf)>> {
    read_note(&dir().join("last"), seen)
}

fn read_note(file: &Path, seen: &mut String) -> Option<Vec<(PathBuf, PathBuf)>> {
    let text = std::fs::read_to_string(file).ok()?;
    let j: serde_json::Value = serde_json::from_str(&text).ok()?;
    let st = j["stamp"].as_str()?.to_string();
    if st == *seen {
        return None;
    }
    *seen = st;
    if j["from"].as_u64() == Some(std::process::id() as u64) {
        return None;
    }
    Some(j["pairs"].as_array()?.iter().filter_map(|p| Some((PathBuf::from(p[0].as_str()?), PathBuf::from(p[1].as_str()?)))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_heard_once_and_not_by_its_writer() {
        let d = std::env::temp_dir().join(format!("strata-moves-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("last");
        std::fs::write(&f, r#"{"from":1,"stamp":"5-1","pairs":[["/a/x","/b/x"]]}"#).unwrap();
        let mut seen = String::new();
        assert_eq!(read_note(&f, &mut seen), Some(vec![(PathBuf::from("/a/x"), PathBuf::from("/b/x"))]));
        assert_eq!(read_note(&f, &mut seen), None, "once");
        std::fs::write(&f, format!(r#"{{"from":{},"stamp":"6-1","pairs":[["/a/y","/b/y"]]}}"#, std::process::id())).unwrap();
        assert_eq!(read_note(&f, &mut seen), None, "this window's own");
        let _ = std::fs::remove_dir_all(&d);
    }
}
