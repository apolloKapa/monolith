//! A quick look (Space): what is selected, big, without opening it. Pictures, a video's frame,
//! a PDF's first page, a song's cover and its tags, text and code, what a folder holds. Read on
//! a thread; the window shows it when it is there.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::dir::Entry;
use crate::mime::Kind;
use crate::util;
use crate::i18n::{tr, trf};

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
    newest: Asked,
    one: std::sync::Arc<std::sync::Mutex<()>>,
    /// how big a picture is shown: None fits it in, else so many of the screen's own pixels a
    /// pixel of it (1: its own pixels, whatever the display's scale: counted in points, a photo
    /// was twice its size on a display scaled 2 (#931)); and how far it is moved from the
    /// middle (dragged), in points
    pub zoom: Option<f32>,
    pub pan: egui::Vec2,
    /// the zoom that fits it in, as last drawn (the keys zoom from there)
    pub fit: f32,
    /// opened on more than one thing: the arrows go through those only
    pub within: Vec<PathBuf>,
    /// the checks shown behind see-through pictures
    pub checker: Option<TextureHandle>,
    /// hidden files are shown (a folder's count has them then (#265))
    pub hidden: bool,
}

/// the count of the looks asked for. When the quick look goes (closed, or what it shows opened
/// in its app) it counts on once more, so that no worker is the newest any longer: a video's
/// frame or a PDF's page still being made was made to the end for nobody (#934)
struct Asked(std::sync::Arc<std::sync::atomic::AtomicU64>);

impl Drop for Asked {
    fn drop(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn rgba(img: image::DynamicImage) -> (u32, u32, Vec<u8>) {
    rgba_at(img, SIDE)
}

fn rgba_at(img: image::DynamicImage, side: u32) -> (u32, u32, Vec<u8>) {
    let img = if img.width() > side || img.height() > side { img.resize(side, side, image::imageops::FilterType::Triangle) } else { img };
    let r = img.to_rgba8();
    (r.width(), r.height(), r.into_raw())
}

/// a tool's output as text, if it worked; the tool stopped as soon as `live` says it is no
/// longer wanted (the next look waited for it, on slow storage for a long time (#935))
fn out(cmd: &mut std::process::Command, live: &dyn Fn() -> bool) -> Option<String> {
    let o = crate::util::output_while(cmd.stderr(std::process::Stdio::null()), std::time::Duration::from_secs(20), live)?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// a whole file no bigger than `most` bytes, read a piece at a time and given up as soon as
/// `live` says it is no longer wanted (#935)
fn read_while(path: &Path, most: u64, live: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let (mut all, mut piece) = (Vec::new(), vec![0u8; 1 << 20]);
    loop {
        if !live() {
            return None;
        }
        match f.read(&mut piece) {
            Ok(0) => return Some(all),
            Ok(n) => all.extend_from_slice(&piece[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
        if all.len() as u64 > most {
            return None;
        }
    }
}

/// a sound's or a video's facts, from ffprobe: how long, its size, its tags
fn probe(path: &Path, live: &dyn Fn() -> bool) -> (Vec<(String, String)>, bool) {
    let mut facts = Vec::new();
    let mut has_picture = false;
    if !util::has("ffprobe") {
        return (facts, false);
    }
    let Some(j) = out(std::process::Command::new("ffprobe").args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", "-protocol_whitelist", "file"]).arg(path), live).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return (facts, false);
    };
    let tags = &j["format"]["tags"];
    let tag = |k: &str| -> Option<String> {
        tags.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str()).map(String::from).filter(|s| !s.trim().is_empty())
    };
    for (k, said) in [("title", tr("Title")), ("artist", tr("Artist")), ("album", tr("Album")), ("date", tr("Year")), ("genre", tr("Genre"))] {
        if let Some(v) = tag(k) {
            facts.push((said.to_string(), v));
        }
    }
    if let Some(secs) = j["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()) {
        let s = secs.round() as u64;
        facts.push((tr("Length").into(), if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }));
    }
    for st in j["streams"].as_array().into_iter().flatten() {
        match st["codec_type"].as_str() {
            Some("video") if st["disposition"]["attached_pic"].as_i64() == Some(1) => has_picture = true,
            Some("video") => {
                if let (Some(w), Some(h)) = (st["width"].as_u64(), st["height"].as_u64()) {
                    facts.push((tr("Size").into(), format!("{w} × {h}")));
                }
            }
            Some("audio") => {
                if let Some(r) = st["sample_rate"].as_str().and_then(|r| r.parse::<f64>().ok()) {
                    let ch = st["channels"].as_u64().unwrap_or(2);
                    facts.push((tr("Sound").into(), format!("{} kHz, {}", r / 1000.0, if ch == 1 { tr("mono").to_string() } else if ch == 2 { tr("stereo").to_string() } else { trf("{} channels", &[&ch]) })));
                }
            }
            _ => {}
        }
    }
    if let Some(b) = j["format"]["bit_rate"].as_str().and_then(|b| b.parse::<u64>().ok()) {
        facts.push((tr("Bit rate").into(), trf("{} kb/s", &[&(b / 1000)])));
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
    use std::os::unix::process::CommandExt;
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).process_group(0).spawn().ok()?;
    let pid = child.id() as libc::pid_t;
    // (no longer wanted, or a minute gone by on one frame: ended, with what it started)
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if live() && std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(15)),
            _ => {
                if unsafe { libc::kill(-pid, libc::SIGKILL) } != 0 {
                    let _ = child.kill();
                }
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
            Err(err) => return Raw::Nothing(if err.kind() == std::io::ErrorKind::PermissionDenied { tr("This folder can't be opened: you aren't allowed in").into() } else { trf("This folder can't be read ({})", &[&err]) }),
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
                return Raw::Nothing(tr("This picture can't be read").into());
            }
            if b.len() > 16 << 20 {
                return Raw::Nothing(tr("This drawing is too big to show (over 16 MB)").into());
            }
            let Some(tree) = resvg::usvg::Tree::from_data(&b, &resvg::usvg::Options::default()).ok() else {
                return Raw::Nothing(tr("This picture can't be read").into());
            };
            let size = tree.size();
            let k = 1200.0 / size.width().max(size.height());
            let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
            let Some(mut pm) = Pixmap::new(w, h) else { return Raw::Nothing(tr("Too big to show").into()) };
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
            Raw::Picture { w, h, rgba: data, facts: vec![(tr("Size").into(), format!("{} × {}", size.width().round(), size.height().round()))], natural: (size.width().round().max(1.0) as u32, size.height().round().max(1.0) as u32) }
        }
        Kind::Image => {
            if e.size > 200 << 20 {
                return Raw::Nothing(tr("Too big to show here: Enter opens it").into());
            }
            // (passed over while it was read: not decoded)
            // (a kind the readers here can't read: by a tool that can, #131)
            let img = read_while(path, 200 << 20, live).filter(|_| live()).and_then(|b| crate::thumbs::decode(&b)).or_else(|| {
                let tmp = tmp_png(path);
                crate::thumbs::picture_tools(path, &tmp, None).into_iter().find_map(|mut c| if live() { frame_while(&mut c, &tmp, live) } else { None })
            });
            match img {
                Some(img) => {
                    let natural = (img.width(), img.height());
                    let facts = vec![(tr("Size").into(), format!("{} × {}", img.width(), img.height()))];
                    // (all of it: zoomed to its own pixels, they are there)
                    let (w, h, rgba) = rgba_at(img, BIG);
                    Raw::Picture { w, h, rgba, facts, natural }
                }
                None => Raw::Nothing(tr("This picture can't be read").into()),
            }
        }
        Kind::Video => {
            let (facts, _) = probe(path, live);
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
            let (facts, has_picture) = probe(path, live);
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
            let pages = out(std::process::Command::new("pdfinfo").arg(path), live).and_then(|t| t.lines().find_map(|l| l.strip_prefix("Pages:").map(|p| p.trim().to_string())));
            match frame_while(&mut c, &tmp, live) {
                Some(img) => {
                    let (w, h, rgba) = rgba(img);
                    Raw::Picture { w, h, rgba, natural: (w, h), facts: pages.map(|p| vec![(tr("Pages").to_string(), if p == "1" { tr("1 page").to_string() } else { trf("{} pages", &[&p]) })]).unwrap_or_default() }
                }
                None => Raw::Nothing(tr("This PDF can't be read").into()),
            }
        }
        _ => {
            // (text, code, settings files: anything that reads as text)
            use std::io::Read;
            let mut buf = Vec::new();
            let read = std::fs::File::open(path).and_then(|f| f.take(TEXT as u64 + 1).read_to_end(&mut buf));
            if read.is_err() {
                return Raw::Nothing(tr("This can't be read").into());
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
        let mut p = Preview { entry: entry.clone(), opened: now, changed: now, shown: Shown::Loading, rx: None, zoom: None, pan: egui::Vec2::ZERO, fit: 1.0, within: Vec::new(), checker: None, hidden, newest: Asked(Default::default()), one: Default::default() };
        p.load(entry, now, ctx);
        p
    }

    /// another thing in its place (the arrows)
    pub fn load(&mut self, entry: Entry, now: f64, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let (tx, rx) = channel();
        let (e2, ctx2, hidden) = (entry.clone(), ctx.clone(), self.hidden);
        let (newest, one) = (self.newest.0.clone(), self.one.clone());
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

/// one step of zoom (`by` times as big) from `zoom`, kept between the smallest (fitted in, or
/// 5% for a small picture) and 32; and the pan that goes with it, grown by as much as the
/// picture really did. At the biggest already, nothing changes: the pan was multiplied all the
/// same, and a picture moved off its middle crept away at every press of + (#933)
pub fn zoom_step(zoom: f32, fit: f32, by: f32, pan: egui::Vec2) -> (f32, egui::Vec2) {
    let to = (zoom * by).clamp(fit.min(0.05), 32.0);
    (to, if zoom > 0.0 { pan * (to / zoom) } else { pan })
}

/// how far a picture shown with fewer pixels than it has (`shown` of `natural`) can be zoomed
/// before no more of its detail comes; None when all its pixels are there (#932)
pub fn detail(shown: [usize; 2], natural: egui::Vec2) -> Option<f32> {
    let k = (shown[0] as f32 / natural.x.max(1.0)).min(shown[1] as f32 / natural.y.max(1.0));
    (k < 0.995).then_some(k)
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

    /// at the biggest zoom, + moves nothing; before it, the pan grows as the picture does (#933)
    #[test]
    fn a_step_at_the_biggest_zoom_leaves_the_picture_where_it_is() {
        let pan = egui::vec2(100.0, -40.0);
        assert_eq!(zoom_step(32.0, 0.5, 1.25, pan), (32.0, pan));
        assert_eq!(zoom_step(2.0, 0.5, 1.25, pan), (2.5, egui::vec2(125.0, -50.0)));
        // (the last step before the biggest: only as far as it really grew)
        let (to, moved) = zoom_step(30.0, 0.5, 1.25, pan);
        assert_eq!(to, 32.0);
        assert!((moved.x - 100.0 * 32.0 / 30.0).abs() < 0.001);
        // (and at the smallest, − the same)
        assert_eq!(zoom_step(0.05, 0.5, 0.8, pan), (0.05, pan));
        assert_eq!(zoom_step(0.02, 0.02, 0.8, pan), (0.02, pan));
    }

    /// a photo too big to be shown whole says how far it can be zoomed with detail to see (#932)
    #[test]
    fn a_picture_shown_smaller_says_where_its_detail_ends() {
        let k = detail([8192, 4096], egui::vec2(12000.0, 6000.0)).unwrap();
        assert!((k - 0.6827).abs() < 0.001);
        assert_eq!(detail([4000, 3000], egui::vec2(4000.0, 3000.0)), None);
        // (a small drawing shown bigger than it is has all there is)
        assert_eq!(detail([1200, 1200], egui::vec2(16.0, 16.0)), None);
    }

    /// the quick look closed: what was being read for it is no longer wanted (#934)
    #[test]
    fn closing_the_quick_look_stops_what_was_being_made_for_it() {
        use std::sync::atomic::Ordering;
        let asked = Asked(Default::default());
        let (count, me) = (asked.0.clone(), asked.0.fetch_add(1, Ordering::Relaxed) + 1);
        let live = || count.load(Ordering::Relaxed) == me;
        assert!(live());
        // (a tool that would run for a minute: ended as soon as the look is gone, and its words
        // not waited for (#935))
        let t = std::time::Instant::now();
        let gone = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(asked);
        });
        assert!(out(std::process::Command::new("sleep").arg("60"), &live).is_none());
        assert!(!live() && t.elapsed() < std::time::Duration::from_secs(10), "waited {:?}", t.elapsed());
        gone.join().unwrap();
        // (a frame the same)
        let never = std::env::temp_dir().join(format!("strata-look-never-{}.png", std::process::id()));
        let t = std::time::Instant::now();
        assert!(frame_while(std::process::Command::new("sleep").arg("60"), &never, &live).is_none());
        assert!(t.elapsed() < std::time::Duration::from_secs(10));
        // (and a file being read is given up between two pieces)
        let f = std::env::temp_dir().join(format!("strata-look-read-{}", std::process::id()));
        std::fs::write(&f, vec![7u8; 3 << 20]).unwrap();
        assert!(read_while(&f, 200 << 20, &live).is_none());
        assert_eq!(read_while(&f, 200 << 20, &|| true).map(|b| b.len()), Some(3 << 20));
        assert!(read_while(&f, 1 << 20, &|| true).is_none(), "bigger than may be read");
        let _ = std::fs::remove_file(&f);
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
