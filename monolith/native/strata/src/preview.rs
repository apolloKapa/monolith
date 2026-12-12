//! A quick look (Space): what is selected, big, without opening it. Pictures, a video's frame,
//! a PDF's first page, a song's cover and its tags, text and code, what a folder holds. Read on
//! a thread; the window shows it when it is there.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::dir::Entry;
use crate::mime::Kind;
use crate::util;

/// the longest side a picture is shown at
const SIDE: u32 = 1600;
/// how much text is shown
const TEXT: usize = 96 * 1024;

/// what was read, before the window makes pictures of it
pub enum Raw {
    Picture { w: u32, h: u32, rgba: Vec<u8>, facts: Vec<(String, String)> },
    Text { text: String, cut: bool },
    Folder { names: Vec<(String, bool)>, total: usize },
    Sound { cover: Option<(u32, u32, Vec<u8>)>, facts: Vec<(String, String)> },
    Nothing(String),
}

pub enum Shown {
    Loading,
    Picture { tex: TextureHandle, facts: Vec<(String, String)> },
    Text { text: String, cut: bool },
    Folder { names: Vec<(String, bool)>, total: usize },
    Sound { cover: Option<TextureHandle>, facts: Vec<(String, String)> },
    Nothing(String),
}

pub struct Preview {
    pub entry: Entry,
    /// when it opened (it grows in) and when it last changed to another thing (that fades in)
    pub opened: f64,
    pub changed: f64,
    pub shown: Shown,
    rx: Option<Receiver<Raw>>,
}

fn rgba(img: image::DynamicImage) -> (u32, u32, Vec<u8>) {
    let img = if img.width() > SIDE || img.height() > SIDE { img.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { img };
    let r = img.to_rgba8();
    (r.width(), r.height(), r.into_raw())
}

/// a tool's output as text, if it worked
fn out(cmd: &mut std::process::Command) -> Option<String> {
    let o = cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// a sound's or a video's facts, from ffprobe: how long, its size, its tags
fn probe(path: &Path) -> (Vec<(String, String)>, bool) {
    let mut facts = Vec::new();
    let mut has_picture = false;
    if !util::has("ffprobe") {
        return (facts, false);
    }
    let Some(j) = out(std::process::Command::new("ffprobe").args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", "-protocol_whitelist", "file"]).arg(path)).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return (facts, false);
    };
    let tags = &j["format"]["tags"];
    let tag = |k: &str| -> Option<String> {
        tags.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str()).map(String::from).filter(|s| !s.trim().is_empty())
    };
    for (k, said) in [("title", "Title"), ("artist", "Artist"), ("album", "Album"), ("date", "Year"), ("genre", "Genre")] {
        if let Some(v) = tag(k) {
            facts.push((said.to_string(), v));
        }
    }
    if let Some(secs) = j["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()) {
        let s = secs.round() as u64;
        facts.push(("Length".into(), if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }));
    }
    for st in j["streams"].as_array().into_iter().flatten() {
        match st["codec_type"].as_str() {
            Some("video") if st["disposition"]["attached_pic"].as_i64() == Some(1) => has_picture = true,
            Some("video") => {
                if let (Some(w), Some(h)) = (st["width"].as_u64(), st["height"].as_u64()) {
                    facts.push(("Size".into(), format!("{w} × {h}")));
                }
            }
            Some("audio") => {
                if let Some(r) = st["sample_rate"].as_str().and_then(|r| r.parse::<f64>().ok()) {
                    let ch = st["channels"].as_u64().unwrap_or(2);
                    facts.push(("Sound".into(), format!("{} kHz, {}", r / 1000.0, if ch == 1 { "mono".to_string() } else if ch == 2 { "stereo".to_string() } else { format!("{ch} channels") })));
                }
            }
            _ => {}
        }
    }
    if let Some(b) = j["format"]["bit_rate"].as_str().and_then(|b| b.parse::<u64>().ok()) {
        facts.push(("Bit rate".into(), format!("{} kb/s", b / 1000)));
    }
    (facts, has_picture)
}

fn tmp_png(path: &Path) -> PathBuf {
    let d = util::cache_dir().join("strata/thumbs");
    let _ = std::fs::create_dir_all(&d);
    d.join(format!(".look-{}-{:016x}.png", std::process::id(), util::fnv(&path.to_string_lossy())))
}

/// is this text: no zero bytes, and it reads as UTF-8 (a character cut at the end is let be)
fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_string()),
        Err(e) if e.valid_up_to() + 4 >= bytes.len() => Some(String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()),
        Err(_) => None,
    }
}

pub fn read(e: &Entry) -> Raw {
    let path = &e.path;
    if e.is_dir {
        let mut names: Vec<(String, bool)> = std::fs::read_dir(path).map(|rd| rd.flatten().map(|x| (x.file_name().to_string_lossy().into_owned(), x.file_type().is_ok_and(|t| t.is_dir()))).filter(|(n, _)| !n.starts_with('.')).collect()).unwrap_or_default();
        let total = names.len();
        names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| util::natural_cmp(&a.0, &b.0)));
        names.truncate(200);
        return Raw::Folder { names, total };
    }
    let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    match e.kind {
        Kind::Image if ext == "svg" => {
            use resvg::tiny_skia::{Pixmap, Transform};
            let Some(tree) = std::fs::read(path).ok().filter(|b| b.len() <= 16 << 20).and_then(|b| resvg::usvg::Tree::from_data(&b, &resvg::usvg::Options::default()).ok()) else {
                return Raw::Nothing("This picture can't be read".into());
            };
            let size = tree.size();
            let k = 1200.0 / size.width().max(size.height());
            let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
            let Some(mut pm) = Pixmap::new(w, h) else { return Raw::Nothing("Too big to show".into()) };
            resvg::render(&tree, Transform::from_scale(k, k), &mut pm.as_mut());
            let mut data = pm.take();
            for q in data.chunks_exact_mut(4) {
                let a = q[3] as u32;
                if a > 0 && a < 255 {
                    for c in &mut q[..3] {
                        *c = (*c as u32 * 255 / a).min(255) as u8;
                    }
                }
            }
            Raw::Picture { w, h, rgba: data, facts: vec![("Size".into(), format!("{} × {}", size.width().round(), size.height().round()))] }
        }
        Kind::Image => {
            if e.size > 200 << 20 {
                return Raw::Nothing("Too big to show here: Enter opens it".into());
            }
            match std::fs::read(path).ok().and_then(|b| crate::thumbs::decode(&b)) {
                Some(img) => {
                    let facts = vec![("Size".into(), format!("{} × {}", img.width(), img.height()))];
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, facts }
                }
                None => Raw::Nothing("This picture can't be read".into()),
            }
        }
        Kind::Video => {
            let (facts, _) = probe(path);
            if !util::has("ffmpeg") || !crate::thumbs::is_video(path) {
                return Raw::Sound { cover: None, facts };
            }
            let tmp = tmp_png(path);
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-frames:v", "1", "-vf", "thumbnail=60,scale='min(1600,iw)':-2"]).arg(&tmp);
            match crate::thumbs::tool_frame(&mut c, &tmp) {
                Some(img) => {
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, facts }
                }
                None => Raw::Sound { cover: None, facts },
            }
        }
        Kind::Audio => {
            let (facts, has_picture) = probe(path);
            let cover = has_picture.then(|| {
                let tmp = tmp_png(path);
                let mut c = std::process::Command::new("ffmpeg");
                c.args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-an", "-frames:v", "1"]).arg(&tmp);
                crate::thumbs::tool_frame(&mut c, &tmp).map(rgba)
            });
            Raw::Sound { cover: cover.flatten(), facts }
        }
        Kind::Pdf if util::has("pdftoppm") => {
            let tmp = tmp_png(path);
            let mut c = std::process::Command::new("pdftoppm");
            c.args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to", "1400"]).arg(path).arg(tmp.with_extension(""));
            let pages = out(std::process::Command::new("pdfinfo").arg(path)).and_then(|t| t.lines().find_map(|l| l.strip_prefix("Pages:").map(|p| p.trim().to_string())));
            match crate::thumbs::tool_frame(&mut c, &tmp) {
                Some(img) => {
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, facts: pages.map(|p| vec![("Pages".to_string(), if p == "1" { "1 page".to_string() } else { format!("{p} pages") })]).unwrap_or_default() }
                }
                None => Raw::Nothing("This PDF can't be read".into()),
            }
        }
        _ => {
            // (text, code, settings files: anything that reads as text)
            use std::io::Read;
            let mut buf = Vec::new();
            let read = std::fs::File::open(path).and_then(|f| f.take(TEXT as u64 + 1).read_to_end(&mut buf));
            if read.is_err() {
                return Raw::Nothing("This can't be read".into());
            }
            let cut = buf.len() > TEXT;
            buf.truncate(TEXT);
            match text_of(&buf) {
                Some(text) if !text.is_empty() || e.size == 0 => Raw::Text { text, cut },
                _ => Raw::Nothing(String::new()),
            }
        }
    }
}

impl Preview {
    pub fn new(entry: Entry, now: f64, ctx: &egui::Context) -> Preview {
        let mut p = Preview { entry: entry.clone(), opened: now, changed: now, shown: Shown::Loading, rx: None };
        p.load(entry, now, ctx);
        p
    }

    /// another thing in its place (the arrows)
    pub fn load(&mut self, entry: Entry, now: f64, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (e2, ctx2) = (entry.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| read(&e2)).unwrap_or(Raw::Nothing(String::new()));
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
        self.entry = entry;
        self.changed = now;
        self.shown = Shown::Loading;
        self.rx = Some(rx);
    }

    /// what was read, made into pictures
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let Ok(raw) = rx.try_recv() else { return };
        self.rx = None;
        let tex = |w: u32, h: u32, data: &[u8]| ctx.load_texture("look", ColorImage::from_rgba_unmultiplied([w as usize, h as usize], data), TextureOptions::LINEAR);
        self.shown = match raw {
            Raw::Picture { w, h, rgba, facts } => Shown::Picture { tex: tex(w, h, &rgba), facts },
            Raw::Text { text, cut } => Shown::Text { text, cut },
            Raw::Folder { names, total } => Shown::Folder { names, total },
            Raw::Sound { cover, facts } => Shown::Sound { cover: cover.map(|(w, h, d)| tex(w, h, &d)), facts },
            Raw::Nothing(why) => Shown::Nothing(why),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_the_rest() {
        assert_eq!(text_of(b"fn main() {}\n").as_deref(), Some("fn main() {}\n"));
        assert!(text_of(b"\x89PNG\r\n\x1a\n\0\0").is_none());
        // (a letter cut in two where the reading stopped)
        assert_eq!(text_of("héllo é".as_bytes().split_last().unwrap().1).as_deref(), Some("héllo "));
        let d = std::env::temp_dir().join(format!("strata-look-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("notes.md"), "# Hi\n").unwrap();
        std::fs::write(d.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        let e = |n: &str| crate::dir::entry_of(&d.join(n)).unwrap();
        assert!(matches!(read(&e("notes.md")), Raw::Text { .. }));
        assert!(matches!(read(&e("blob.bin")), Raw::Nothing(_)));
        match read(&crate::dir::entry_of(&d).unwrap()) {
            Raw::Folder { names, total } => {
                assert_eq!(total, 3);
                assert_eq!(names[0], ("sub".to_string(), true));
            }
            _ => panic!("a folder"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
