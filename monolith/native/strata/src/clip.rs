//! The files you copied or cut. Kept here, and offered to the rest of the desktop as a list of
//! file addresses (text/uri-list, through wl-copy or xclip when there is one), so files copied
//! here paste in another file manager and theirs paste here.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::util;
use crate::i18n::trf;

#[derive(Default)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// the list as it was offered to the desktop: the same list read back is ours
    offered: String,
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

fn read(mime: &str) -> Option<String> {
    if !live() {
        return None;
    }
    let o = if wayland() && util::has("wl-paste") {
        output_within(Command::new("wl-paste").args(["--no-newline", "--type", mime]))?
    } else if util::has("xclip") {
        output_within(Command::new("xclip").args(["-selection", "clipboard", "-t", mime, "-o"]))?
    } else {
        return None;
    };
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned()).filter(|s| !s.is_empty())
}

/// a picture on the clipboard (a screenshot, an image copied in a browser), as its file's bytes:
/// only when no files are on it (files copied win). PNG is asked for first, the picture types
/// the clipboard offers after.
/// the kinds of thing the desktop's clipboard holds now (None: it can't be asked here)
fn types() -> Option<Vec<String>> {
    if !live() {
        return None;
    }
    let o = if wayland() && util::has("wl-paste") {
        output_within(Command::new("wl-paste").arg("--list-types"))?
    } else if util::has("xclip") {
        output_within(Command::new("xclip").args(["-selection", "clipboard", "-t", "TARGETS", "-o"]))?
    } else {
        return None;
    };
    Some(String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).filter(|l| !l.is_empty()).collect())
}

pub fn image() -> Option<Vec<u8>> {
    if !live() {
        return TEST_IMAGE.lock().ok()?.clone();
    }
    let types = types()?;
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
    let has = types().unwrap_or_default();
    let kind = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"].into_iter().find(|k| has.iter().any(|t| t == k))?;
    let t = read(kind)?;
    // (files that were copied come as addresses: typed into a field they are plain paths)
    Some(t.lines().map(|l| util::path_of_uri(l.trim()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n"))
}

impl Clip {
    /// kept here; what to offer the desktop is given back (offered on a thread with put, so a
    /// failure is said rather than "Copied" (#114))
    pub fn set(&mut self, paths: Vec<PathBuf>, cut: bool) -> String {
        self.offered = paths.iter().map(|p| util::uri_of(p)).collect::<Vec<_>>().join("\r\n");
        self.paths = paths;
        self.cut = cut;
        say_cut(if cut { &self.offered } else { "" });
        self.offered.clone()
    }

    /// what a paste would bring: (the files, whether they were cut). Files copied in another
    /// app since ours win.
    pub fn get(&self) -> (Vec<PathBuf>, bool) {
        if let Some(list) = read("text/uri-list") {
            let same = list.trim() == self.offered.trim();
            if !same {
                let v: Vec<PathBuf> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(util::path_of_uri).collect();
                if !v.is_empty() {
                    // (cut in another Strata window: moved here too, not copied (#714))
                    return (v, cut_elsewhere(&list));
                }
            }
        } else if !self.offered.is_empty() && types().is_some_and(|t| !t.is_empty()) {
            // (something else copied since (text, a picture): ours isn't what is copied any more,
            // and an old Cut doesn't move files on the next paste (#96))
            return (Vec::new(), false);
        }
        (self.paths.clone(), self.cut)
    }

    pub fn clear(&mut self) {
        if self.cut {
            say_cut("");
        }
        self.paths.clear();
        self.cut = false;
        self.offered.clear();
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
