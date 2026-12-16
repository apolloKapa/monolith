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
/// …a photo's, so it can be seen at its own pixels (the largest picture every graphics card takes)
const BIG: u32 = 8192;
/// how much text is shown
const TEXT: usize = 96 * 1024;

/// what was read, before the window makes pictures of it
pub enum Raw {
    /// `natural`: its own size in pixels (the picture may be made smaller to be shown)
    Picture { w: u32, h: u32, rgba: Vec<u8>, facts: Vec<(String, String)>, natural: (u32, u32) },
    Text { text: String, cut: bool },
    Folder { names: Vec<(String, bool)>, total: usize },
    Sound { cover: Option<(u32, u32, Vec<u8>)>, facts: Vec<(String, String)> },
    Nothing(String),
}

pub enum Shown {
    Loading,
    Picture { tex: TextureHandle, facts: Vec<(String, String)>, natural: egui::Vec2 },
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
    /// the newest thing asked for (each worker reads on only while it is still the newest), and
    /// one read at a time: arrows held through big photos or videos started a read each, all
    /// running on to the end (#266)
    newest: std::sync::Arc<std::sync::atomic::AtomicU64>,
    one: std::sync::Arc<std::sync::Mutex<()>>,
    /// how big a picture is shown: None fits it in, else so many screen points a pixel of it
    /// (1: its own pixels); and how far it is moved from the middle (dragged)
    pub zoom: Option<f32>,
    pub pan: egui::Vec2,
    /// the scale that fits it in, as last drawn (the keys zoom from there)
    pub fit: f32,
    /// opened on more than one thing: the arrows go through those only
    pub within: Vec<PathBuf>,
    /// the checks shown behind see-through pictures
    pub checker: Option<TextureHandle>,
    /// hidden files are shown (a folder's count has them then (#265))
    pub hidden: bool,
}

fn rgba(img: image::DynamicImage) -> (u32, u32, Vec<u8>) {
    rgba_at(img, SIDE)
}

fn rgba_at(img: image::DynamicImage, side: u32) -> (u32, u32, Vec<u8>) {
    let img = if img.width() > side || img.height() > side { img.resize(side, side, image::imageops::FilterType::Triangle) } else { img };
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
    // (one of its own for each look: going back to the same file while the last look at it is
    // still being made, one took the other's picture away (#267))
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let d = util::cache_dir().join("strata/thumbs");
    let _ = std::fs::create_dir_all(&d);
    d.join(format!(".look-{}-{:016x}-{}.png", std::process::id(), util::fnv(&path.to_string_lossy()), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

/// is this text: no zero bytes, and it reads as UTF-8. A character cut in two where the preview
/// was `cut` off is let be; anywhere else (a file in another encoding), it isn't UTF-8 text: its
/// last few letters were dropped without a word (#738)
fn text_of(bytes: &[u8], cut: bool) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_string()),
        Err(e) if cut && e.error_len().is_none() => Some(String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()),
        Err(_) => None,
    }
}

/// a frame a tool writes, the tool stopped as soon as `live` says it is no longer wanted
fn frame_while(cmd: &mut std::process::Command, out: &Path, live: &dyn Fn() -> bool) -> Option<image::DynamicImage> {
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if live() => std::thread::sleep(std::time::Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let img = if ok { std::fs::read(out).ok().and_then(|b| crate::thumbs::decode(&b)) } else { None };
    let _ = std::fs::remove_file(out);
    img
}

pub fn read(e: &Entry, hidden: bool, live: &dyn Fn() -> bool) -> Raw {
    let path = &e.path;
    if e.is_dir {
        // (one that can't be read says so, not "Empty" (#264); hidden ones counted when they are
        // shown (#265))
        let rd = match std::fs::read_dir(path) {
            Ok(rd) => rd,
            Err(err) => return Raw::Nothing(if err.kind() == std::io::ErrorKind::PermissionDenied { "This folder can't be opened: you aren't allowed in".into() } else { format!("This folder can't be read ({err})") }),
        };
        let mut names: Vec<(String, bool)> = rd.flatten().map(|x| (x.file_name().to_string_lossy().into_owned(), x.file_type().is_ok_and(|t| t.is_dir()))).filter(|(n, _)| hidden || !n.starts_with('.')).collect();
        let total = names.len();
        names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| util::natural_cmp(&a.0, &b.0)));
        names.truncate(200);
        return Raw::Folder { names, total };
    }
    let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    match e.kind {
        Kind::Image if ext == "svg" => {
            use resvg::tiny_skia::{Pixmap, Transform};
            // (no more than the most it may be read: one far bigger was read whole first (#737))
            use std::io::Read;
            let mut b = Vec::new();
            if std::fs::File::open(path).and_then(|f| f.take((16 << 20) + 1).read_to_end(&mut b)).is_err() {
                return Raw::Nothing("This picture can't be read".into());
            }
            if b.len() > 16 << 20 {
                return Raw::Nothing("This drawing is too big to show (over 16 MB)".into());
            }
            let Some(tree) = resvg::usvg::Tree::from_data(&b, &resvg::usvg::Options::default()).ok() else {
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
            Raw::Picture { w, h, rgba: data, facts: vec![("Size".into(), format!("{} × {}", size.width().round(), size.height().round()))], natural: (size.width().round().max(1.0) as u32, size.height().round().max(1.0) as u32) }
        }
        Kind::Image => {
            if e.size > 200 << 20 {
                return Raw::Nothing("Too big to show here: Enter opens it".into());
            }
            // (passed over while it was read: not decoded)
            match std::fs::read(path).ok().filter(|_| live()).and_then(|b| crate::thumbs::decode(&b)) {
                Some(img) => {
                    let natural = (img.width(), img.height());
                    let facts = vec![("Size".into(), format!("{} × {}", img.width(), img.height()))];
                    // (all of it: zoomed to its own pixels, they are there)
                    let (w, h, rgba) = rgba_at(img, BIG);
                    Raw::Picture { w, h, rgba, facts, natural }
                }
                None => Raw::Nothing("This picture can't be read".into()),
            }
        }
        Kind::Video => {
            let (facts, _) = probe(path);
            if !util::has("ffmpeg") || !crate::thumbs::is_video(path) || !live() {
                return Raw::Sound { cover: None, facts };
            }
            let tmp = tmp_png(path);
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-frames:v", "1", "-vf", "thumbnail=60,scale='min(1600,iw)':-2"]).arg(&tmp);
            match frame_while(&mut c, &tmp, live) {
                Some(img) => {
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, facts, natural: (w, h) }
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
                frame_while(&mut c, &tmp, live).map(rgba)
            });
            Raw::Sound { cover: cover.flatten(), facts }
        }
        Kind::Pdf if util::has("pdftoppm") => {
            let tmp = tmp_png(path);
            let mut c = std::process::Command::new("pdftoppm");
            c.args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to", "1400"]).arg(path).arg(tmp.with_extension(""));
            let pages = out(std::process::Command::new("pdfinfo").arg(path)).and_then(|t| t.lines().find_map(|l| l.strip_prefix("Pages:").map(|p| p.trim().to_string())));
            match frame_while(&mut c, &tmp, live) {
                Some(img) => {
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, natural: (w, h), facts: pages.map(|p| vec![("Pages".to_string(), if p == "1" { "1 page".to_string() } else { format!("{p} pages") })]).unwrap_or_default() }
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
            match text_of(&buf, cut) {
                Some(text) if !text.is_empty() || e.size == 0 => Raw::Text { text, cut },
                _ => Raw::Nothing(String::new()),
            }
        }
    }
}

impl Preview {
    pub fn new(entry: Entry, now: f64, hidden: bool, ctx: &egui::Context) -> Preview {
        let mut p = Preview { entry: entry.clone(), opened: now, changed: now, shown: Shown::Loading, rx: None, zoom: None, pan: egui::Vec2::ZERO, fit: 1.0, within: Vec::new(), checker: None, hidden, newest: Default::default(), one: Default::default() };
        p.load(entry, now, ctx);
        p
    }

    /// another thing in its place (the arrows)
    pub fn load(&mut self, entry: Entry, now: f64, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let (tx, rx) = channel();
        let (e2, ctx2, hidden) = (entry.clone(), ctx.clone(), self.hidden);
        let (newest, one) = (self.newest.clone(), self.one.clone());
        let me = newest.fetch_add(1, Ordering::Relaxed) + 1;
        std::thread::spawn(move || {
            // (one at a time; passed over already by the time its turn came: not read at all)
            let _turn = one.lock().unwrap_or_else(|e| e.into_inner());
            let live = || newest.load(Ordering::Relaxed) == me;
            if !live() {
                return;
            }
            let r = std::panic::catch_unwind(|| read(&e2, hidden, &live)).unwrap_or(Raw::Nothing(String::new()));
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
        self.entry = entry;
        self.changed = now;
        self.shown = Shown::Loading;
        self.rx = Some(rx);
        self.pan = egui::Vec2::ZERO;
    }

    /// what was read, made into pictures
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let Ok(raw) = rx.try_recv() else { return };
        self.rx = None;
        // (smaller levels made for it: a big photo fitted in doesn't shimmer)
        let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
        let tex = |w: u32, h: u32, data: &[u8]| ctx.load_texture("look", ColorImage::from_rgba_unmultiplied([w as usize, h as usize], data), options);
        self.shown = match raw {
            Raw::Picture { w, h, rgba, facts, natural } => Shown::Picture { tex: tex(w, h, &rgba), facts, natural: egui::vec2(natural.0 as f32, natural.1 as f32) },
            Raw::Text { text, cut } => Shown::Text { text, cut },
            Raw::Folder { names, total } => Shown::Folder { names, total },
            Raw::Sound { cover, facts } => Shown::Sound { cover: cover.map(|(w, h, d)| tex(w, h, &d)), facts },
            Raw::Nothing(why) => Shown::Nothing(why),
        };
    }
}

/// a picture `natural` big, zoomed by `scale` about the point `at` (screen points): where its
/// middle moves to, as a pan from `centre` (what stays under the pointer stays there)
pub fn zoom_about(centre: egui::Pos2, pan: egui::Vec2, scale: f32, to: f32, at: egui::Pos2) -> egui::Vec2 {
    let middle = centre + pan;
    let moved = at - (at - middle) * (to / scale);
    moved - centre
}

/// a pan kept so the picture never leaves an edge empty that it could fill: `shown` its size on
/// the screen, `room` the size it is shown in
pub fn keep_in(pan: egui::Vec2, shown: egui::Vec2, room: egui::Vec2) -> egui::Vec2 {
    let most = ((shown - room) / 2.0).max(egui::Vec2::ZERO);
    egui::vec2(pan.x.clamp(-most.x, most.x), pan.y.clamp(-most.y, most.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let c = egui::pos2(500.0, 400.0);
        // (twice as big, about a point 100 right of the middle: the middle moves 100 left)
        let pan = zoom_about(c, egui::Vec2::ZERO, 1.0, 2.0, egui::pos2(600.0, 400.0));
        assert_eq!(pan, egui::vec2(-100.0, 0.0));
        // (about the middle: it stays)
        assert_eq!(zoom_about(c, egui::Vec2::ZERO, 0.5, 1.0, c), egui::Vec2::ZERO);
        // (smaller than its room: kept in the middle; bigger: only as far as its edges)
        assert_eq!(keep_in(egui::vec2(50.0, -20.0), egui::vec2(300.0, 200.0), egui::vec2(800.0, 600.0)), egui::Vec2::ZERO);
        assert_eq!(keep_in(egui::vec2(500.0, -20.0), egui::vec2(1600.0, 1200.0), egui::vec2(800.0, 600.0)), egui::vec2(400.0, -20.0));
    }

    #[test]
    fn text_is_told_from_the_rest() {
        assert_eq!(text_of(b"fn main() {}\n", false).as_deref(), Some("fn main() {}\n"));
        assert!(text_of(b"\x89PNG\r\n\x1a\n\0\0", false).is_none());
        // (a Latin-1 é near the end: not UTF-8, not shown cut short (#738))
        assert!(text_of(b"caf\xe9 END", false).is_none());
        // (a letter cut in two where the reading stopped)
        assert_eq!(text_of("héllo é".as_bytes().split_last().unwrap().1, true).as_deref(), Some("héllo "));
        let d = std::env::temp_dir().join(format!("strata-look-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("notes.md"), "# Hi\n").unwrap();
        std::fs::write(d.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        let e = |n: &str| crate::dir::entry_of(&d.join(n)).unwrap();
        assert!(matches!(read(&e("notes.md"), false, &|| true), Raw::Text { .. }));
        assert!(matches!(read(&e("blob.bin"), false, &|| true), Raw::Nothing(_)));
        match read(&crate::dir::entry_of(&d).unwrap(), false, &|| true) {
            Raw::Folder { names, total } => {
                assert_eq!(total, 3);
                assert_eq!(names[0], ("sub".to_string(), true));
            }
            _ => panic!("a folder"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
