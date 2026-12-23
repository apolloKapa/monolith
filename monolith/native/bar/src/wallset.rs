//! A wallpaper set by its file, from outside the picker (#81): `monolith wallpaper set <file>`, which
//! Strata's "Use as wallpaper" runs too. This is the asking side: the file is looked at here, then
//! named to the running shell, which puts it on the way the picker's Apply does (App::wall_sent)
//! and says so back.
//!
//! It answers with "ok" (on every screen) or "ok <screen>" and ends with 0; with the reason on
//! stderr and 1 when the file won't do; and with `NO_ANSWER` when no shell said anything.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::i18n::{tr, trf};

/// (another code than a file that won't do: Strata says that one in its own words)
pub const NO_ANSWER: i32 = 3;
/// what the message to the shell starts with; the file's path follows as a JSON string, so a
/// name with spaces, quotes or a new line in it is still one name
pub const ASK: &str = "wallpaper set ";

/// `monolith-bar msg wallpaper set <file>`, when that's what this was started as: done, and how it
/// ended. (The arguments as they are: a name that isn't UTF-8 would stop std::env::args)
pub fn client() -> Option<i32> {
    let a: Vec<OsString> = std::env::args_os().skip(1).collect();
    if a.len() != 4 || a[0] != "msg" || a[1] != "wallpaper" || a[2] != "set" { return None; }
    let p = std::path::absolute(Path::new(&a[3])).unwrap_or_else(|_| PathBuf::from(&a[3]));
    if let Some(why) = refused(&p) { eprintln!("{why}"); return Some(1); }
    let name = p.to_string_lossy().into_owned();
    // (a video's still, for the moment before it plays, the colours made from it, the lock and the
    // login screens: the picker makes them for the videos in its folder, this one may be anywhere)
    if crate::wall::is_video(&name) {
        let still = PathBuf::from(crate::wall::still_of(&name));
        let at = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        if !still.is_file() || at(&still) < at(&p) { let _ = crate::wall::make_still(&p, &still); }
    }
    match ask(&crate::socket_path(), &name) {
        Some(said) if said == "ok" || said.starts_with("ok ") => { println!("{said}"); Some(0) }
        Some(_) => { eprintln!("{}", tr("Monolith couldn't save it in its settings")); Some(1) }
        None => { eprintln!("{}", tr("Monolith's shell didn't answer")); Some(NO_ANSWER) }
    }
}

/// the running shell's answer (None: none runs, or it's from before it knew this)
fn ask(socket: &str, name: &str) -> Option<String> {
    let mut s = UnixStream::connect(socket).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    s.write_all(format!("{ASK}{}", serde_json::Value::from(name)).as_bytes()).ok()?;
    s.shutdown(std::net::Shutdown::Write).ok()?;
    let mut said = String::new();
    s.read_to_string(&mut said).ok()?;
    Some(said.trim().to_string()).filter(|t| !t.is_empty())
}

/// the file a message names: a whole path, or nothing
pub fn named(msg: &str) -> Option<PathBuf> {
    let p = PathBuf::from(serde_json::from_str::<String>(msg.strip_prefix(ASK)?.trim()).ok()?);
    p.is_absolute().then_some(p)
}

/// why a file can't be the wallpaper, in words; None when it can
fn refused(p: &Path) -> Option<String> {
    // (the settings are text: a name that isn't would be kept as another one, of a file that isn't there)
    let Some(name) = p.to_str() else { return Some(tr("Its name has letters that can't be read as text: rename it first").to_string()) };
    let Ok(m) = std::fs::metadata(p) else { return Some(tr("The file isn't there any more.").to_string()) };
    // (only a file: a pipe would be waited on for ever)
    if !m.is_file() || m.len() == 0 { return Some(tr("It isn't a picture or a video Monolith can show").to_string()); }
    let mut start = Vec::new();
    match std::fs::File::open(p) {
        Ok(f) => { let _ = f.take(128 << 10).read_to_end(&mut start); }
        Err(e) => return Some(trf("It can't be read: {}", &[&e])),
    }
    if crate::wall::is_video(name) { return None; }
    if crate::wall::picture_kind_any(&start).is_none() { return Some(tr("It isn't a picture or a video Monolith can show").to_string()); }
    if crate::wall::too_big(&start) { return Some(tr("The picture is too large to be a wallpaper").to_string()); }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monolith-wallset-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn any_name_arrives_whole() {
        for n in ["/a/my picture.jpg", "/a/it's \"here\".png", "/a/two\nlines.jpg", "/a/-rf.png", "/a/$(touch x);`id`.jpg", "/a/ends in a space ", "/a/ñandú 日本.webp"] {
            let msg = format!("{ASK}{}", serde_json::Value::from(n));
            assert_eq!(named(msg.trim()), Some(PathBuf::from(n)), "{n:?}");
        }
        assert_eq!(named("wallpaper set \"beside/me.jpg\""), None);
        assert_eq!(named("wallpaper set /not/json.jpg"), None);
        assert_eq!(named("wallpaper next"), None);
    }

    #[test]
    fn only_what_can_be_shown() {
        use std::os::unix::ffi::OsStrExt;
        let d = dir("kinds");
        let put = |n: &str, b: &[u8]| { let p = d.join(n); std::fs::write(&p, b).unwrap(); p };
        assert_eq!(refused(&put("a.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 0])), None);
        // (a picture under any name: it's shown by what it is)
        assert_eq!(refused(&put("no ending", b"GIF89a....")), None);
        assert_eq!(refused(&put("film.mp4", b"....ftypisom")), None);
        assert!(refused(&put("words.jpg", b"only words")).is_some());
        assert!(refused(&put("empty.mp4", b"")).is_some());
        assert!(refused(&d).is_some());
        assert!(refused(&d.join("gone.jpg")).is_some());
        // (a PNG that says it's 60000 x 60000: a few kilobytes, 14 GB read)
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        for _ in 0..2 { png.extend_from_slice(&60000u32.to_be_bytes()); }
        assert!(refused(&put("huge.png", &png)).is_some());
        let odd = d.join(std::ffi::OsStr::from_bytes(b"odd \xff.jpg"));
        if std::fs::write(&odd, [0xFF, 0xD8, 0xFF]).is_ok() { assert!(refused(&odd).unwrap().contains("rename")); }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_shell_that_says_nothing_is_no_answer() {
        let d = dir("ask");
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        assert_eq!(ask(&at("none"), "/p.jpg"), None);
        for (n, back, want) in [("old", "", None), ("new", "ok DP-1", Some("ok DP-1".to_string()))] {
            let l = std::os::unix::net::UnixListener::bind(at(n)).unwrap();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let mut b = String::new();
                s.read_to_string(&mut b).unwrap();
                s.write_all(back.as_bytes()).unwrap();
                b
            });
            assert_eq!(ask(&at(n), "/a \"b\".jpg"), want);
            assert_eq!(named(&t.join().unwrap()), Some(PathBuf::from("/a \"b\".jpg")));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
