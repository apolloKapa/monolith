//! Converting: files into other formats, files and folders into archives, archives back out and
//! into other archives. What is offered for a selection depends on what it is and on the tools
//! this computer has (ffmpeg for sound and video, ImageMagick for pictures, with a built-in
//! converter for the common ones, LibreOffice and pandoc for documents, 7z/tar/zip/rar for
//! archives); what a missing tool would do is shown greyed with what it needs. Your own
//! converters go in ~/.config/strata/converters.json.
//!
//! Every file is converted in a hidden work folder beside where the result goes, under plain
//! names (in.png → out.jpg), and only a finished result is given its real name: no tool ever
//! sees a file name it could misread, a stopped or failed conversion leaves nothing behind, and
//! nothing is ever written over.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::dir::Entry;
use crate::mime::{self, Kind};
use crate::ops::{self, Job, JobRef};
use crate::util;

pub struct Tools {
    pub ffmpeg: bool,
    pub ffprobe: bool,
    pub encoders: HashSet<String>,
    pub sevenz: Option<&'static str>,
    pub zip: bool,
    pub unzip: bool,
    pub rar: bool,
    pub unrar: bool,
    pub tar: Option<&'static str>,
    pub magick: Option<&'static str>,
    pub office: Option<&'static str>,
    pub pandoc: bool,
    pub pdftoppm: bool,
    pub pdftotext: bool,
}

fn first(names: &[&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|n| util::has(n))
}

pub fn tools() -> &'static Tools {
    static T: OnceLock<Tools> = OnceLock::new();
    T.get_or_init(|| {
        let ffmpeg = util::has("ffmpeg");
        let mut encoders = HashSet::new();
        if ffmpeg {
            if let Ok(o) = Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).stderr(std::process::Stdio::null()).output() {
                for l in String::from_utf8_lossy(&o.stdout).lines() {
                    let mut it = l.split_whitespace();
                    if let (Some(flags), Some(name)) = (it.next(), it.next()) {
                        if flags.len() == 6 && "VAS".contains(&flags[..1]) {
                            encoders.insert(name.to_string());
                        }
                    }
                }
            }
        }
        Tools {
            ffmpeg,
            ffprobe: util::has("ffprobe"),
            encoders,
            sevenz: first(&["7zz", "7z", "7za"]),
            zip: util::has("zip"),
            unzip: util::has("unzip"),
            rar: util::has("rar"),
            unrar: util::has("unrar"),
            tar: first(&["tar", "bsdtar"]),
            magick: first(&["magick", "convert"]),
            office: first(&["libreoffice", "soffice"]),
            pandoc: util::has("pandoc"),
            pdftoppm: util::has("pdftoppm"),
            pdftotext: util::has("pdftotext"),
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Custom,
    Audio,
    Video,
    Image,
    Document,
    Compress,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Custom => "Yours",
            Group::Audio => "Sound",
            Group::Video => "Video",
            Group::Image => "Picture",
            Group::Document => "Document",
            Group::Compress => "Archive",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    Audio,
    Video,
    Image,
    Document,
    PdfPages,
    PdfText,
    /// everything chosen into one archive
    Pack,
    /// an archive into another kind of archive
    Repack,
    Custom(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub label: String,
    pub ext: String,
    pub group: Group,
    pub how: How,
    /// why it can't be done here (shown greyed), when it can't
    pub missing: Option<String>,
}

fn target(label: &str, ext: &str, group: Group, how: How, missing: Option<String>) -> Target {
    Target { label: label.into(), ext: ext.into(), group, how, missing }
}

// ---- what can be made from what ---------------------------------------------------------------

fn need_ffmpeg(t: &Tools, encoder: &str) -> Option<String> {
    if !t.ffmpeg {
        Some("needs ffmpeg".into())
    } else if !encoder.is_empty() && !t.encoders.contains(encoder) {
        Some(format!("this ffmpeg has no {encoder}"))
    } else {
        None
    }
}

fn audio_targets(t: &Tools) -> Vec<Target> {
    [("MP3", "mp3", "libmp3lame"), ("FLAC", "flac", "flac"), ("OGG", "ogg", "libvorbis"), ("Opus", "opus", "libopus"), ("M4A", "m4a", "aac"), ("WAV", "wav", "pcm_s16le")]
        .into_iter()
        .map(|(l, e, enc)| target(l, e, Group::Audio, How::Audio, need_ffmpeg(t, enc)))
        .collect()
}

fn h264(t: &Tools) -> &'static str {
    if t.encoders.contains("libx264") { "libx264" } else if t.encoders.contains("libopenh264") { "libopenh264" } else { "mpeg4" }
}

fn video_targets(t: &Tools) -> Vec<Target> {
    [("MP4", "mp4", h264(t)), ("MKV", "mkv", ""), ("WebM", "webm", "libvpx-vp9"), ("MOV", "mov", h264(t)), ("AVI", "avi", "mpeg4"), ("GIF", "gif", "gif")]
        .into_iter()
        .map(|(l, e, enc)| target(l, e, Group::Video, How::Video, need_ffmpeg(t, enc)))
        .collect()
}

const BUILT_IN_READS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "ico", "tif", "tiff", "svg"];
const BUILT_IN_WRITES: &[&str] = &["png", "jpg", "webp", "bmp", "gif", "ico", "tiff"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum ImageTool {
    BuiltIn,
    Magick,
    Ffmpeg,
}

/// which tool turns a picture with this ending into one with that ending
fn image_tool(t: &Tools, from: &str, to: &str) -> Option<ImageTool> {
    let built_in = BUILT_IN_READS.contains(&from) && BUILT_IN_WRITES.contains(&to);
    // (an SVG is drawn by our own renderer: ImageMagick's is rough without extra parts)
    if from == "svg" && built_in {
        return Some(ImageTool::BuiltIn);
    }
    if t.magick.is_some() {
        return Some(ImageTool::Magick);
    }
    if built_in {
        return Some(ImageTool::BuiltIn);
    }
    let enc = match to {
        "png" => "png",
        "jpg" => "mjpeg",
        "webp" => "libwebp",
        "bmp" => "bmp",
        "tiff" => "tiff",
        "gif" => "gif",
        "jxl" => "libjxl",
        "avif" => if t.encoders.contains("libsvtav1") { "libsvtav1" } else { "libaom-av1" },
        _ => return None,
    };
    (t.ffmpeg && t.encoders.contains(enc) && from != "svg").then_some(ImageTool::Ffmpeg)
}

fn image_targets(t: &Tools, from: &[String]) -> Vec<Target> {
    [("PNG", "png"), ("JPG", "jpg"), ("WebP", "webp"), ("AVIF", "avif"), ("JPEG XL", "jxl"), ("GIF", "gif"), ("BMP", "bmp"), ("TIFF", "tiff"), ("ICO", "ico"), ("PDF", "pdf")]
        .into_iter()
        .map(|(l, e)| {
            let ok = from.iter().all(|f| image_tool(t, f, e).is_some());
            target(l, e, Group::Image, How::Image, (!ok).then(|| "needs ImageMagick".to_string()))
        })
        .collect()
}

const PANDOC_READS: &[&str] = &["md", "markdown", "rst", "org", "tex", "html", "htm", "docx", "odt", "epub", "txt"];
const PANDOC_WRITES: &[&str] = &["md", "html", "docx", "odt", "epub", "rst", "txt"];
const SHEETS: &[&str] = &["xls", "xlsx", "ods", "csv"];
const SLIDES: &[&str] = &["ppt", "pptx", "odp"];

/// which tool turns a document with this ending into that one: true = pandoc, false = LibreOffice
fn document_tool(t: &Tools, from: &str, to: &str) -> Option<bool> {
    let pandoc = t.pandoc && PANDOC_READS.contains(&from) && PANDOC_WRITES.contains(&to);
    let office_can = !["md", "markdown", "rst", "org", "tex"].contains(&from) && !["md", "rst"].contains(&to);
    // (plain-text formats are pandoc's; the rest, and anything to PDF, LibreOffice's)
    if pandoc && (["md", "markdown", "rst", "org", "tex"].contains(&from) || ["md", "rst", "epub"].contains(&to) || t.office.is_none()) {
        Some(true)
    } else if t.office.is_some() && office_can {
        Some(false)
    } else if pandoc {
        Some(true)
    } else {
        None
    }
}

fn document_targets(t: &Tools, from: &[String]) -> Vec<Target> {
    let all = |set: &[&str]| from.iter().all(|f| set.contains(&f.as_str()));
    let list: Vec<(&str, &str)> = if all(SHEETS) {
        vec![("PDF", "pdf"), ("XLSX", "xlsx"), ("ODS", "ods"), ("CSV", "csv"), ("HTML", "html")]
    } else if all(SLIDES) {
        vec![("PDF", "pdf"), ("PPTX", "pptx"), ("ODP", "odp")]
    } else {
        vec![("PDF", "pdf"), ("DOCX", "docx"), ("ODT", "odt"), ("Text", "txt"), ("HTML", "html"), ("Markdown", "md"), ("EPUB", "epub")]
    };
    list.into_iter()
        .map(|(l, e)| {
            let ok = from.iter().all(|f| document_tool(t, f, e).is_some());
            let why = if ["md", "epub"].contains(&e) { "needs pandoc" } else { "needs LibreOffice" };
            target(l, e, Group::Document, How::Document, (!ok).then(|| why.to_string()))
        })
        .collect()
}

fn pdf_targets(t: &Tools) -> Vec<Target> {
    let pages = (!t.pdftoppm).then(|| "needs poppler (pdftoppm)".to_string());
    vec![
        target("PNG pages", "png", Group::Image, How::PdfPages, pages.clone()),
        target("JPG pages", "jpg", Group::Image, How::PdfPages, pages),
        target("Text", "txt", Group::Document, How::PdfText, (!t.pdftotext).then(|| "needs poppler (pdftotext)".to_string())),
    ]
}

const ARCHIVE_KINDS: &[(&str, &str)] = &[("ZIP", "zip"), ("7z", "7z"), ("tar.gz", "tar.gz"), ("tar.xz", "tar.xz"), ("tar.zst", "tar.zst"), ("RAR", "rar")];

fn pack_missing(t: &Tools, ext: &str) -> Option<String> {
    match ext {
        "zip" => (t.sevenz.is_none() && !t.zip && t.tar != Some("bsdtar") && !util::has("bsdtar")).then(|| "needs 7z or zip".to_string()),
        "7z" => t.sevenz.is_none().then(|| "needs 7z".to_string()),
        "rar" => (!t.rar).then(|| "needs the rar program (RARLAB's; unrar only opens them)".to_string()),
        _ => t.tar.is_none().then(|| "needs tar".to_string()),
    }
}

fn archive_targets(t: &Tools, how: How) -> Vec<Target> {
    ARCHIVE_KINDS.iter().map(|(l, e)| target(l, e, Group::Compress, how.clone(), pack_missing(t, e))).collect()
}

/// your own converters: ~/.config/strata/converters.json, a list of
/// { "name": "…", "from": ["md"], "to": "pdf", "command": ["pandoc", "{in}", "-o", "{out}"] }
fn custom() -> Vec<(String, Vec<String>, String, Vec<String>)> {
    let Ok(text) = std::fs::read_to_string(util::config_dir().join("strata/converters.json")) else { return Vec::new() };
    let Ok(j) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let words = |v: &serde_json::Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
    j.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let (name, to) = (c["name"].as_str()?.to_string(), c["to"].as_str()?.trim_start_matches('.').to_string());
            let (from, cmd) = (words(&c["from"]).into_iter().map(|f| f.trim_start_matches('.').to_lowercase()).collect::<Vec<_>>(), words(&c["command"]));
            (!cmd.is_empty() && !to.is_empty()).then_some((name, from, to, cmd))
        })
        .collect()
}

fn ext_of(name: &str) -> String {
    let e = util::split_ext(name).1.to_lowercase();
    match e.as_str() {
        "jpeg" | "jpe" => "jpg".into(),
        "tif" => "tiff".into(),
        "tgz" => "tar.gz".into(),
        _ => e,
    }
}

/// the targets files of one kind can become (`from`: their endings)
pub fn targets_of_kind(kind: Kind, from: &[String]) -> Vec<Target> {
    let t = tools();
    match kind {
        Kind::Audio => audio_targets(t),
        Kind::Video => video_targets(t).into_iter().chain(audio_targets(t)).collect(),
        Kind::Image => {
            let mut v = image_targets(t, from);
            if from.iter().all(|f| f == "gif") {
                v.extend(video_targets(t).into_iter().filter(|x| ["mp4", "webm"].contains(&x.ext.as_str())));
            }
            v
        }
        Kind::Document | Kind::Text => document_targets(t, from),
        Kind::Pdf => pdf_targets(t),
        Kind::Archive => archive_targets(t, How::Repack),
        _ => Vec::new(),
    }
}

/// everything the things chosen can be turned into
pub fn targets_for(entries: &[Entry]) -> Vec<Target> {
    if entries.is_empty() {
        return Vec::new();
    }
    let t = tools();
    let exts: Vec<String> = entries.iter().map(|e| ext_of(&e.name)).collect();
    let mut out = Vec::new();
    let files = entries.iter().all(|e| !e.is_dir);
    if files {
        for (name, from, to, cmd) in custom() {
            if exts.iter().all(|e| from.contains(e)) {
                out.push(target(&name, &to, Group::Custom, How::Custom(cmd), None));
            }
        }
        let kind = entries[0].kind;
        let same = entries.iter().all(|e| e.kind == kind || (matches!(kind, Kind::Document | Kind::Text) && matches!(e.kind, Kind::Document | Kind::Text)));
        if same {
            out.extend(targets_of_kind(kind, &exts));
        }
        // (a file is not converted into what it is already)
        out.retain(|x| x.group == Group::Custom || !exts.iter().all(|e| *e == x.ext));
        if same && kind == Kind::Archive {
            return out;
        }
    }
    out.extend(archive_targets(t, How::Pack));
    out
}

// ---- doing it ---------------------------------------------------------------------------------

fn s(x: &str) -> String {
    x.to_string()
}

fn pick<T: Copy>(quality: u8, v: [T; 3]) -> T {
    v[quality.min(2) as usize]
}

fn audio_args(ext: &str, quality: u8, cover: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![s("-map"), s("0:a:0")];
    if cover {
        a.extend(["-map", "0:v?", "-c:v", "copy", "-disposition:v", "attached_pic"].map(s));
    } else {
        a.push(s("-vn"));
    }
    a.extend(["-map_metadata", "0"].map(s));
    match ext {
        "mp3" => a.extend(["-c:a", "libmp3lame", "-q:a", pick(quality, ["5", "2", "0"]), "-id3v2_version", "3"].map(s)),
        "flac" => a.extend(["-c:a", "flac", "-compression_level", "8"].map(s)),
        "ogg" => a.extend(["-c:a", "libvorbis", "-q:a", pick(quality, ["4", "6", "8"])].map(s)),
        "opus" => a.extend(["-c:a", "libopus", "-b:a", pick(quality, ["96k", "128k", "192k"])].map(s)),
        "m4a" => a.extend(["-c:a", "aac", "-b:a", pick(quality, ["128k", "192k", "256k"])].map(s)),
        _ => a.extend(["-c:a", "pcm_s16le"].map(s)),
    }
    a
}

fn video_args(t: &Tools, ext: &str, quality: u8) -> Vec<String> {
    let even = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    let h264_args = |a: &mut Vec<String>| match h264(t) {
        "libx264" => a.extend(["-c:v", "libx264", "-crf", pick(quality, ["28", "23", "18"]), "-preset", "medium", "-pix_fmt", "yuv420p", "-vf", even].map(s)),
        "libopenh264" => a.extend(["-c:v", "libopenh264", "-b:v", pick(quality, ["1500k", "3500k", "8000k"]), "-pix_fmt", "yuv420p", "-vf", even].map(s)),
        _ => a.extend(["-c:v", "mpeg4", "-q:v", pick(quality, ["8", "5", "2"]), "-vf", even].map(s)),
    };
    let mut a: Vec<String> = Vec::new();
    match ext {
        "mkv" => a.extend(["-map", "0", "-c", "copy"].map(s)),
        "webm" => a.extend(["-map", "0:v:0", "-map", "0:a?", "-c:v", "libvpx-vp9", "-crf", pick(quality, ["38", "32", "24"]), "-b:v", "0", "-row-mt", "1", "-c:a", "libopus", "-b:a", "128k"].map(s)),
        "avi" => a.extend(["-map", "0:v:0", "-map", "0:a?", "-c:v", "mpeg4", "-q:v", pick(quality, ["8", "5", "2"]), "-c:a", "libmp3lame", "-q:a", "4"].map(s)),
        "gif" => {
            let (fps, w) = pick(quality, [(10, 360), (12, 480), (15, 640)]);
            a.extend([s("-vf"), format!("fps={fps},scale='min({w},iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse"), s("-loop"), s("0")]);
        }
        _ => {
            a.extend(["-map", "0:v:0", "-map", "0:a?"].map(s));
            h264_args(&mut a);
            a.extend(["-c:a", "aac", "-b:a", "160k"].map(s));
            if ext == "mp4" {
                a.extend(["-movflags", "+faststart"].map(s));
            }
        }
    }
    a
}

/// how long a sound or video file is, in seconds
fn duration(path: &Path) -> Option<f64> {
    if !tools().ffprobe {
        return None;
    }
    let o = Command::new("ffprobe").args(["-v", "error", "-protocol_whitelist", "file", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(path).stderr(std::process::Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok().filter(|d| *d > 0.0)
}

/// a list of other files or addresses wearing a recording's name (a playlist, a script for
/// ffmpeg): never played through to whatever it names
pub fn is_a_list(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 96];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..n]).trim_start_matches('\u{feff}').trim_start().to_lowercase();
    ["#extm3u", "#ext-x", "ffconcat", "[playlist]", "<asx", "<smil", "<?wpl", "ffmetadata"].iter().any(|k| text.starts_with(k))
}

/// ffmpeg run on in → out, its progress written into the job (0..1000 of this file, from `base`)
fn ffmpeg(job: &Job, base: u64, input: &Path, args: &[String], out: &Path) -> Result<(), String> {
    if is_a_list(input) {
        return Err("That is a list of other files, not a recording".into());
    }
    let len = duration(input);
    let mut c = Command::new("ffmpeg");
    // (the input read as a file and nothing else: never a list that names other files or addresses)
    c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(input).args(args).args(["-progress", "pipe:1", "-nostats"]).arg(out);
    ops::run(job, &mut c, |line| {
        if let (Some(us), Some(len)) = (line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")).and_then(|v| v.trim().parse::<f64>().ok()), len) {
            let f = (us / 1_000_000.0 / len).clamp(0.0, 1.0);
            job.done.store(base + (f * 1000.0) as u64, Ordering::Relaxed);
        }
    })
}

/// a picture read by ourselves (an SVG drawn), the way it is meant to be seen (turned as its
/// camera says)
fn load_image(path: &Path, quality: u8) -> Result<image::DynamicImage, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if ext_of(&path.to_string_lossy()) == "svg" {
        use resvg::tiny_skia::{Pixmap, Transform};
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).map_err(|e| format!("Not an SVG: {e}"))?;
        let size = tree.size();
        // (drawn larger than it says: an SVG has no size of its own; never past 4096)
        let k = pick(quality, [1.0f32, 2.0, 4.0]).min(4096.0 / size.width().max(size.height())).max(0.01);
        let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
        let mut pm = Pixmap::new(w, h).ok_or("The picture is too large")?;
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
        return image::RgbaImage::from_raw(w, h, data).map(image::DynamicImage::ImageRgba8).ok_or_else(|| "The picture couldn't be drawn".to_string());
    }
    use image::ImageDecoder;
    let mut r = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(1 << 30);
    r.limits(lim);
    let mut dec = r.into_decoder().map_err(|e| format!("Not a picture this can read: {e}"))?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| format!("Not a picture this can read: {e}"))?;
    img.apply_orientation(turn);
    Ok(img)
}

fn save_image(img: image::DynamicImage, out: &Path, ext: &str, quality: u8) -> Result<(), String> {
    let e = |x: image::ImageError| x.to_string();
    match ext {
        "jpg" => {
            // (no see-through in a JPEG: it goes on white)
            let rgba = img.to_rgba8();
            let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
            for (x, y, p) in rgba.enumerate_pixels() {
                let a = p[3] as u32;
                let f = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                rgb.put_pixel(x, y, image::Rgb([f(p[0]), f(p[1]), f(p[2])]));
            }
            let f = std::fs::File::create(out).map_err(|x| x.to_string())?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), pick(quality, [75, 88, 95]));
            enc.encode_image(&rgb).map_err(e)
        }
        "ico" => img.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8().save_with_format(out, image::ImageFormat::Ico).map_err(e),
        "bmp" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Bmp).map_err(e),
        "gif" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Gif).map_err(e),
        "webp" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::WebP).map_err(e),
        "tiff" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Tiff).map_err(e),
        _ => img.save_with_format(out, image::ImageFormat::Png).map_err(e),
    }
}

fn image_convert(job: &Job, base: u64, input: &Path, from: &str, out: &Path, to: &str, quality: u8) -> Result<(), String> {
    let t = tools();
    match image_tool(t, from, to).ok_or("Nothing here can make that")? {
        ImageTool::BuiltIn => save_image(load_image(input, quality)?, out, to, quality),
        ImageTool::Magick => {
            let mut c = Command::new(t.magick.unwrap_or("magick"));
            if from == "svg" {
                c.args(["-background", "none"]);
            }
            // (one picture out of one that moves, unless what is asked for moves too)
            let mut src = input.as_os_str().to_os_string();
            if !["gif", "webp", "pdf"].contains(&to) {
                src.push("[0]");
            }
            c.arg(src).arg("-auto-orient");
            match to {
                "jpg" => c.args(["-background", "white", "-flatten", "-quality", pick(quality, ["75", "88", "95"])]),
                "webp" => c.args(["-quality", pick(quality, ["70", "85", "95"])]),
                "avif" | "jxl" | "heic" => c.args(["-quality", pick(quality, ["50", "70", "88"])]),
                "ico" => c.args(["-define", "icon:auto-resize=256,128,64,48,32,16"]),
                _ => &mut c,
            };
            c.arg(out);
            ops::run(job, &mut c, |_| {})
        }
        ImageTool::Ffmpeg => {
            let mut a: Vec<String> = vec![s("-frames:v"), s("1")];
            match to {
                "webp" => a.extend(["-c:v", "libwebp", "-quality", pick(quality, ["70", "85", "95"])].map(s)),
                "jpg" => a.extend(["-q:v", pick(quality, ["8", "4", "2"])].map(s)),
                "avif" => a.extend(["-c:v", if t.encoders.contains("libsvtav1") { "libsvtav1" } else { "libaom-av1" }, "-crf", pick(quality, ["40", "30", "20"]), "-still-picture", "1"].map(s)),
                _ => {}
            }
            ffmpeg(job, base, input, &a, out)
        }
    }
}

fn document_convert(job: &Job, work: &Path, input: &Path, from: &str, to: &str, origin_dir: &Path) -> Result<PathBuf, String> {
    let t = tools();
    let out = work.join(format!("out.{to}"));
    if document_tool(t, from, to).ok_or("Nothing here can make that")? {
        let mut c = Command::new("pandoc");
        // (pictures a document names are looked for beside the document)
        c.arg(input).arg("-o").arg(&out).arg("--resource-path").arg(origin_dir).current_dir(origin_dir);
        if from == "txt" {
            c.args(["-f", "markdown"]);
        }
        if to == "txt" {
            c.args(["-t", "plain"]);
        }
        if to == "html" {
            c.arg("--standalone");
        }
        ops::run(job, &mut c, |_| {})?;
        return Ok(out);
    }
    // (a profile of its own: with LibreOffice open under yours, a second one does nothing at all)
    let profile = util::cache_dir().join("strata/office-profile");
    let _ = std::fs::create_dir_all(&profile);
    let filter = match to {
        "txt" => "txt:Text".to_string(),
        other => other.to_string(),
    };
    let mut c = Command::new(t.office.unwrap_or("libreoffice"));
    c.arg(format!("-env:UserInstallation={}", util::uri_of(&profile))).args(["--headless", "--norestore", "--convert-to", &filter, "--outdir"]).arg(work).arg(input);
    ops::run(job, &mut c, |_| {})?;
    let made = work.join(format!("in.{to}"));
    if !made.is_file() {
        return Err("LibreOffice couldn't convert it".into());
    }
    Ok(made)
}

static WORK: AtomicU64 = AtomicU64::new(0);

/// a hidden work folder in `dest`, removed when it goes out of use
struct WorkDir(PathBuf);

impl WorkDir {
    fn new(dest: &Path) -> Result<WorkDir, String> {
        let p = dest.join(format!(".strata-work-{}-{}", std::process::id(), WORK.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&p).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => "You aren't allowed to write in this folder".to_string(),
            _ => format!("Couldn't work in this folder: {e}"),
        })?;
        Ok(WorkDir(p))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// a finished result given its name in `dest` (one nothing has yet)
fn keep(made: &Path, dest: &Path, name: &str) -> Result<PathBuf, String> {
    let to = util::unique(dest, name);
    std::fs::rename(made, &to).map_err(|e| format!("Couldn't save “{name}”: {e}"))?;
    Ok(to)
}

/// one file converted; the result's path. `base`: where this file's share of the job's bar starts
fn convert_one(job: &Job, base: u64, src: &Path, target: &Target, quality: u8, dest: &Path) -> Result<PathBuf, String> {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    job.note(&name);
    let (stem, _) = util::split_ext(&name);
    let from = ext_of(&name);
    let to = target.ext.as_str();
    let final_name = format!("{stem}.{to}");
    if let How::Custom(cmd) = &target.how {
        // (your own command gets the real names: a work folder first, so a half-made file never shows)
        let work = WorkDir::new(dest)?;
        let out = work.0.join(&final_name);
        let words: Vec<String> = cmd.iter().map(|w| w.replace("{in}", &src.to_string_lossy()).replace("{out}", &out.to_string_lossy())).collect();
        let mut c = Command::new(&words[0]);
        c.args(&words[1..]).current_dir(src.parent().unwrap_or(Path::new("/")));
        ops::run(job, &mut c, |_| {})?;
        if !out.exists() {
            return Err(format!("“{}” made nothing", words[0]));
        }
        return keep(&out, dest, &final_name);
    }
    let work = WorkDir::new(dest)?;
    // (the tool sees in.<ending>: a link to the file, whatever the file is called)
    let input = work.0.join(if from.is_empty() { "in".to_string() } else { format!("in.{from}") });
    std::os::unix::fs::symlink(src, &input).map_err(|e| e.to_string())?;
    let out = work.0.join(format!("out.{to}"));
    match &target.how {
        How::Audio => {
            let cover = ["mp3", "flac", "m4a"].contains(&to) && mime::kind_of(mime::db().of_name(&name)) == Kind::Audio;
            let first = ffmpeg(job, base, &input, &audio_args(to, quality, cover), &out);
            if first.is_err() && cover && !job.stopped() {
                // (a cover picture the new format can't hold: the sound without it)
                let _ = std::fs::remove_file(&out);
                ffmpeg(job, base, &input, &audio_args(to, quality, false), &out)?;
            } else {
                first?;
            }
        }
        How::Video => ffmpeg(job, base, &input, &video_args(tools(), to, quality), &out)?,
        How::Image => image_convert(job, base, &input, &from, &out, to, quality)?,
        How::Document => {
            let made = document_convert(job, &work.0, &input, &from, to, src.parent().unwrap_or(Path::new("/")))?;
            return keep(&made, dest, &final_name);
        }
        How::PdfText => {
            let mut c = Command::new("pdftotext");
            c.arg("-layout").arg(&input).arg(&out);
            ops::run(job, &mut c, |_| {})?;
        }
        How::PdfPages => {
            let pages = work.0.join("pages");
            std::fs::create_dir(&pages).map_err(|e| e.to_string())?;
            let mut c = Command::new("pdftoppm");
            c.arg(if to == "jpg" { "-jpeg" } else { "-png" }).args(["-r", pick(quality, ["100", "150", "300"])]).arg(&input).arg(pages.join("page"));
            ops::run(job, &mut c, |_| {})?;
            let made: Vec<PathBuf> = std::fs::read_dir(&pages).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
            return match made.len() {
                0 => Err("The PDF has no pages".into()),
                1 => keep(&made[0], dest, &final_name),
                // (many pages: a folder of them)
                _ => keep(&pages, dest, &format!("{stem} ({to})")),
            };
        }
        How::Pack | How::Repack | How::Custom(_) => unreachable!(),
    }
    if !out.is_file() {
        return Err(format!("“{name}” couldn't be converted"));
    }
    keep(&out, dest, &final_name)
}

/// "./name": a name no tool can take for an option (-x) or a list (@x)
fn safe(name: &std::ffi::OsStr) -> std::ffi::OsString {
    let mut v = std::ffi::OsString::from("./");
    v.push(name);
    v
}

/// the things named (all in `cwd`) packed into the archive `out`
fn pack(job: &Job, cwd: &Path, names: &[std::ffi::OsString], out: &Path, ext: &str, quality: u8) -> Result<(), String> {
    let t = tools();
    let args: Vec<std::ffi::OsString> = names.iter().map(|n| safe(n)).collect();
    let percent = |line: &str| {
        if let Some(p) = line.split('%').next().and_then(|p| p.trim().parse::<u64>().ok()).filter(|_| line.contains('%')) {
            job.total.store(1000, Ordering::Relaxed);
            job.done.store(p.min(100) * 10, Ordering::Relaxed);
        }
    };
    let mut c;
    match ext {
        "zip" | "7z" if t.sevenz.is_some() => {
            c = Command::new(t.sevenz.unwrap());
            c.args(["a", if ext == "zip" { "-tzip" } else { "-t7z" }, pick(quality, ["-mx=1", "-mx=5", "-mx=9"]), "-bsp1", "-bso0", "-y"]).arg(out).args(&args);
        }
        "zip" if t.zip => {
            c = Command::new("zip");
            c.args(["-r", "-q", pick(quality, ["-1", "-6", "-9"])]).arg(out).args(&args);
        }
        "zip" => {
            c = Command::new("bsdtar");
            c.args(["--format", "zip", "-cf"]).arg(out).args(&args);
        }
        "rar" => {
            c = Command::new("rar");
            c.args(["a", "-r", "-idq", "-y", pick(quality, ["-m1", "-m3", "-m5"]), "--"]).arg(out).args(&args);
        }
        _ => {
            c = Command::new(t.tar.ok_or("needs tar")?);
            let flag = match ext {
                "tar.gz" => "--gzip",
                "tar.xz" => "--xz",
                "tar.zst" => "--zstd",
                "tar.bz2" => "--bzip2",
                _ => "--no-auto-compress",
            };
            c.arg(flag).arg("-cf").arg(out).args(&args);
        }
    }
    c.current_dir(cwd);
    ops::run(job, &mut c, percent)
}

/// an archive unpacked into the folder `into` (which exists and is empty)
fn unpack(job: &Job, archive: &Path, into: &Path) -> Result<(), String> {
    let t = tools();
    let name = archive.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = ext_of(&name);
    let tarred = ext.starts_with("tar") || ["tbz2", "txz", "tzst", "tbz"].contains(&ext.as_str());
    let percent = |line: &str| {
        if let Some(p) = line.split('%').next().and_then(|p| p.trim().parse::<u64>().ok()).filter(|_| line.contains('%')) {
            job.total.store(1000, Ordering::Relaxed);
            job.done.store(p.min(100) * 10, Ordering::Relaxed);
        }
    };
    let mut c;
    if tarred && t.tar.is_some() {
        c = Command::new(t.tar.unwrap());
        c.arg("-xf").arg(archive).arg("-C").arg(into);
    } else if ext == "rar" && t.unrar {
        c = Command::new("unrar");
        let mut d = into.as_os_str().to_os_string();
        d.push("/");
        c.args(["x", "-o+", "-idq", "-y", "-p-", "--"]).arg(archive).arg(d);
    // (p7zip 16.02, still some distros' "7z", follows a link the archive made a moment before
    // ("l" → your home, then "l/.bashrc"): unpacked with bsdtar instead, which refuses that)
    } else if let Some(z) = t.sevenz.filter(|z| !(old_p7zip(z) && util::has("bsdtar"))) {
        c = Command::new(z);
        let mut o = std::ffi::OsString::from("-o");
        o.push(into);
        c.args(["x", "-y", "-bsp1", "-bso0", "-p"]).arg(o).arg(archive);
    } else if ext == "zip" && t.unzip {
        c = Command::new("unzip");
        c.arg("-q").arg(archive).arg("-d").arg(into);
    } else if util::has("bsdtar") {
        c = Command::new("bsdtar");
        c.arg("-xf").arg(archive).arg("-C").arg(into);
    } else {
        return Err("Opening this archive needs 7z".into());
    }
    ops::run(job, &mut c, percent)
}

/// whether a 7z is the old p7zip (16.02 and before), asked once
fn old_p7zip(z: &str) -> bool {
    static SEEN: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, old)) = seen.iter().find(|(n, _)| n == z) {
        return *old;
    }
    let banner = Command::new(z).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase()).unwrap_or_default();
    let old = banner.contains("p7zip");
    seen.push((z.to_string(), old));
    old
}

fn archive_stem(name: &str) -> String {
    let (stem, _) = util::split_ext(name);
    if stem.is_empty() { "Archive".into() } else { stem.to_string() }
}

/// Archives unpacked beside themselves, each into a folder named after it (one thing inside:
/// that thing itself, no folder around it)
pub fn extract(ctx: &egui::Context, archives: Vec<PathBuf>, dest: PathBuf) -> JobRef {
    let n = archives.len();
    let title = if n == 1 { format!("Extracting “{}”", archives[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) } else { format!("Extracting {n} archives") };
    ops::spawn(title, ctx, move |job| {
        let mut made = Vec::new();
        for a in &archives {
            if job.stopped() {
                break;
            }
            let name = a.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            job.note(&name);
            job.total.store(0, Ordering::Relaxed);
            let work = WorkDir::new(&dest)?;
            let out = work.0.join("out");
            std::fs::create_dir(&out).map_err(|e| e.to_string())?;
            unpack(job, a, &out)?;
            let inside: Vec<PathBuf> = std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
            made.push(match inside.as_slice() {
                [] => return Err(format!("“{name}” is empty")),
                [one] => keep(one, &dest, &one.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())?,
                _ => keep(&out, &dest, &archive_stem(&name))?,
            });
        }
        *job.undo.lock().unwrap() = Some(ops::Undo::Made(made.clone()));
        *job.made.lock().unwrap() = made;
        Ok(())
    })
}

/// the name an archive of these things gets
fn pack_name(sources: &[PathBuf], dest: &Path, ext: &str) -> String {
    let stem = match sources {
        [one] => {
            let n = one.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if one.is_dir() { n } else { archive_stem(&n) }
        }
        _ => dest.file_name().map(|s| s.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Archive".into()),
    };
    format!("{stem}.{ext}")
}

/// The things chosen turned into `target`; the results go in `dest`.
pub fn start(ctx: &egui::Context, sources: Vec<PathBuf>, target: Target, quality: u8, dest: PathBuf) -> JobRef {
    let n = sources.len();
    let one = sources.first().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let title = match &target.how {
        How::Pack => format!("Making a {} archive", target.label),
        _ if n == 1 => format!("Converting “{one}” to {}", target.label),
        _ => format!("Converting {n} files to {}", target.label),
    };
    ops::spawn(title, ctx, move |job| {
        let mut made = Vec::new();
        let r = (|| -> Result<(), String> {
            match &target.how {
                How::Pack => {
                    let cwd = sources.first().and_then(|p| p.parent()).ok_or("Nothing chosen")?.to_path_buf();
                    let names: Vec<std::ffi::OsString> = sources.iter().filter_map(|p| p.file_name().map(|n| n.to_os_string())).collect();
                    let name = pack_name(&sources, &dest, &target.ext);
                    let work = WorkDir::new(&dest)?;
                    let out = work.0.join(format!("out.{}", target.ext));
                    pack(job, &cwd, &names, &out, &target.ext, quality)?;
                    made.push(keep(&out, &dest, &name)?);
                }
                How::Repack => {
                    for a in &sources {
                        job.check_stop()?;
                        let name = a.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        job.note(&name);
                        job.total.store(0, Ordering::Relaxed);
                        let work = WorkDir::new(&dest)?;
                        let inside = work.0.join("inside");
                        std::fs::create_dir(&inside).map_err(|e| e.to_string())?;
                        unpack(job, a, &inside)?;
                        let names: Vec<std::ffi::OsString> = std::fs::read_dir(&inside).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
                        if names.is_empty() {
                            return Err(format!("“{name}” is empty"));
                        }
                        let out = work.0.join(format!("out.{}", target.ext));
                        pack(job, &inside, &names, &out, &target.ext, quality)?;
                        made.push(keep(&out, &dest, &format!("{}.{}", archive_stem(&name), target.ext))?);
                    }
                }
                _ => {
                    job.total.store(n as u64 * 1000, Ordering::Relaxed);
                    for (i, src) in sources.iter().enumerate() {
                        job.check_stop()?;
                        let base = i as u64 * 1000;
                        job.done.store(base, Ordering::Relaxed);
                        made.push(convert_one(job, base, src, &target, quality, &dest)?);
                        job.done.store(base + 1000, Ordering::Relaxed);
                    }
                }
            }
            Ok(())
        })();
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::Made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    })
}

/// how many files of each kind these folders hold (looked through to the bottom; stops at 20000)
pub fn scan_inside(folders: &[PathBuf]) -> Vec<(Kind, usize, Vec<String>)> {
    let mut found: Vec<(Kind, usize, Vec<String>)> = Vec::new();
    let mut budget = 20_000usize;
    fn walk(dir: &Path, found: &mut Vec<(Kind, usize, Vec<String>)>, budget: &mut usize) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if *budget == 0 {
                return;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                walk(&e.path(), found, budget);
            } else if ft.is_file() {
                *budget -= 1;
                let name = e.file_name().to_string_lossy().into_owned();
                let kind = mime::kind_of(mime::db().of_name(&name));
                let kind = if kind == Kind::Text { Kind::Document } else { kind };
                if !matches!(kind, Kind::Audio | Kind::Video | Kind::Image | Kind::Document) {
                    continue;
                }
                let ext = ext_of(&name);
                match found.iter_mut().find(|f| f.0 == kind) {
                    Some(f) => {
                        f.1 += 1;
                        if !f.2.contains(&ext) {
                            f.2.push(ext);
                        }
                    }
                    None => found.push((kind, 1, vec![ext])),
                }
            }
        }
    }
    for f in folders {
        walk(f, &mut found, &mut budget);
    }
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found
}

/// The files of one kind inside these folders converted, into a new folder beside each
/// ("Album (mp3)") laid out the same way; with `rest`, the other files (covers, notes) come along.
pub fn start_inside(ctx: &egui::Context, folders: Vec<PathBuf>, kind: Kind, target: Target, quality: u8, rest: bool) -> JobRef {
    ops::spawn(format!("Converting what is inside to {}", target.label), ctx, move |job| {
        fn gather(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                let r = rel.join(e.file_name());
                if ft.is_dir() {
                    gather(&e.path(), &r, out);
                } else if ft.is_file() {
                    out.push(r);
                }
            }
        }
        let is_kind = |name: &str| {
            let k = mime::kind_of(mime::db().of_name(name));
            (if k == Kind::Text { Kind::Document } else { k }) == kind
        };
        let mut plans = Vec::new();
        let mut count = 0u64;
        for f in &folders {
            let mut files = Vec::new();
            gather(f, Path::new(""), &mut files);
            files.sort();
            count += files.iter().filter(|r| is_kind(&r.to_string_lossy())).count() as u64;
            plans.push((f.clone(), files));
        }
        if count == 0 {
            return Err("Nothing inside to convert".into());
        }
        job.total.store(count * 1000, Ordering::Relaxed);
        let mut made = Vec::new();
        let mut at = 0u64;
        let r = (|| -> Result<(), String> {
            for (folder, files) in &plans {
                let parent = folder.parent().ok_or("No folder")?;
                let name = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let root = util::unique(parent, &format!("{name} ({})", target.ext));
                std::fs::create_dir(&root).map_err(|e| format!("Couldn't make “{}”: {e}", root.display()))?;
                made.push(root.clone());
                for rel in files {
                    job.check_stop()?;
                    let dest = root.join(rel.parent().unwrap_or(Path::new("")));
                    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                    let src = folder.join(rel);
                    if is_kind(&rel.to_string_lossy()) {
                        job.done.store(at * 1000, Ordering::Relaxed);
                        convert_one(job, at * 1000, &src, &target, quality, &dest)?;
                        at += 1;
                        job.done.store(at * 1000, Ordering::Relaxed);
                    } else if rest {
                        if let Some(n) = rel.file_name() {
                            let _ = std::fs::copy(&src, dest.join(n));
                        }
                    }
                }
            }
            Ok(())
        })();
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::Made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("strata-conv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait(j: &JobRef) -> Option<String> {
        for _ in 0..12000 {
            if j.finished.load(Ordering::SeqCst) {
                return j.error.lock().unwrap().clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the job never ended");
    }

    fn entry(p: &Path) -> Entry {
        crate::dir::entry_of(p).unwrap()
    }

    fn magic(p: &Path, n: usize) -> Vec<u8> {
        let b = std::fs::read(p).unwrap();
        b[..n.min(b.len())].to_vec()
    }

    fn of<'a>(v: &'a [Target], ext: &str, how: &How) -> &'a Target {
        v.iter().find(|t| t.ext == ext && t.how == *how).unwrap_or_else(|| panic!("no {ext} target"))
    }

    #[test]
    fn what_is_offered_depends_on_what_is_chosen() {
        let d = scratch("offer");
        for n in ["a.flac", "b.mp3", "v.mkv", "p.png", "doc.odt", "x.zip", "book.pdf"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        std::fs::create_dir(d.join("folder")).unwrap();
        let exts = |v: &[Target], g: Group| -> Vec<String> { v.iter().filter(|t| t.group == g).map(|t| t.ext.clone()).collect() };
        let audio = targets_for(&[entry(&d.join("a.flac")), entry(&d.join("b.mp3"))]);
        assert_eq!(exts(&audio, Group::Audio), ["mp3", "flac", "ogg", "opus", "m4a", "wav"]);
        assert!(exts(&audio, Group::Compress).contains(&"zip".to_string()));
        // one flac alone: not offered flac again
        assert!(!exts(&targets_for(&[entry(&d.join("a.flac"))]), Group::Audio).contains(&"flac".to_string()));
        let video = targets_for(&[entry(&d.join("v.mkv"))]);
        assert!(exts(&video, Group::Video).contains(&"mp4".to_string()) && !exts(&video, Group::Video).contains(&"mkv".to_string()));
        assert!(exts(&video, Group::Audio).contains(&"mp3".to_string()), "a video's sound can be taken out");
        // sound and a picture together: only archives
        let mixed = targets_for(&[entry(&d.join("a.flac")), entry(&d.join("p.png"))]);
        assert!(mixed.iter().all(|t| t.group == Group::Compress));
        // a folder: archives
        assert!(targets_for(&[entry(&d.join("folder"))]).iter().all(|t| t.how == How::Pack));
        // an archive: into other archives, not packed again
        let arch = targets_for(&[entry(&d.join("x.zip"))]);
        assert!(arch.iter().all(|t| t.how == How::Repack) && !exts(&arch, Group::Compress).contains(&"zip".to_string()));
        assert!(targets_for(&[entry(&d.join("book.pdf"))]).iter().any(|t| t.how == How::PdfPages));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pictures_convert_with_no_tools_at_all() {
        let d = scratch("img");
        let mut img = image::RgbaImage::new(40, 30);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([x as u8 * 6, 80, 200, if x < 20 { 255 } else { 120 }]);
        }
        img.save(d.join("in.png")).unwrap();
        for (ext, sig) in [("jpg", &[0xFFu8, 0xD8][..]), ("webp", b"RIFF"), ("bmp", b"BM"), ("gif", b"GIF8"), ("tiff", b"II"), ("ico", &[0, 0, 1, 0])] {
            let out = d.join(format!("out.{ext}"));
            save_image(load_image(&d.join("in.png"), 1).unwrap(), &out, ext, 1).unwrap();
            assert_eq!(magic(&out, sig.len()), sig, "{ext}");
        }
        std::fs::write(d.join("v.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#f00"/></svg>"##).unwrap();
        let svg = load_image(&d.join("v.svg"), 1).unwrap();
        assert_eq!((svg.width(), svg.height()), (40, 20), "an SVG is drawn at twice its size");
        assert_eq!(svg.to_rgba8().get_pixel(5, 5).0, [255, 0, 0, 255]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn odd_names_are_never_misread_and_nothing_is_written_over() {
        let d = scratch("names");
        let ctx = egui::Context::default();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 200, 30, 255])).save(d.join("plain.png")).unwrap();
        let odd = d.join("-50% @list [0] $x:y.png");
        std::fs::copy(d.join("plain.png"), &odd).unwrap();
        std::fs::write(d.join("-50% @list [0] $x:y.jpg"), "already here").unwrap();
        let t = of(&targets_for(&[entry(&odd)]), "jpg", &How::Image).clone();
        let j = start(&ctx, vec![odd.clone()], t, 1, d.clone());
        assert_eq!(wait(&j), None);
        let made = j.made.lock().unwrap().clone();
        assert_eq!(made, vec![d.join("-50% @list [0] $x:y (1).jpg")]);
        assert_eq!(magic(&made[0], 2), [0xFF, 0xD8]);
        assert_eq!(std::fs::read_to_string(d.join("-50% @list [0] $x:y.jpg")).unwrap(), "already here");
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".strata-work")), "the work folder is gone");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sound_and_video_convert() {
        let t = tools();
        if !t.ffmpeg || !t.encoders.contains("libmp3lame") {
            return;
        }
        let d = scratch("av");
        let ctx = egui::Context::default();
        let ok = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-metadata", "title=Test Tone"]).arg(d.join("tone.wav")).status().unwrap().success();
        assert!(ok);
        let src = d.join("tone.wav");
        let all = targets_for(&[entry(&src)]);
        for (ext, sig, at) in [("mp3", &b"ID3"[..], 0usize), ("flac", b"fLaC", 0), ("ogg", b"OggS", 0), ("opus", b"OggS", 0), ("m4a", b"ftyp", 4)] {
            let tg = of(&all, ext, &How::Audio);
            if tg.missing.is_some() {
                continue;
            }
            let j = start(&ctx, vec![src.clone()], tg.clone(), 1, d.clone());
            assert_eq!(wait(&j), None, "{ext}");
            let out = d.join(format!("tone.{ext}"));
            assert_eq!(&magic(&out, at + sig.len())[at..], sig, "{ext}");
            assert_eq!(j.done.load(Ordering::Relaxed), 1000);
        }
        // a video, then its sound taken out, then a GIF of it
        if t.encoders.contains("libx264") {
            let ok = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=2", "-f", "lavfi", "-i", "sine=duration=2", "-shortest", "-c:v", "libx264", "-c:a", "aac"]).arg(d.join("clip.mkv")).status().unwrap().success();
            assert!(ok);
            let clip = d.join("clip.mkv");
            let v = targets_for(&[entry(&clip)]);
            for (ext, how) in [("mp4", How::Video), ("gif", How::Video), ("mp3", How::Audio)] {
                let j = start(&ctx, vec![clip.clone()], of(&v, ext, &how).clone(), 0, d.clone());
                assert_eq!(wait(&j), None, "{ext}");
                assert!(std::fs::metadata(d.join(format!("clip.{ext}"))).unwrap().len() > 200, "{ext}");
            }
            assert_eq!(&magic(&d.join("clip.mp4"), 8)[4..], b"ftyp");
            assert_eq!(magic(&d.join("clip.gif"), 4), b"GIF8");
        }
        // a playlist dressed as a song is not followed to the files it names
        std::fs::write(d.join("list.mp3"), format!("#EXTM3U\n#EXTINF:1,\n{}\n", src.display())).unwrap();
        let j = start(&ctx, vec![d.join("list.mp3")], of(&targets_for(&[entry(&d.join("list.mp3"))]), "flac", &How::Audio).clone(), 1, d.clone());
        assert!(wait(&j).is_some());
        assert!(!d.join("list.flac").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn archives_pack_unpack_and_change_kind() {
        let t = tools();
        let d = scratch("arch");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("album/disc 1")).unwrap();
        std::fs::write(d.join("album/disc 1/a.txt"), "aaa").unwrap();
        std::fs::write(d.join("album/-odd @name.txt"), "odd").unwrap();
        std::fs::write(d.join("solo.txt"), "solo").unwrap();
        let chosen = [entry(&d.join("album")), entry(&d.join("solo.txt"))];
        let all = targets_for(&chosen);
        let srcs = vec![d.join("album"), d.join("solo.txt")];
        let name = d.file_name().unwrap().to_string_lossy().into_owned();
        for ext in ["zip", "7z", "tar.gz", "tar.xz", "tar.zst"] {
            let tg = of(&all, ext, &How::Pack);
            if tg.missing.is_some() {
                continue;
            }
            let j = start(&ctx, srcs.clone(), tg.clone(), 1, d.clone());
            assert_eq!(wait(&j), None, "{ext}");
            let arc = d.join(format!("{name}.{ext}"));
            assert!(arc.is_file(), "{ext}");
            // and back out, into a folder of its own
            let out = d.join(format!("out-{ext}"));
            std::fs::create_dir(&out).unwrap();
            let j = extract(&ctx, vec![arc.clone()], out.clone());
            assert_eq!(wait(&j), None, "extract {ext}");
            let root = out.join(&name);
            assert_eq!(std::fs::read_to_string(root.join("album/disc 1/a.txt")).unwrap(), "aaa", "{ext}");
            assert_eq!(std::fs::read_to_string(root.join("album/-odd @name.txt")).unwrap(), "odd", "{ext}");
            assert_eq!(std::fs::read_to_string(root.join("solo.txt")).unwrap(), "solo", "{ext}");
        }
        // one thing chosen: named after it; one thing inside: no folder around it
        if t.tar.is_some() {
            let one = targets_for(&[entry(&d.join("solo.txt"))]);
            let j = start(&ctx, vec![d.join("solo.txt")], of(&one, "tar.gz", &How::Pack).clone(), 1, d.clone());
            assert_eq!(wait(&j), None);
            let out = d.join("single");
            std::fs::create_dir(&out).unwrap();
            assert_eq!(wait(&extract(&ctx, vec![d.join("solo.tar.gz")], out.clone())), None);
            assert_eq!(std::fs::read_to_string(out.join("solo.txt")).unwrap(), "solo");
            // a tar.gz into a zip
            if pack_missing(t, "zip").is_none() {
                let re = targets_for(&[entry(&d.join("solo.tar.gz"))]);
                let j = start(&ctx, vec![d.join("solo.tar.gz")], of(&re, "zip", &How::Repack).clone(), 1, out.clone());
                assert_eq!(wait(&j), None);
                assert_eq!(magic(&out.join("solo.zip"), 2), b"PK");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_of_music_becomes_a_folder_of_another_format() {
        let t = tools();
        if !t.ffmpeg || !t.encoders.contains("flac") {
            return;
        }
        let d = scratch("inside");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("Album/CD2")).unwrap();
        for p in ["Album/one.wav", "Album/CD2/two.wav"] {
            assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=duration=1"]).arg(d.join(p)).status().unwrap().success());
        }
        std::fs::write(d.join("Album/cover.txt"), "cover").unwrap();
        let found = scan_inside(&[d.join("Album")]);
        let audio = found.iter().find(|f| f.0 == Kind::Audio).unwrap();
        assert_eq!((audio.1, audio.2.clone()), (2, vec!["wav".to_string()]));
        let tg = of(&targets_of_kind(Kind::Audio, &audio.2), "flac", &How::Audio).clone();
        let j = start_inside(&ctx, vec![d.join("Album")], Kind::Audio, tg, 1, true);
        assert_eq!(wait(&j), None);
        assert_eq!(magic(&d.join("Album (flac)/one.flac"), 4), b"fLaC");
        assert_eq!(magic(&d.join("Album (flac)/CD2/two.flac"), 4), b"fLaC");
        assert_eq!(std::fs::read_to_string(d.join("Album (flac)/cover.txt")).unwrap(), "cover");
        assert!(d.join("Album/one.wav").exists(), "the originals stay");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn your_own_converters() {
        let d = scratch("custom");
        let ctx = egui::Context::default();
        std::fs::write(d.join("note.txt"), "hello").unwrap();
        let tg = target("Shout", "up", Group::Custom, How::Custom(vec!["sh".into(), "-c".into(), "tr a-z A-Z < \"$1\" > \"$2\"".into(), "sh".into(), "{in}".into(), "{out}".into()]), None);
        let j = start(&ctx, vec![d.join("note.txt")], tg, 1, d.clone());
        assert_eq!(wait(&j), None);
        assert_eq!(std::fs::read_to_string(d.join("note.up")).unwrap(), "HELLO");
        let _ = std::fs::remove_dir_all(&d);
    }
}
