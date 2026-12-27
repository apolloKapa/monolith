//! The files you copied or cut. Kept here, and offered to the rest of the desktop as a list of
//! file addresses (text/uri-list, through wl-copy or xclip when there is one), so files copied
//! here paste in another file manager and theirs paste here.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::util;
use crate::i18n::{tr, trf};

#[derive(Default)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// the list as it was offered to the desktop: the same list read back is ours
    offered: String,
    /// the desktop didn't take it, and has this list still: while it does, what's here is what was
    /// copied last
    refused: Option<String>,
}

/// what the desktop's clipboard says when it's asked for something
#[derive(Debug, PartialEq)]
enum Said<T> {
    This(T),
    /// it answered: nothing of the kind
    Nothing,
    /// no way to ask it here
    Nobody,
    /// no answer in time: it isn't known
    Silent,
}

/// what a paste brings
#[derive(Default, Debug, PartialEq)]
pub struct Pasted {
    pub paths: Vec<PathBuf>,
    /// cut, not copied: they move
    pub cut: bool,
    /// addresses on the clipboard that aren't files on this computer
    pub left: Vec<String>,
}

/// put there by another file manager: Strata offers the list alone, these add a kind of their own
/// that says whether it was cut
fn another_app_s(types: &[String]) -> bool {
    types.iter().any(|t| t.starts_with("x-special/") || t.starts_with("application/x-kde"))
}

/// an address as it is said: without a name and password in it, and not longer than a line
pub fn address_shown(a: &str) -> String {
    let a = match a.split_once("://") {
        Some((kind, rest)) => {
            let host = rest.split('/').next().unwrap_or("");
            format!("{kind}://{}", host.rfind('@').map_or(rest, |i| &rest[i + 1..]))
        }
        None => a.to_string(),
    };
    if a.chars().count() > 70 { format!("{}…", a.chars().take(69).collect::<String>()) } else { a }
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// tests and the offscreen screenshots never touch the real clipboard
fn live() -> bool {
    !cfg!(test) && std::env::var_os("STRATA_NO_CLIPBOARD").is_none()
}

/// a clipboard tool's output, given a second and a half at most: an app holding the clipboard
/// that doesn't answer froze the window, for as long as it didn't (#715)
fn output_within(c: &mut Command) -> Option<std::process::Output> {
    util::output_within(c.stderr(Stdio::null()), std::time::Duration::from_millis(1500))
}

fn read(mime: &str) -> Said<String> {
    if !live() {
        return Said::Nobody;
    }
    let o = if wayland() && util::has("wl-paste") {
        output_within(Command::new("wl-paste").args(["--no-newline", "--type", mime]))
    } else if util::has("xclip") {
        output_within(Command::new("xclip").args(["-selection", "clipboard", "-t", mime, "-o"]))
    } else {
        return Said::Nobody;
    };
    let Some(o) = o else { return Said::Silent };
    if o.status.success() && !o.stdout.is_empty() { Said::This(String::from_utf8_lossy(&o.stdout).into_owned()) } else { Said::Nothing }
}

/// a picture on the clipboard (a screenshot, an image copied in a browser), as its file's bytes:
/// only when no files are on it (files copied win). PNG is asked for first, the picture types
/// the clipboard offers after.
/// the kinds of thing the desktop's clipboard holds now
fn types() -> Said<Vec<String>> {
    if !live() {
        return Said::Nobody;
    }
    let o = if wayland() && util::has("wl-paste") {
        output_within(Command::new("wl-paste").arg("--list-types"))
    } else if util::has("xclip") {
        output_within(Command::new("xclip").args(["-selection", "clipboard", "-t", "TARGETS", "-o"]))
    } else {
        return Said::Nobody;
    };
    let Some(o) = o else { return Said::Silent };
    let l: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).filter(|l| !l.is_empty()).collect();
    if l.is_empty() { Said::Nothing } else { Said::This(l) }
}

/// what `list_now` gives when no files are on the clipboard: this, then the words on it
const WORDS: char = '\0';

/// the list of files on the desktop's clipboard (none on it: its words), to know later whether it's still
/// what's there. None: it didn't answer
pub fn list_now() -> Option<String> {
    match read("text/uri-list") {
        Said::This(l) => Some(l),
        // (no files on it: the words that are, or a paste later couldn't tell them from ones copied since)
        Said::Nothing => Some(format!("{WORDS}{}", text().unwrap_or_default())),
        Said::Nobody | Said::Silent => None,
    }
}

pub fn image() -> Option<Vec<u8>> {
    if !live() {
        return TEST_IMAGE.lock().ok()?.clone();
    }
    let Said::This(types) = types() else { return None };
    if types.iter().any(|t| t == "text/uri-list") {
        return None;
    }
    let pick = ["image/png", "image/webp", "image/jpeg", "image/bmp", "image/gif"].into_iter().find(|m| types.iter().any(|t| t == m))?;
    let o = if wayland() && util::has("wl-paste") {
        output_within(Command::new("wl-paste").args(["--type", pick]))?
    } else {
        output_within(Command::new("xclip").args(["-selection", "clipboard", "-t", pick, "-o"]))?
    };
    (o.status.success() && !o.stdout.is_empty()).then_some(o.stdout)
}

/// a pasted picture written as a new file: PNG or (lossless) WebP, see-through parts kept. Never
/// over a file that is there: one that turned up since the name was picked stops it.
pub fn write_picture(img: &image::RgbaImage, to: &std::path::Path, webp: bool) -> Result<(), String> {
    let mut data = std::io::Cursor::new(Vec::new());
    let r = if webp {
        img.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut data))
    } else {
        img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut data))
    };
    r.map_err(|e| trf("Couldn't make the picture: {}", &[&e]))?;
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists { trf("“{}” is there already: nothing was written over", &[&name]) } else { trf("Couldn't save “{}”: {}", &[&name, &e]) }
    })?;
    if let Err(e) = f.write_all(data.get_ref()).and_then(|_| f.sync_all()) {
        // (half written: not left behind)
        drop(f);
        let _ = std::fs::remove_file(to);
        return Err(trf("Couldn't save “{}”: {}", &[&name, &e]));
    }
    Ok(())
}

/// the picture tests put on the clipboard
static TEST_IMAGE: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub fn set_test_image(bytes: Option<Vec<u8>>) {
    *TEST_IMAGE.lock().unwrap() = bytes;
}

/// what tests copied as text (they never touch the real clipboard)
static TEST_TEXT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// the text tests put on the clipboard last
#[cfg(test)]
pub fn test_text() -> Option<String> {
    TEST_TEXT.lock().unwrap().clone()
}

/// text put on the clipboard. Ok only once wl-copy or xclip said it is there: Err(None) when
/// neither is here (the window's own clipboard is left to try), Err(Some(why)) when one failed
pub fn put_text(text: &str) -> Result<(), Option<String>> {
    put("text/plain;charset=utf-8", text)
}

/// …as `mime` (text/uri-list for files copied), the same way
pub fn put(mime: &str, text: &str) -> Result<(), Option<String>> {
    if !live() {
        if mime.starts_with("text/plain") {
            *TEST_TEXT.lock().unwrap() = Some(text.to_string());
        }
        return Ok(());
    }
    let (tool, mut c) = if wayland() && util::has("wl-copy") {
        let mut c = Command::new("wl-copy");
        c.args(["--type", mime]);
        ("wl-copy", c)
    } else if util::has("xclip") {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", mime, "-i"]);
        ("xclip", c)
    } else {
        return Err(None);
    };
    // (both go on in the background to hand the text out: their own exit says it was taken. Their
    // output isn't read: the one left in the background holds it open until the clipboard changes)
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| Some(trf("{} didn't start: {}", &[&tool, &e])))?;
    if let Some(mut i) = child.stdin.take() {
        if let Err(e) = i.write_all(text.as_bytes()) {
            // (not left as a dead one in the list of programs)
            drop(i);
            let _ = child.kill();
            let _ = child.wait();
            return Err(Some(format!("{tool}: {e}")));
        }
    }
    // (it answers at once. One that never does isn't waited for for ever: the window waits here)
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => return Err(Some(trf("{} couldn't reach the clipboard", &[&tool]))),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(5)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Some(trf("{} didn't answer", &[&tool])));
            }
            Err(e) => return Err(Some(format!("{tool}: {e}"))),
        }
    }
}

/// the text on the clipboard (for pasting into a name or the path bar)
pub fn text() -> Option<String> {
    // (the one kind it has asked for, not three tried one after the other)
    let Said::This(has) = types() else { return None };
    let said = |k: &str| if let Said::This(t) = read(k) { Some(t) } else { None };
    if let Some(kind) = text_kind(&has) {
        return said(kind).map(|t| typed(&t));
    }
    // (files copied, with no text beside: Strata's own are (#1263))
    has.iter().any(|t| t == "text/uri-list").then(|| said("text/uri-list")).flatten().and_then(|t| first_path(&t))
}

fn text_kind(has: &[String]) -> Option<&'static str> {
    ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"].into_iter().find(|k| has.iter().any(|t| t == k))
}

/// files that were copied come as addresses: typed into a field they are plain paths
fn typed(t: &str) -> String {
    t.lines().map(|l| util::path_of_uri(l.trim()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n")
}

/// the first file of a list of addresses, as its path
fn first_path(list: &str) -> Option<String> {
    list.lines().map(str::trim).filter(|l| !l.starts_with('#')).find_map(util::path_of_uri).map(|p| p.to_string_lossy().into_owned())
}

impl Clip {
    /// kept here; what to offer the desktop is given back (offered on a thread with put, so a
    /// failure is said rather than "Copied" (#114))
    pub fn set(&mut self, paths: Vec<PathBuf>, cut: bool) -> String {
        self.offered = paths.iter().map(|p| util::uri_of(p)).collect::<Vec<_>>().join("\r\n");
        self.paths = paths;
        self.cut = cut;
        self.refused = None;
        say_cut(if cut { &self.offered } else { "" });
        self.offered.clone()
    }

    /// the desktop didn't take what was copied here last, and has `there` on it: a paste here brings
    /// ours all the same, until something else is copied (it brought what was on it before (#1262))
    pub fn not_taken(&mut self, there: String) {
        self.refused = Some(there);
    }

    /// what a paste would bring. Files copied in another app since ours win. Err: the clipboard didn't
    /// answer, so what's on it isn't known. (What was cut here before moved then, though something
    /// else had been copied since (#1261))
    pub fn get(&self) -> Result<Pasted, String> {
        let list = read("text/uri-list");
        if let (Some(was), Said::Nothing) = (&self.refused, &list) {
            if let Some(p) = self.since(was, || text().unwrap_or_default()) {
                return Ok(p);
            }
        }
        self.got(list, types, |l| cut_elsewhere(l))
    }

    /// the desktop didn't take ours and had words on it then, no files: ours while they're the same ones,
    /// nothing once others were copied (an old Cut moved its files on the next paste)
    fn since(&self, was: &str, now: impl FnOnce() -> String) -> Option<Pasted> {
        let was = was.strip_prefix(WORDS)?;
        Some(if was == now() { Pasted { paths: self.paths.clone(), cut: self.cut, left: Vec::new() } } else { Pasted::default() })
    }

    fn got(&self, list: Said<String>, types: impl FnOnce() -> Said<Vec<String>>, noted: impl Fn(&str) -> bool) -> Result<Pasted, String> {
        let silent = || Err(tr("The clipboard didn't answer. Try again in a moment").to_string());
        let ours = |cut| Ok(Pasted { paths: self.paths.clone(), cut, left: Vec::new() });
        if let (Some(there), Said::This(_) | Said::Nothing) = (&self.refused, &list) {
            if there.trim() == if let Said::This(l) = &list { l.trim() } else { "" } {
                return ours(self.cut);
            }
        }
        match list {
            Said::Silent => silent(),
            // (what a window cut last is in the note, whichever window it was: the same file copied
            // since, in another window or app, is copied, though its address reads the same (#1232))
            Said::This(list) => {
                let cut = noted(&list);
                match if cut { types() } else { Said::Nothing } {
                    Said::Silent => silent(),
                    Said::This(t) if another_app_s(&t) => Ok(self.pasted(&list, false)),
                    _ => Ok(self.pasted(&list, cut)),
                }
            }
            Said::Nothing if !self.offered.is_empty() => match types() {
                Said::Silent => silent(),
                // (something else copied since (text, a picture): ours isn't what is copied any more,
                // and an old Cut doesn't move files on the next paste (#96))
                Said::This(_) => Ok(Pasted::default()),
                // (nothing on it at all: ours, cut only while the note says so too)
                _ => ours(self.cut && noted(&self.offered)),
            },
            Said::Nothing | Said::Nobody => ours(self.cut),
        }
    }

    /// the list of addresses on the clipboard as files here; `cut`: a Strata window cut them
    fn pasted(&self, list: &str, cut: bool) -> Pasted {
        if !self.offered.is_empty() && list.trim() == self.offered.trim() {
            return Pasted { paths: self.paths.clone(), cut, left: Vec::new() };
        }
        let mut p = Pasted { cut, ..Default::default() };
        for l in list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            match util::path_of_uri(l) {
                Some(f) => p.paths.push(f),
                // (an address that is no file here (smb://…): said. What was copied here before it
                // was pasted instead, and moved when it had been cut (#1233))
                None => p.left.push(l.to_string()),
            }
        }
        p.cut &= !p.paths.is_empty();
        p
    }

    /// what was cut here has moved: gone from this window alone. (The note for the others is
    /// moved_away's: it can be of something cut since in another one (#1250))
    pub fn done(&mut self) {
        *self = Clip::default();
    }
}

/// the list a Strata window cut last, for its other windows: the desktop's clipboard says only
/// which files, not that they were cut
fn cut_note() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| util::cache_dir().join("strata")).join("strata-cut")
}

fn say_cut(list: &str) {
    if !live() {
        return;
    }
    let f = cut_note();
    if list.is_empty() {
        let _ = std::fs::remove_file(&f);
    } else {
        let tmp = f.with_extension(format!("{}", std::process::id()));
        if std::fs::write(&tmp, list).and_then(|_| std::fs::rename(&tmp, &f)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// files moved: when they were what a window cut, not cut any more for the others either
pub fn moved_away(sources: &[PathBuf]) {
    let list = sources.iter().map(|p| util::uri_of(p)).collect::<Vec<_>>().join("\r\n");
    if cut_elsewhere(&list) {
        say_cut("");
    }
}

/// the list on the clipboard is the very one another Strata window cut
fn cut_elsewhere(list: &str) -> bool {
    std::fs::read_to_string(cut_note()).is_ok_and(|t| !t.trim().is_empty() && t.trim() == list.trim())
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    /// a paste moves only what was cut last, and never brings what was copied before (#1232, #1233)
    #[test]
    fn a_paste_is_what_is_on_the_clipboard_now() {
        let mut c = Clip::default();
        let list = c.set(vec![PathBuf::from("/a/film.mkv")], true);
        assert_eq!(c.pasted(&list, true), Pasted { paths: vec!["/a/film.mkv".into()], cut: true, left: vec![] });
        // (the same file copied in another window since: the note is gone, our own word isn't asked)
        assert!(c.cut);
        assert!(!c.pasted(&list, false).cut);
        // (addresses that are no files here: nothing pasted, least of all what was cut before)
        let p = c.pasted("smb://nas/films/other.mkv\r\n", true);
        assert_eq!(p, Pasted { paths: vec![], cut: false, left: vec!["smb://nas/films/other.mkv".into()] });
        // (some of both)
        let p = c.pasted("# a note\nfile:///b/x%20y.txt\r\nsftp://pc/z", false);
        assert_eq!(p, Pasted { paths: vec!["/b/x y.txt".into()], cut: false, left: vec!["sftp://pc/z".into()] });
        assert_eq!(address_shown("smb://me:secret@nas/films/a@b.mkv"), "smb://nas/films/a@b.mkv");
        assert_eq!(address_shown("https://x.org/a"), "https://x.org/a");
        let t = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(another_app_s(&t(&["text/uri-list", "x-special/gnome-copied-files"])));
        assert!(another_app_s(&t(&["text/uri-list", "application/x-kde-cutselection"])));
        assert!(!another_app_s(&t(&["text/uri-list", "text/plain", "UTF8_STRING"])));
    }

    /// what's on the clipboard isn't known, or it never took ours (#1261, #1262)
    #[test]
    fn nothing_moves_on_a_guess() {
        let list = |s: &str| Said::This(s.to_string());
        let kinds = |l: &[&str]| Said::This(l.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        let mut c = Clip::default();
        let a = c.set(vec!["/a/film.mkv".into()], true);
        assert!(c.got(Said::Silent, || Said::Silent, |_| true).is_err());
        assert!(c.got(Said::Nothing, || Said::Silent, |_| true).is_err());
        assert!(c.got(list(&a), || Said::Silent, |_| true).is_err(), "it could be another app's by now");
        assert!(c.got(list(&a), || kinds(&["text/uri-list"]), |_| true).unwrap().cut);
        assert!(!c.got(list(&a), || kinds(&["text/uri-list", "x-special/gnome-copied-files"]), |_| true).unwrap().cut);
        assert_eq!(c.got(Said::Nothing, || kinds(&["text/plain"]), |_| true).unwrap(), Pasted::default());
        assert!(!c.got(Said::Nothing, || Said::Nothing, |_| false).unwrap().cut);
        assert!(c.got(Said::Nobody, || Said::Nobody, |_| false).unwrap().cut);
        // (B copied here, and the desktop still has A)
        c.set(vec!["/b/two.txt".into()], false);
        c.not_taken(a.clone());
        assert_eq!(c.got(list(&a), || Said::Nothing, |_| true).unwrap(), Pasted { paths: vec!["/b/two.txt".into()], cut: false, left: vec![] });
        assert_eq!(c.got(list("file:///c"), || Said::Nothing, |_| false).unwrap().paths, [PathBuf::from("/c")]);
        assert!(c.got(Said::Silent, || Said::Nothing, |_| false).is_err());
        // (words on it when ours wasn't taken: ours until other words are copied)
        c.set(vec!["/b/two.txt".into()], true);
        assert!(c.since("\0old words", || "old words".into()).unwrap().cut);
        assert_eq!(c.since("\0old words", || "a new line".into()).unwrap(), Pasted::default());
        assert_eq!(c.since(&a, String::new), None);
        c.set(vec!["/d".into()], false);
        assert_eq!(c.got(list("file:///c"), || Said::Nothing, |_| false).unwrap().paths, [PathBuf::from("/c")]);
    }

    /// a folder copied in Strata, pasted where a path is typed (#1263)
    #[test]
    fn a_copied_folder_is_pasted_as_its_path() {
        let mut c = Clip::default();
        let l = c.set(vec!["/a/My folder/ñ".into(), "/b".into()], false);
        assert_eq!(first_path(&format!("# x\r\n{l}")).unwrap(), "/a/My folder/ñ");
        assert_eq!(first_path("https://x.org/a"), None);
        assert_eq!(text_kind(&["text/uri-list".into()]), None);
        assert_eq!(typed("file:///a%20b\nplain"), "/a b\nplain");
    }

    /// a clipboard tool that doesn't answer is given up on, not waited for (#715)
    #[test]
    fn a_stuck_clipboard_is_not_waited_for() {
        let t = std::time::Instant::now();
        assert!(output_within(Command::new("sleep").arg("20")).is_none());
        assert!(t.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!(output_within(Command::new("echo").arg("hi")).unwrap().stdout, b"hi\n");
    }

    #[test]
    fn a_pasted_picture_keeps_its_see_through_parts_and_never_writes_over() {
        let d = std::env::temp_dir().join(format!("strata-paste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut img = image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255]));
        img.put_pixel(1, 1, image::Rgba([0, 0, 0, 0]));
        img.put_pixel(2, 1, image::Rgba([10, 200, 10, 128]));
        for (name, webp) in [("a.png", false), ("a.webp", true)] {
            let to = d.join(name);
            write_picture(&img, &to, webp).unwrap();
            let back = image::open(&to).unwrap().to_rgba8();
            assert_eq!(back, img, "{name}: every pixel, see-through ones too");
            let before = std::fs::read(&to).unwrap();
            let other = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
            let e = write_picture(&other, &to, webp).unwrap_err();
            assert!(e.contains("there already"), "{e}");
            assert_eq!(std::fs::read(&to).unwrap(), before, "not written over");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
