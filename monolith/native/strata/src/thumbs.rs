//! Previews: small pictures of pictures, videos and PDFs, made on worker threads (the newest
//! asked-for first, so what is on screen never waits behind what was scrolled past) and kept in
//! ~/.cache/strata/thumbs between runs. Only real pictures are read, and a file that claims to be
//! enormous is refused before it is.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use egui::{ColorImage, TextureHandle, TextureId, TextureOptions, Vec2};

use crate::dir::Entry;
use crate::mime::Kind;
use crate::util;

const SIDE: u32 = 256;
const KEEP: usize = 240;

enum State {
    Wanted,
    Ready(TextureHandle),
    Failed,
}

/// (path, mtime, size, stamp (#268))
type Key = (PathBuf, i64, u64, u64);

struct Queue {
    jobs: Mutex<VecDeque<Key>>,
    wake: Condvar,
}

pub struct Thumbs {
    queue: Arc<Queue>,
    rx: Receiver<(Key, Option<(u32, u32, Vec<u8>)>)>,
    map: HashMap<Key, State>,
    /// the keys in the order they were last shown (the oldest go first when there are too many)
    used: VecDeque<Key>,
}

fn cache_file(key: &Key) -> PathBuf {
    util::cache_dir().join("strata/thumbs").join(format!("{:016x}.png", util::fnv(&format!("{}|{}|{}|{}", key.0.display(), key.1, key.2, key.3))))
}

fn shrink(img: image::DynamicImage) -> (u32, u32, Vec<u8>) {
    // (a big picture first boxed down to twice the size, cheaply (each pixel an average of the
    // ones it covers), then smoothed to the size: a camera's 24 megapixels went through the
    // smooth filter whole, most of a preview's time)
    let img = if img.width() > SIDE * 4 || img.height() > SIDE * 4 { img.thumbnail(SIDE * 2, SIDE * 2) } else { img };
    let img = if img.width() > SIDE || img.height() > SIDE { img.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    (rgba.width(), rgba.height(), rgba.into_raw())
}

pub fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(20_000);
    lim.max_image_height = Some(20_000);
    lim.max_alloc = Some(400 << 20);
    r.limits(lim);
    let mut dec = r.into_decoder().ok()?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    img.apply_orientation(turn);
    Some(img)
}

/// whether a file starts the way a video container does (never a list of other files)
pub fn is_video(path: &Path) -> bool {
    use std::io::Read;
    let mut h = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut h)).unwrap_or(0);
    n >= 12 && (&h[4..8] == b"ftyp" || h[..4] == [0x1A, 0x45, 0xDF, 0xA3] || (&h[..4] == b"RIFF" && &h[8..12] == b"AVI ") || h[..4] == [0x30, 0x26, 0xB2, 0x75] || &h[..3] == b"FLV" || &h[..4] == b"OggS")
    // (Ogg too: an .ogv had no picture and no quick look (#736))
}

/// pictures the readers built in here can't read (JPEG XL, AVIF, HEIC: monolith #131 had a plain
/// icon and "This picture can't be read" for a .jxl): the tools on this computer that can, best
/// first, each as a command that writes `out` (a PNG), no bigger than `side` where the tool can
/// make it small itself. None for any other kind of file
pub fn picture_tools(path: &Path, out: &Path, side: Option<u32>) -> Vec<std::process::Command> {
    use std::process::Command;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let Some(kind) = [("jxl", "jxl"), ("avif", "avif"), ("heic", "heic"), ("heif", "heic")].iter().find(|k| k.0 == ext).map(|k| k.1) else { return Vec::new() };
    let mut v = Vec::new();
    if util::has("ffmpeg") {
        let mut c = Command::new("ffmpeg");
        c.args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-frames:v", "1"]);
        if let Some(s) = side { c.args(["-vf", &format!("scale=w='min({s},iw)':h='min({s},ih)':force_original_aspect_ratio=decrease")]); }
        c.args(["-compression_level", "1"]).arg(out);
        v.push(c);
    }
    if kind == "jxl" && util::has("djxl") { let mut c = Command::new("djxl"); c.arg(path).arg(out); v.push(c); }
    if kind == "heic" && util::has("heif-convert") { let mut c = Command::new("heif-convert"); c.arg(path).arg(out); v.push(c); }
    if util::has("magick") {
        // (the kind said outright: it is read as that and nothing else, whatever is inside)
        let mut from = std::ffi::OsString::from(format!("{kind}:"));
        from.push(path);
        from.push("[0]");
        let mut c = Command::new("magick");
        c.arg(from).arg("-auto-orient");
        if let Some(s) = side { c.args(["-thumbnail", &format!("{s}x{s}>")]); }
        c.arg(out);
        v.push(c);
    }
    v
}
/// the first of those tools that makes a picture of it
fn by_tools(path: &Path, out: &Path, side: Option<u32>) -> Option<image::DynamicImage> {
    picture_tools(path, out, side).into_iter().find_map(|mut c| tool_frame(&mut c, out))
}

pub fn tool_frame(cmd: &mut std::process::Command, out: &Path) -> Option<image::DynamicImage> {
    let ok = crate::util::status_within(cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()), std::time::Duration::from_secs(20)).is_some_and(|s| s.success());
    let img = if ok { std::fs::read(out).ok().and_then(|b| decode(&b)) } else { None };
    let _ = std::fs::remove_file(out);
    img
}

fn make(key: &Key, kind: Kind, video: bool) -> Option<(u32, u32, Vec<u8>)> {
    let cached = cache_file(key);
    if let Some(img) = std::fs::read(&cached).ok().and_then(|b| decode(&b)) {
        return Some(shrink(img));
    }
    let path = &key.0;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let tmp = util::cache_dir().join("strata/thumbs").join(format!(".tmp-{}-{:016x}.png", std::process::id(), util::fnv(&path.to_string_lossy())));
    let _ = std::fs::create_dir_all(tmp.parent()?);
    let img = match kind {
        Kind::Image if ext == "svg" => {
            use resvg::tiny_skia::{Pixmap, Transform};
            let bytes = crate::util::read_within(path, 8 << 20)?;
            let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).ok()?;
            let size = tree.size();
            let k = SIDE as f32 / size.width().max(size.height());
            let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
            let mut pm = Pixmap::new(w, h)?;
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
            image::RgbaImage::from_raw(w, h, data).map(image::DynamicImage::ImageRgba8)?
        }
        Kind::Image => {
            if key.2 > 80 << 20 {
                return None;
            }
            match decode(&crate::util::read_within(path, 80 << 20)?) { Some(img) => img, None => by_tools(path, &tmp, Some(SIDE))? }
        }
        Kind::Video if video && is_video(path) => {
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-frames:v", "1", "-vf", "thumbnail=40,scale=256:-2"]).arg(&tmp);
            tool_frame(&mut c, &tmp)?
        }
        Kind::Pdf if util::has("pdftoppm") => {
            let mut c = std::process::Command::new("pdftoppm");
            c.args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to", "256"]).arg(path).arg(tmp.with_extension(""));
            tool_frame(&mut c, &tmp)?
        }
        _ => return None,
    };
    let small = shrink(img);
    // (kept for next time; a big picture is slow to read twice)
    if let Some(buf) = image::RgbaImage::from_raw(small.0, small.1, small.2.clone()) {
        // (packed quickly: a small picture, read back fast either way)
        if let Ok(f) = std::fs::File::create(&cached) {
            use image::ImageEncoder;
            let enc = image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(f), image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive);
            if enc.write_image(buf.as_raw(), buf.width(), buf.height(), image::ExtendedColorType::Rgba8).is_err() {
                let _ = std::fs::remove_file(&cached);
            }
        }
    }
    Some(small)
}

/// what gets a preview at all
pub fn wanted(e: &Entry) -> bool {
    !e.is_dir && !e.broken && matches!(e.kind, Kind::Image | Kind::Video | Kind::Pdf) && !["image/vnd.djvu", "image/x-xcf", "image/vnd.adobe.photoshop"].contains(&e.mime.as_str())
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Thumbs {
        let queue = Arc::new(Queue { jobs: Mutex::new(VecDeque::new()), wake: Condvar::new() });
        let (tx, rx): (Sender<(Key, Option<(u32, u32, Vec<u8>)>)>, _) = channel();
        let video = util::has("ffmpeg");
        // (half the computer's threads, 2 to 6: a folder of photos ready several times sooner, and
        // the rest of the computer (and Strata's own drawing) left room)
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 6);
        for _ in 0..workers {
            let (q, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let key = {
                        let mut jobs = q.jobs.lock().unwrap();
                        loop {
                            // (the newest asked for is the one being looked at)
                            if let Some(k) = jobs.pop_back() {
                                break k;
                            }
                            jobs = q.wake.wait(jobs).unwrap();
                        }
                    };
                    let name = key.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let kind = crate::mime::kind_of(crate::mime::db().of_name(&name));
                    let made = std::panic::catch_unwind(|| make(&key, kind, video)).unwrap_or(None);
                    if tx.send((key, made)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    // (the last of a folder's previews made: what making them took goes back)
                    #[cfg(all(target_os = "linux", target_env = "gnu"))]
                    if q.jobs.lock().map(|j| j.is_empty()).unwrap_or(false) {
                        unsafe { libc::malloc_trim(0); }
                    }
                }
            });
        }
        Thumbs { queue, rx, map: HashMap::new(), used: VecDeque::new() }
    }

    /// the ones that failed tried again (F5: it may have been for a moment (#269))
    pub fn retry_failed(&mut self) {
        self.map.retain(|_, s| !matches!(s, State::Failed));
    }

    /// how many previews are made and held
    #[cfg(test)]
    pub fn ready(&self) -> usize {
        self.map.values().filter(|s| matches!(s, State::Ready(_))).count()
    }

    /// the preview of a file, if it has one yet (asked for if not)
    pub fn get(&mut self, ctx: &egui::Context, e: &Entry) -> Option<(TextureId, Vec2)> {
        while let Ok((key, made)) = self.rx.try_recv() {
            // (let go meanwhile (scrolled far past): not made into a picture nothing will let go
            // of (#270))
            if !matches!(self.map.get(&key), Some(State::Wanted)) {
                continue;
            }
            let st = match made {
                Some((w, h, data)) => State::Ready(ctx.load_texture("thumb", ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &data), TextureOptions::LINEAR)),
                None => State::Failed,
            };
            self.map.insert(key, st);
        }
        if !wanted(e) {
            return None;
        }
        let key: Key = (e.path.clone(), e.mtime, e.size, e.stamp);
        match self.map.get(&key) {
            Some(State::Ready(t)) => {
                let out = (t.id(), t.size_vec2());
                if self.used.back() != Some(&key) {
                    self.used.retain(|k| *k != key);
                    self.used.push_back(key);
                }
                Some(out)
            }
            Some(_) => None,
            None => {
                self.map.insert(key.clone(), State::Wanted);
                self.used.push_back(key.clone());
                while self.used.len() > KEEP {
                    if let Some(old) = self.used.pop_front() {
                        self.map.remove(&old);
                    }
                }
                let mut jobs = self.queue.jobs.lock().unwrap();
                jobs.push_back(key);
                // (what was scrolled past long ago is let go: asked for again if it comes back)
                while jobs.len() > 200 {
                    if let Some(old) = jobs.pop_front() {
                        self.map.remove(&old);
                    }
                }
                self.queue.wake.notify_one();
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// how long a folder's previews take, cold (none kept) and then kept:
    /// STRATA_THUMB_DIR=<folder> XDG_CACHE_HOME=<scratch> cargo test --release -- --ignored previews_of_a_folder --nocapture
    #[test]
    #[ignore]
    fn previews_of_a_folder() {
        let Ok(dir) = std::env::var("STRATA_THUMB_DIR") else { return };
        assert!(std::env::var("XDG_CACHE_HOME").is_ok_and(|c| c.contains("scratchpad")), "a scratch cache only");
        let _ = std::fs::remove_dir_all(util::cache_dir().join("strata/thumbs"));
        let mut files: Vec<Entry> = std::fs::read_dir(&dir).unwrap().flatten().filter_map(|e| crate::dir::entry_of(&e.path())).filter(wanted).collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        for round in ["cold", "kept"] {
            let ctx = egui::Context::default();
            let mut t = Thumbs::new(&ctx);
            let start = std::time::Instant::now();
            while t.ready() < files.len() {
                for e in &files {
                    let _ = t.get(&ctx, e);
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
                assert!(start.elapsed().as_secs() < 300, "too slow");
            }
            eprintln!("previews {round}: {} in {:.0} ms ({:.1} ms each)", files.len(), start.elapsed().as_secs_f64() * 1000.0, start.elapsed().as_secs_f64() * 1000.0 / files.len() as f64);
        }
    }

    #[test]
    fn a_picture_that_claims_to_be_enormous_is_refused() {
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend(60000u32.to_be_bytes());
        png.extend(60000u32.to_be_bytes());
        png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert!(decode(&png).is_none());
        assert!(decode(b"#EXTM3U\n/etc/passwd\n").is_none());
    }

    #[test]
    fn only_video_containers_are_given_to_ffmpeg() {
        let d = std::env::temp_dir().join(format!("strata-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("list.mp4"), "#EXTM3U\n#EXTINF:1,\n/etc/hostname\n").unwrap();
        std::fs::write(d.join("real.mp4"), [0, 0, 0, 0x20, b'f', b't', b'y', b'p', b'i', b's', b'o', b'm', 0, 0, 2, 0]).unwrap();
        assert!(!is_video(&d.join("list.mp4")));
        assert!(is_video(&d.join("real.mp4")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
