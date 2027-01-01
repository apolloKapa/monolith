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
use crate::i18n::{tr, trf};

pub struct Tools {
    pub ffmpeg: bool,
    pub ffprobe: bool,
    pub encoders: HashSet<String>,
    pub sevenz: Option<&'static str>,
    pub zip: bool,
    pub unzip: bool,
    pub tar: Option<&'static str>,
    pub magick: Option<&'static str>,
    pub office: Option<&'static str>,
    pub pandoc: bool,
    pub pdftoppm: bool,
    pub pdftotext: bool,
    pub potrace: bool,
    /// Calibre's e-book converter
    pub calibre: bool,
    pub python: bool,
    /// Python's YAML, fontTools and brotli (WOFF2) modules
    pub pyyaml: bool,
    pub fonttools: bool,
    pub brotli: bool,
    pub jpegtran: bool,
    /// tesseract, and the languages it reads ("eng", "spa"…)
    pub tesseract: bool,
    pub ocr_langs: Vec<String>,
    pub pdfunite: bool,
    pub pdfseparate: bool,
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
                        if flags.len() == 6 && flags.starts_with(['V', 'A', 'S']) {
                            encoders.insert(name.to_string());
                        }
                    }
                }
            }
        }
        // (which Python modules are there, asked once)
        let python = util::has("python3");
        let mods: Vec<bool> = if python {
            Command::new("python3")
                .args(["-I", "-c", "import importlib.util as u\nprint(*[u.find_spec(m) is not None for m in ('yaml', 'fontTools', 'brotli')])"]) // (not words)
                .stderr(std::process::Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().map(|w| w == "True").collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let ocr_langs: Vec<String> = if util::has("tesseract") {
            Command::new("tesseract")
                .arg("--list-langs")
                .stderr(std::process::Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && l != "osd").collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Tools {
            ffmpeg,
            ffprobe: util::has("ffprobe"),
            encoders,
            sevenz: first(&["7zz", "7z", "7za"]), // (not words)
            zip: util::has("zip"),
            unzip: util::has("unzip"),
            tar: first(&["tar", "bsdtar"]),
            magick: first(&["magick", "convert"]),
            office: first(&["libreoffice", "soffice"]),
            pandoc: util::has("pandoc"),
            pdftoppm: util::has("pdftoppm"),
            pdftotext: util::has("pdftotext"),
            potrace: util::has("potrace"),
            calibre: util::has("ebook-convert"),
            python,
            pyyaml: mods.first() == Some(&true),
            fonttools: mods.get(1) == Some(&true),
            brotli: mods.get(2) == Some(&true),
            jpegtran: util::has("jpegtran"),
            tesseract: !ocr_langs.is_empty(),
            ocr_langs,
            pdfunite: util::has("pdfunite"),
            pdfseparate: util::has("pdfseparate"),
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
    Subtitles,
    Data,
    Ebook,
    Font,
    Compress,
    /// changes to the file itself (or a changed copy): the Edit menu
    Edit,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Custom => tr("Yours"),
            Group::Audio => tr("Sound"),
            Group::Video => tr("Video"),
            Group::Image => tr("Picture"),
            Group::Document => tr("Document"),
            Group::Subtitles => tr("Subtitles"),
            Group::Data => tr("Data"),
            Group::Ebook => tr("E-book"),
            Group::Font => tr("Font"),
            Group::Compress => tr("Archive"),
            Group::Edit => tr("Edit"),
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
    /// a song as a video: on its cover art, a waveform, a visualiser
    SongVideo(Look),
    /// a video made small enough to send (under 10 MB)
    Small,
    AnimWebp,
    /// a picture from the middle of a video
    Still,
    /// sixteen pictures from through a video, in a grid
    Sheet,
    /// a picture for every second of a video, in a folder
    Seconds,
    /// a video's own subtitles taken out
    SubsOut,
    /// subtitles into another subtitle format
    Subs,
    /// JSON, YAML, TOML, CSV into each other
    Data,
    Ebook,
    Font,
    /// a picture traced into an SVG's shapes
    Trace,
    /// a picture drawn in letters
    TextArt,
    /// every picture chosen into one file
    Together(Join),
    /// the words in a picture or a scanned PDF, read (tesseract)
    Ocr,
    /// every PDF chosen into one, in order
    MergePdf,
    /// a PDF for each page, in a folder
    SplitPdf,
    /// Edit: a picture turned a quarter, right (true) or left, in place
    Turn(bool),
    /// Edit: where it was taken, the camera, the date and the rest taken out of it, in place
    Clean,
    /// Edit: a photo made small enough to send (a JPG beside it)
    Shrink,
    /// Edit: a song or video cut to (from, to) seconds (a copy beside it)
    Trim(f64, f64),
    /// Edit: its loudness evened out, to what streaming apps play at (a copy beside it)
    Even,
    /// Compress: made smaller, or to fit a size (smaller.rs)
    Smaller(crate::smaller::Want),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Cover,
    Wave,
    Visual,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Pdf,
    Slides,
}

impl How {
    /// what to know before picking it: how long the slow ones take, what a result is like
    pub fn note(&self) -> Option<&'static str> {
        Some(match self {
            How::SongVideo(Look::Cover) => tr("Quick: a few seconds for a song"),
            How::SongVideo(_) => tr("Slow: every frame is drawn, about a quarter of the song's length (a 3-minute song: about 45 s, 70 MB)"),
            How::Small => tr("Takes about as long as the video plays, at most: it goes through it twice to land just under 10 MB"),
            How::Together(Join::Slides) => tr("3 seconds a picture, fading into the next"),
            How::Seconds => tr("A long video makes a lot of pictures: an hour is 3,600"),
            How::Ocr => tr("Reads the words in it (tesseract); a scanned PDF page by page"),
            _ => return None,
        })
    }

    /// only the format changes (nothing made from it): a file isn't turned into what it is already
    /// changes the file itself (the old one goes to the trash, Undo brings it back)
    pub fn in_place(&self) -> bool {
        matches!(self, How::Turn(_) | How::Clean)
    }

    fn plain(&self) -> bool {
        matches!(self, How::Audio | How::Video | How::Image | How::Document | How::Subs | How::Data | How::Ebook | How::Font | How::Repack)
    }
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
        Some(tr("needs ffmpeg").into())
    } else if !encoder.is_empty() && !t.encoders.contains(encoder) {
        Some(trf("this ffmpeg has no {}", &[&encoder]))
    } else {
        None
    }
}

fn audio_targets(t: &Tools) -> Vec<Target> {
    [("MP3", "mp3", "libmp3lame"), ("FLAC", "flac", "flac"), ("OGG", "ogg", "libvorbis"), (tr("Opus"), "opus", "libopus"), ("M4A", "m4a", "aac"), ("WAV", "wav", "pcm_s16le"), ("AIFF", "aiff", "pcm_s16be")]
        .into_iter()
        .map(|(l, e, enc)| target(l, e, Group::Audio, How::Audio, need_ffmpeg(t, enc)))
        .collect()
}

pub fn h264(t: &Tools) -> &'static str {
    if t.encoders.contains("libx264") { "libx264" } else if t.encoders.contains("libopenh264") { "libopenh264" } else { "mpeg4" }
}

fn video_targets(t: &Tools) -> Vec<Target> {
    [("MP4", "mp4", h264(t)), ("MKV", "mkv", ""), ("WebM", "webm", "libvpx-vp9"), ("MOV", "mov", h264(t)), ("AVI", "avi", "mpeg4"), ("GIF", "gif", "gif")]
        .into_iter()
        .map(|(l, e, enc)| target(l, e, Group::Video, How::Video, need_ffmpeg(t, enc)))
        .collect()
}

/// a song as a video, for a site that takes only videos (YouTube, a story, a chat)
fn song_video_targets(t: &Tools) -> Vec<Target> {
    let m = need_ffmpeg(t, h264(t));
    vec![
        target(tr("MP4 on its cover art"), "mp4", Group::Video, How::SongVideo(Look::Cover), m.clone()),
        target(tr("MP4 with a waveform"), "mp4", Group::Video, How::SongVideo(Look::Wave), m.clone()),
        target(tr("MP4 with a visualiser"), "mp4", Group::Video, How::SongVideo(Look::Visual), m),
    ]
}

/// what more a video can become: small enough to send, an animation, pictures, its subtitles
fn video_more_targets(t: &Tools) -> Vec<Target> {
    let small = if !t.ffprobe { Some(tr("needs ffprobe").to_string()) } else if t.ffmpeg && !t.encoders.contains("libx264") { Some(trf("this ffmpeg has no {}", &[&"libx264"])) } else { need_ffmpeg(t, "") };
    vec![
        target(tr("MP4 under 10 MB"), "mp4", Group::Video, How::Small, small),
        target(tr("Animated WebP"), "webp", Group::Video, How::AnimWebp, need_ffmpeg(t, "libwebp_anim")),
        target(tr("Picture from the middle (PNG)"), "png", Group::Image, How::Still, need_ffmpeg(t, "png")),
        target(tr("Contact sheet (JPG)"), "jpg", Group::Image, How::Sheet, need_ffmpeg(t, "mjpeg")),
        target(tr("A picture every second (JPG)"), "jpg", Group::Image, How::Seconds, need_ffmpeg(t, "mjpeg")),
        target(tr("Its subtitles (SRT)"), "srt", Group::Subtitles, How::SubsOut, need_ffmpeg(t, "srt")),
    ]
}

/// a picture traced into shapes, or drawn in letters
fn picture_more_targets(t: &Tools) -> Vec<Target> {
    vec![
        target(tr("SVG (traced)"), "svg", Group::Image, How::Trace, (!t.potrace).then(|| tr("needs potrace").to_string())),
        target(tr("Text art (TXT)"), "txt", Group::Image, How::TextArt, None),
        ocr_target(t, tr("Text in it (OCR)")),
    ]
}

/// the words read out of it (pictures, scanned PDFs)
fn ocr_target(t: &Tools, label: &str) -> Target {
    target(label, "txt", Group::Document, How::Ocr, (!t.tesseract).then(|| tr("needs tesseract (and its language data)").to_string()))
}

/// what the Edit menu offers for these (empty: no Edit menu)
pub fn edits_for(entries: &[Entry]) -> Vec<Target> {
    let t = tools();
    let mut out = Vec::new();
    if entries.is_empty() || entries.iter().any(|e| e.is_dir || e.origin.is_some()) {
        return out;
    }
    let exts: Vec<String> = entries.iter().map(|e| ext_of(&e.name)).collect();
    let kind = entries[0].kind;
    if !entries.iter().all(|e| e.kind == kind) {
        return out;
    }
    let all_in = |set: &[&str]| exts.iter().all(|e| set.contains(&e.as_str()));
    match kind {
        Kind::Image if all_in(&["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"]) => {
            out.push(target(tr("Turn left"), "", Group::Edit, How::Turn(false), None));
            out.push(target(tr("Turn right"), "", Group::Edit, How::Turn(true), None));
            if all_in(&["jpg", "jpeg", "png", "webp"]) {
                out.push(target(tr("Remove location and camera info"), "", Group::Edit, How::Clean, None));
            }
            out.push(target(tr("Smaller, to send (JPG)"), "jpg", Group::Edit, How::Shrink, None));
        }
        Kind::Audio | Kind::Video => {
            let m = need_ffmpeg(t, "");
            if entries.len() == 1 {
                out.push(target(tr("Trim…"), "", Group::Edit, How::Trim(0.0, 0.0), m.clone()));
            }
            out.push(target(tr("Even out the loudness"), "", Group::Edit, How::Even, m.clone()));
            out.push(target(tr("Remove its info (title, location, dates)"), "", Group::Edit, How::Clean, m));
        }
        _ => {}
    }
    out
}

/// several pictures into one file
fn together_targets(t: &Tools) -> Vec<Target> {
    vec![
        target(tr("One PDF of them all"), "pdf", Group::Image, How::Together(Join::Pdf), None),
        target(tr("Slideshow (MP4)"), "mp4", Group::Video, How::Together(Join::Slides), need_ffmpeg(t, h264(t))),
    ]
}

const SUBS: &[&str] = &["srt", "vtt", "ass", "ssa"];
const DATA: &[&str] = &["json", "yaml", "toml"];
const EBOOKS: &[&str] = &["epub", "mobi", "azw3", "azw", "fb2"];
const FONTS: &[&str] = &["ttf", "otf", "woff", "woff2"];

fn subtitle_targets(t: &Tools) -> Vec<Target> {
    [("SRT", "srt"), ("WebVTT", "vtt"), ("ASS", "ass")].into_iter().map(|(l, e)| target(l, e, Group::Subtitles, How::Subs, need_ffmpeg(t, ""))).collect()
}

fn data_targets(t: &Tools, from: &[String]) -> Vec<Target> {
    let mut list = vec![("JSON", "json"), ("YAML", "yaml")];
    // (a table from records: not from a table, nor from TOML, which is never a list at the top)
    if from.iter().all(|f| f == "json" || f == "yaml") {
        list.push(("CSV", "csv"));
    }
    list.into_iter()
        .map(|(l, e)| {
            let yaml = e == "yaml" || from.iter().any(|f| f == "yaml");
            let why = if !t.python { Some(tr("needs Python").to_string()) } else if yaml && !t.pyyaml { Some(tr("needs PyYAML").into()) } else { None };
            target(l, e, Group::Data, How::Data, why)
        })
        .collect()
}

fn ebook_targets(t: &Tools) -> Vec<Target> {
    [("EPUB", "epub"), (tr("MOBI (Kindle)"), "mobi"), (tr("AZW3 (Kindle)"), "azw3"), ("PDF", "pdf")]
        .into_iter()
        .map(|(l, e)| target(l, e, Group::Ebook, How::Ebook, (!t.calibre).then(|| tr("needs Calibre (ebook-convert)").to_string())))
        .collect()
}

fn font_targets(t: &Tools) -> Vec<Target> {
    [("TTF", "ttf"), ("OTF", "otf"), ("WOFF", "woff"), (tr("WOFF2 (web)"), "woff2")]
        .into_iter()
        .map(|(l, e)| {
            let why = if !t.python || !t.fonttools { Some(tr("needs fontTools (python-fonttools)").to_string()) } else if e == "woff2" && !t.brotli { Some(tr("needs brotli for Python").into()) } else { None };
            target(l, e, Group::Font, How::Font, why)
        })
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
            target(l, e, Group::Image, How::Image, (!ok).then(|| tr("needs ImageMagick").to_string()))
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
        vec![("PDF", "pdf"), ("DOCX", "docx"), ("ODT", "odt"), (tr("Text"), "txt"), ("HTML", "html"), (tr("Markdown"), "md"), ("EPUB", "epub")]
    };
    list.into_iter()
        .map(|(l, e)| {
            let ok = from.iter().all(|f| document_tool(t, f, e).is_some());
            let why = if ["md", "epub"].contains(&e) { tr("needs pandoc") } else { tr("needs LibreOffice") };
            target(l, e, Group::Document, How::Document, (!ok).then(|| why.to_string()))
        })
        .collect()
}

fn pdf_targets(t: &Tools) -> Vec<Target> {
    let pages = (!t.pdftoppm).then(|| tr("needs poppler (pdftoppm)").to_string());
    vec![
        target(tr("PNG pages"), "png", Group::Image, How::PdfPages, pages.clone()),
        target(tr("JPG pages"), "jpg", Group::Image, How::PdfPages, pages),
        target(tr("Text"), "txt", Group::Document, How::PdfText, (!t.pdftotext).then(|| tr("needs poppler (pdftotext)").to_string())),
        ocr_target(t, tr("Text, read from the scan (OCR)")),
        target(tr("A PDF for each page"), "pdf", Group::Document, How::SplitPdf, (!t.pdfseparate).then(|| tr("needs poppler (pdfseparate)").to_string())),
    ]
}

const ARCHIVE_KINDS: &[(&str, &str)] = &[("ZIP", "zip"), ("7z", "7z"), ("tar.gz", "tar.gz"), ("tar.xz", "tar.xz"), ("tar.zst", "tar.zst"), ("RAR", "rar")];

fn pack_missing(t: &Tools, ext: &str) -> Option<String> {
    match ext {
        "zip" => (t.sevenz.is_none() && !t.zip && t.tar != Some("bsdtar") && !util::has("bsdtar")).then(|| tr("needs 7z or zip").to_string()),
        "7z" => t.sevenz.is_none().then(|| tr("needs 7z").to_string()),
        // (looked for now: installed since Strata started, it's there without starting it again (#82))
        "rar" => (!crate::rar::here()).then(crate::rar::missing),
        _ => t.tar.is_none().then(|| tr("needs tar").to_string()),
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

pub fn ext_of(name: &str) -> String {
    let e = util::split_ext(name).1.to_lowercase();
    match e.as_str() {
        "jpeg" | "jpe" => "jpg".into(),
        "tif" => "tiff".into(),
        "tgz" => "tar.gz".into(),
        "yml" => "yaml".into(),
        _ => e,
    }
}

/// the targets files of one kind can become (`from`: their endings)
pub fn targets_of_kind(kind: Kind, from: &[String]) -> Vec<Target> {
    let t = tools();
    match kind {
        Kind::Audio => audio_targets(t).into_iter().chain(song_video_targets(t)).collect(),
        Kind::Video => video_targets(t).into_iter().chain(video_more_targets(t)).chain(audio_targets(t)).collect(),
        Kind::Image => {
            let mut v = image_targets(t, from);
            v.extend(picture_more_targets(t).into_iter().filter(|x| !(x.how == How::Trace && from.iter().all(|f| f == "svg"))));
            if from.iter().all(|f| f == "gif") {
                v.extend(video_targets(t).into_iter().filter(|x| ["mp4", "webm"].contains(&x.ext.as_str())));
                v.push(target(tr("Animated WebP"), "webp", Group::Video, How::AnimWebp, need_ffmpeg(t, "libwebp_anim")));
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
        let all_in = |set: &[&str]| exts.iter().all(|e| set.contains(&e.as_str()));
        // (kinds of file known by their ending: subtitles, data, fonts are "text" or nothing to
        // the file-type database, and were offered documents or nothing)
        if all_in(SUBS) {
            out.extend(subtitle_targets(t));
        } else if all_in(FONTS) {
            out.extend(font_targets(t));
        } else if all_in(DATA) {
            out.extend(data_targets(t, &exts));
        } else {
            if all_in(EBOOKS) {
                out.extend(ebook_targets(t));
            }
            if same {
                out.extend(targets_of_kind(kind, &exts));
            }
            if all_in(&["csv"]) {
                out.extend(data_targets(t, &exts));
            }
            if same && kind == Kind::Image && entries.len() > 1 {
                out.extend(together_targets(t));
            }
            if all_in(&["pdf"]) && entries.len() > 1 {
                out.push(target(tr("One PDF of them all"), "pdf", Group::Document, How::MergePdf, (!t.pdfunite).then(|| tr("needs poppler (pdfunite)").to_string())));
            }
        }
        // (a file is not converted into what it is already)
        out.retain(|x| x.group == Group::Custom || !x.how.plain() || !exts.iter().all(|e| *e == x.ext));
        // (an archive is turned into another, not packed into one)
        if same && kind == Kind::Archive {
            return out;
        }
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
        "aiff" => a.extend(["-c:a", "pcm_s16be"].map(s)),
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

/// how long a song or video is, in seconds
pub fn length_of(path: &Path) -> Option<f64> {
    duration(path)
}

/// how long a sound or video file is, in seconds
fn duration(path: &Path) -> Option<f64> {
    if !tools().ffprobe {
        return None;
    }
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-protocol_whitelist", "file", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(path).stderr(std::process::Stdio::null());
    let o = util::output_within(&mut c, std::time::Duration::from_secs(20))?;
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
        return Err(tr("That is a list of other files, not a recording").into());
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
pub fn load_image(path: &Path, quality: u8) -> Result<image::DynamicImage, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if ext_of(&path.to_string_lossy()) == "svg" {
        use resvg::tiny_skia::{Pixmap, Transform};
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).map_err(|e| trf("Not an SVG: {}", &[&e]))?;
        let size = tree.size();
        // (drawn larger than it says: an SVG has no size of its own; never past 4096)
        let k = pick(quality, [1.0f32, 2.0, 4.0]).min(4096.0 / size.width().max(size.height())).max(0.01);
        let (w, h) = ((size.width() * k).ceil().max(1.0) as u32, (size.height() * k).ceil().max(1.0) as u32);
        let mut pm = Pixmap::new(w, h).ok_or(tr("The picture is too large"))?;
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
        return image::RgbaImage::from_raw(w, h, data).map(image::DynamicImage::ImageRgba8).ok_or_else(|| tr("The picture couldn't be drawn").to_string());
    }
    use image::ImageDecoder;
    let mut r = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(1 << 30);
    r.limits(lim);
    let mut dec = r.into_decoder().map_err(|e| trf("Not a picture this can read: {}", &[&e]))?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| trf("Not a picture this can read: {}", &[&e]))?;
    img.apply_orientation(turn);
    Ok(img)
}

/// no see-through in a JPEG: it goes on white
pub fn on_white(img: &image::DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let a = p[3] as u32;
        let f = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        image::Rgb([f(p[0]), f(p[1]), f(p[2])])
    })
}

fn save_image(img: image::DynamicImage, out: &Path, ext: &str, quality: u8) -> Result<(), String> {
    let e = |x: image::ImageError| x.to_string();
    match ext {
        "jpg" => {
            let rgb = on_white(&img);
            let f = std::fs::File::create(out).map_err(|x| x.to_string())?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), pick(quality, [75, 88, 95]));
            enc.encode_image(&rgb).map_err(e)
        }
        "ico" => img.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8().save_with_format(out, image::ImageFormat::Ico).map_err(e),
        "bmp" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Bmp).map_err(e),
        "gif" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Gif).map_err(e),
        "webp" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::WebP).map_err(e),
        // (a 16-bit or float TIFF kept deep: turned, it lost its tones to 8 bits (#515))
        "tiff" if img.color().bytes_per_pixel() / img.color().channel_count().max(1) > 1 => image::DynamicImage::ImageRgba16(img.to_rgba16()).save_with_format(out, image::ImageFormat::Tiff).map_err(e),
        "tiff" => image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(out, image::ImageFormat::Tiff).map_err(e),
        _ => img.save_with_format(out, image::ImageFormat::Png).map_err(e),
    }
}

fn image_convert(job: &Job, base: u64, input: &Path, from: &str, out: &Path, to: &str, quality: u8) -> Result<(), String> {
    let t = tools();
    match image_tool(t, from, to).ok_or(tr("Nothing here can make that"))? {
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
    if document_tool(t, from, to).ok_or(tr("Nothing here can make that"))? {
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
        return Err(tr("LibreOffice couldn't convert it").into());
    }
    Ok(made)
}

static WORK: AtomicU64 = AtomicU64::new(0);

/// a hidden work folder in `dest`, removed when it goes out of use
/// where the packer runs and the names it is given. Things from more than one folder (Starred,
/// Recent, a search) are put together in a folder of their own first (linked where they can be,
/// else copied; a name twice gets " (1)"): given by name in the first one's folder, another
/// folder's "two.txt" was packed in place of the one picked, or left out (#131)
fn pack_inputs(job: &Job, sources: &[PathBuf], work: &Path) -> Result<(PathBuf, Vec<std::ffi::OsString>), String> {
    let first = sources.first().and_then(|p| p.parent()).ok_or(tr("Nothing chosen"))?.to_path_buf();
    if sources.iter().all(|p| p.parent() == Some(first.as_path())) {
        return Ok((first, sources.iter().filter_map(|p| p.file_name().map(|n| n.to_os_string())).collect()));
    }
    let stage = work.join("together");
    std::fs::create_dir(&stage).map_err(|e| trf("Couldn't put them together: {}", &[&e]))?;
    let mut names = Vec::new();
    for src in sources {
        let Some(n) = src.file_name() else { continue };
        let at = util::unique_of(&stage, n, util::is_folder(src));
        stage_one(job, src, &at)?;
        names.push(at.file_name().unwrap_or_default().to_os_string());
    }
    Ok((stage, names))
}

/// one thing put where it is packed from: a file linked (copied when that can't be), a link as
/// a link, a folder made and gone through
fn stage_one(job: &Job, src: &Path, at: &Path) -> Result<(), String> {
    job.check_stop()?;
    let m = std::fs::symlink_metadata(src).map_err(|e| trf("Couldn't read “{}”: {}", &[&(src.display()), &e]))?;
    if m.file_type().is_symlink() {
        let t = std::fs::read_link(src).map_err(|e| e.to_string())?;
        std::os::unix::fs::symlink(t, at).map_err(|e| e.to_string())?;
    } else if m.is_dir() {
        std::fs::create_dir(at).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(src).map_err(|e| trf("Couldn't read “{}”: {}", &[&(src.display()), &e]))? {
            let e = e.map_err(|e| trf("Couldn't read “{}”: {}", &[&(src.display()), &e]))?;
            stage_one(job, &e.path(), &at.join(e.file_name()))?;
        }
        let _ = std::fs::set_permissions(at, m.permissions());
    } else if std::fs::hard_link(src, at).is_err() {
        std::fs::copy(src, at).map_err(|e| trf("Couldn't read “{}”: {}", &[&(src.display()), &e]))?;
    }
    Ok(())
}

pub struct WorkDir(pub PathBuf);

impl WorkDir {
    pub fn new(dest: &Path) -> Result<WorkDir, String> {
        let p = dest.join(format!(".strata-work-{}-{}", std::process::id(), WORK.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&p).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => tr("You aren't allowed to write in this folder").to_string(),
            _ => trf("Couldn't work in this folder: {}", &[&e]),
        })?;
        Ok(WorkDir(p))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // (an archive's own folders can be read-only: those stayed behind, hidden, for good)
        if std::fs::remove_dir_all(&self.0).is_err() && self.0.exists() {
            crate::inside::writable(&self.0);
            if let Err(e) = std::fs::remove_dir_all(&self.0) {
                eprintln!("strata: couldn't take away {}: {e}", self.0.display());
            }
        }
    }
}

/// a finished result given its name in `dest` (one nothing has yet)
pub fn keep(made: &Path, dest: &Path, name: impl AsRef<std::ffi::OsStr>) -> Result<PathBuf, String> {
    let name = name.as_ref();
    use std::os::unix::fs::PermissionsExt;
    let to = util::unique_of(dest, name, util::is_folder(made));
    // (a folder that is only read can't go to another one: its rights come back once it is there)
    let mode = std::fs::symlink_metadata(made).ok().filter(|m| m.is_dir()).map(|m| m.permissions().mode()).filter(|m| m & 0o200 == 0);
    if let Some(m) = mode {
        let _ = std::fs::set_permissions(made, std::fs::Permissions::from_mode(m | 0o700));
    }
    crate::rename::rename_new(made, &to).map_err(|e| trf("Couldn't save “{}”: {}", &[&(name.to_string_lossy()), &e]))?;
    if let Some(m) = mode {
        let _ = std::fs::set_permissions(&to, std::fs::Permissions::from_mode(m));
    }
    Ok(to)
}

// ---- the conversions that make something new from a file ----------------------------------------

/// ffmpeg with these arguments (its inputs and its output among them), its progress shown as the
/// part `share` (from, to: 0..1) of this file's share of the bar, for a result `len` seconds long
pub fn ffmpeg_with(job: &Job, base: u64, len: Option<f64>, share: (f64, f64), args: &[std::ffi::OsString]) -> Result<(), String> {
    let mut c = Command::new("ffmpeg");
    c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-progress", "pipe:1", "-nostats"]).args(args);
    ops::run(job, &mut c, |line| {
        if let (Some(us), Some(len)) = (line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")).and_then(|v| v.trim().parse::<f64>().ok()), len) {
            let f = share.0 + (us / 1_000_000.0 / len).clamp(0.0, 1.0) * (share.1 - share.0);
            job.done.store(base + (f * 1000.0) as u64, Ordering::Relaxed);
        }
    })
}

/// arguments for ffmpeg, from words and paths
pub fn argv(words: &[&str]) -> Vec<std::ffi::OsString> {
    words.iter().map(std::ffi::OsString::from).collect()
}

/// a file read as a file and nothing else (never a list naming others, or an address)
pub fn input_of(path: &Path) -> Vec<std::ffi::OsString> {
    let mut v = argv(&["-protocol_whitelist", "file", "-i"]);
    v.push(path.into());
    v
}

/// H.264 (or what this ffmpeg has instead) for a video made here
fn h264_words(t: &Tools, quality: u8) -> Vec<&'static str> {
    match h264(t) {
        "libx264" => vec!["-c:v", "libx264", "-preset", "medium", "-crf", pick(quality, ["28", "23", "18"]), "-pix_fmt", "yuv420p"],
        "libopenh264" => vec!["-c:v", "libopenh264", "-b:v", pick(quality, ["1500k", "3500k", "8000k"]), "-pix_fmt", "yuv420p"],
        _ => vec!["-c:v", "mpeg4", "-q:v", pick(quality, ["8", "5", "2"])],
    }
}

/// a song's cover art: the picture inside it, else one beside it (the song's own name, cover,
/// folder, front…), linked into the work folder under a plain name
fn cover_for(work: &Path, input: &Path, src: &Path) -> Option<PathBuf> {
    let inside = work.join("cover.png");
    let ok = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-i"])
        .arg(input)
        .args(["-an", "-map", "0:v:0", "-frames:v", "1", "-update", "1"])
        .arg(&inside)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok && inside.metadata().is_ok_and(|m| m.len() > 0) {
        return Some(inside);
    }
    let name = src.file_name()?.to_string_lossy().to_lowercase();
    let stem = util::split_ext(&name).0.to_string();
    let mut found: Option<(u8, PathBuf)> = None;
    for e in std::fs::read_dir(src.parent()?).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        let (s, x) = util::split_ext(&n);
        if !["jpg", "jpeg", "png", "webp"].contains(&x) || !e.path().is_file() {
            continue;
        }
        let rank = if s == stem { 0 } else if ["cover", "folder", "front", "album", "albumart", "albumartlarge"].contains(&s) { 1 } else { continue };
        if found.as_ref().is_none_or(|f| rank < f.0) {
            found = Some((rank, e.path()));
        }
    }
    let (_, pic) = found?;
    let link = work.join(format!("cover.{}", ext_of(&pic.to_string_lossy())));
    std::os::unix::fs::symlink(&pic, &link).ok()?;
    Some(link)
}

/// a song made into a video
#[allow(clippy::too_many_arguments)]
fn song_video(job: &Job, base: u64, work: &Path, input: &Path, src: &Path, look: Look, out: &Path, quality: u8) -> Result<(), String> {
    if is_a_list(input) {
        return Err(tr("That is a list of other files, not a recording").into());
    }
    let t = tools();
    let len = duration(input);
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (the cover blurred over the whole screen, darker; the cover itself in the middle)
    const BACK: &str = "scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080,gblur=sigma=40,eq=brightness=-0.18";
    let mut a: Vec<std::ffi::OsString> = Vec::new();
    let cover = if look == Look::Visual { None } else { cover_for(work, input, src) };
    match look {
        Look::Cover => {
            let c = cover.ok_or_else(|| trf("“{}” has no cover art, inside it or beside it (cover.jpg, folder.jpg). The waveform or the visualiser need none", &[&name]))?;
            a.extend(argv(&["-loop", "1", "-framerate", "2"]));
            a.extend(input_of(&c));
            a.extend(input_of(input));
            a.extend(argv(&["-filter_complex", &format!("[0:v]split[a][b];[a]{BACK}[bg];[b]scale=-2:880:flags=lanczos[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,format=yuv420p[v]")]));
            a.extend(argv(&["-map", "[v]", "-map", "1:a:0", "-r", "2"]));
            a.extend(argv(&h264_words(t, quality)));
            if h264(t) == "libx264" {
                a.extend(argv(&["-tune", "stillimage"]));
            }
        }
        Look::Wave => {
            // (over the blurred cover when there is one; else a dark screen)
            let back = match &cover {
                Some(c) => {
                    a.extend(argv(&["-loop", "1", "-framerate", "30"]));
                    a.extend(input_of(c));
                    // (darker still than on its own: the waveform is light, and a light cover hid it)
                    format!("[0:v]{BACK},eq=brightness=-0.22[bg]")
                }
                None => {
                    a.extend(argv(&["-f", "lavfi", "-i", "color=c=0x131318:s=1920x1080:r=30"]));
                    "[0:v]null[bg]".to_string()
                }
            };
            a.extend(input_of(input));
            a.extend(argv(&["-filter_complex", &format!("{back};[1:a]showwaves=s=1920x420:mode=cline:rate=30:colors=0xF2EFFA[w];[bg][w]overlay=0:(H-h)/2:shortest=1,format=yuv420p[v]")]));
            a.extend(argv(&["-map", "[v]", "-map", "1:a:0"]));
            a.extend(argv(&h264_words(t, quality)));
        }
        Look::Visual => {
            a.extend(input_of(input));
            a.extend(argv(&["-filter_complex", "[0:a]showcqt=s=1920x1080:fps=30:axis=0:bar_g=2:sono_g=4,format=yuv420p[v]", "-map", "[v]", "-map", "0:a:0"]));
            a.extend(argv(&h264_words(t, quality)));
        }
    }
    // (moving lines are all detail: left to its quality alone a 3-minute song came to 160 MB)
    if look != Look::Cover && h264(t) == "libx264" {
        a.extend(argv(&["-maxrate", pick(quality, ["2000k", "3000k", "5000k"]), "-bufsize", "6000k"]));
    }
    a.extend(argv(&["-c:a", "aac", "-b:a", "192k", "-shortest", "-movflags", "+faststart"]));
    a.push(out.into());
    ffmpeg_with(job, base, len, (0.0, 1.0), &a)
}

/// a video made to fit in 10 MB: its size worked out from its length, in two passes so it lands
/// there; smaller on the screen the less room each second has
fn small_video(job: &Job, base: u64, work: &Path, input: &Path, name: &str, out: &Path) -> Result<(), String> {
    if is_a_list(input) {
        return Err(tr("That is a list of other files, not a recording").into());
    }
    let len = duration(input).ok_or_else(|| trf("Couldn't tell how long “{}” is", &[&name]))?;
    const ROOM: f64 = 9.6 * 8.0 * 1024.0; // kbit: a little under 10 MB, for the file's own bookkeeping
    const SOUND: f64 = 96.0;
    for squeeze in [1.0, 0.85, 0.7] {
        let v = (ROOM * squeeze / len - SOUND).floor();
        if v < 120.0 {
            return Err(trf("“{}” is too long to fit in 10 MB (about {} minutes fit)", &[&name, &((ROOM / (120.0 + SOUND) / 60.0).floor())]));
        }
        let height = if v < 700.0 { 480 } else if v < 1800.0 { 720 } else { 1080 };
        let scale = format!("scale=-2:'min({height},ih)':flags=lanczos");
        let log = work.join("pass");
        let rate = format!("{v}k");
        let mut one = input_of(input);
        one.extend(argv(&["-map", "0:v:0", "-c:v", "libx264", "-preset", "medium", "-b:v", &rate, "-pass", "1", "-passlogfile"]));
        one.push(log.clone().into());
        one.extend(argv(&["-vf", &scale, "-pix_fmt", "yuv420p", "-an", "-f", "null", "-"]));
        ffmpeg_with(job, base, Some(len), (0.0, 0.4), &one)?;
        let mut two = input_of(input);
        two.extend(argv(&["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "libx264", "-preset", "medium", "-b:v", &rate, "-pass", "2", "-passlogfile"]));
        two.push(log.into());
        two.extend(argv(&["-vf", &scale, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart"]));
        two.push(out.into());
        ffmpeg_with(job, base, Some(len), (0.4, 1.0), &two)?;
        if std::fs::metadata(out).map(|m| m.len()).unwrap_or(u64::MAX) <= 10 * 1000 * 1000 {
            return Ok(());
        }
    }
    Err(trf("“{}” didn't fit in 10 MB", &[&name]))
}

/// a picture's brightness, on white where it's see-through
fn luma_on_white(img: &image::DynamicImage) -> image::GrayImage {
    let rgba = img.to_rgba8();
    image::GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let l = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
        let a = p[3] as u32;
        image::Luma([((l * a + 255 * (255 - a)) / 255) as u8])
    })
}

/// the brightness that splits a picture best into dark and light (Otsu's)
fn split_level(g: &image::GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for p in g.pixels() {
        hist[p[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let all: f64 = hist.iter().enumerate().map(|(i, n)| i as f64 * *n as f64).sum();
    let (mut dark_n, mut dark_sum, mut best, mut at) = (0u64, 0f64, 0f64, 128u8);
    for (i, n) in hist.iter().enumerate() {
        dark_n += n;
        if dark_n == 0 || dark_n == total {
            continue;
        }
        dark_sum += i as f64 * *n as f64;
        let (w0, w1) = (dark_n as f64, (total - dark_n) as f64);
        let (m0, m1) = (dark_sum / w0, (all - dark_sum) / w1);
        let between = w0 * w1 * (m0 - m1) * (m0 - m1);
        if between > best {
            best = between;
            at = i as u8;
        }
    }
    at
}

/// a picture traced: its dark parts as SVG shapes (potrace)
fn trace(job: &Job, work: &Path, input: &Path, out: &Path, quality: u8) -> Result<(), String> {
    let mut img = load_image(input, quality)?;
    if img.width().max(img.height()) > 3000 {
        img = img.resize(3000, 3000, image::imageops::FilterType::Lanczos3);
    }
    let g = luma_on_white(&img);
    let level = split_level(&g);
    let (w, h) = g.dimensions();
    // (a PBM: one bit a dot, set where it's dark)
    let mut pbm = format!("P4\n{w} {h}\n").into_bytes();
    let row = w.div_ceil(8) as usize;
    for y in 0..h {
        let mut bits = vec![0u8; row];
        for x in 0..w {
            if g.get_pixel(x, y)[0] <= level {
                bits[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        pbm.extend_from_slice(&bits);
    }
    let pbm_path = work.join("in.pbm");
    std::fs::write(&pbm_path, pbm).map_err(|e| e.to_string())?;
    let mut c = Command::new("potrace");
    c.args(["-s", "--turdsize", pick(quality, ["8", "4", "2"]), "-o"]).arg(out).arg(&pbm_path);
    ops::run(job, &mut c, |_| {})
}

/// a picture drawn in letters, darker letters for darker parts (as on white paper)
fn text_art(input: &Path, out: &Path, quality: u8) -> Result<(), String> {
    let img = load_image(input, quality)?;
    let cols = pick(quality, [80u32, 120, 160]).min(img.width().max(1));
    // (a letter is about twice as tall as it's wide)
    let rows = ((img.height() as f32 / img.width().max(1) as f32) * cols as f32 * 0.5).round().max(1.0) as u32;
    let g = luma_on_white(&img.resize_exact(cols, rows, image::imageops::FilterType::Triangle));
    // (light to dark; paper white stays blank, so a picture's background isn't dots)
    const RAMP: &[u8] = b" .:-=+*#%@";
    let mut text = String::new();
    for y in 0..rows {
        let line: String = (0..cols).map(|x| RAMP[(255 - g.get_pixel(x, y)[0] as usize) * RAMP.len() / 256] as char).collect();
        text.push_str(line.trim_end());
        text.push('\n');
    }
    std::fs::write(out, text).map_err(|e| e.to_string())
}

/// JSON, YAML, TOML and CSV into each other, by Python. Nothing of the file is left out or
/// changed without a word: numbers keep every digit they were written with (#903), two columns of
/// one name both stay (#899), what is beside a list of records goes in each row (#902)
const DATA_PY: &str = r#"
import sys, json, csv, re, math
src, out, a, b = sys.argv[1:5]

# (a number with a point, as it was written)
class Num(str):
    pass
def num(t):
    c = t.replace('_', '').lstrip('+')
    return Num(c) if re.fullmatch(r'-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?', c) else float(c)

# (utf-8-sig: the mark some programs put first isn't part of the first name)
def text_of():
    return open(src, encoding='utf-8-sig', newline='').read()

def table():
    rows = [r for r in csv.reader(open(src, encoding='utf-8-sig', newline='')) if r]
    if not rows:
        return []
    names, given = [], set(rows[0])
    for n in rows[0] + [f'Column {i + 1}' for i in range(len(rows[0]), max(map(len, rows)))]:
        new, k = n, 2
        while new in names or (new != n and new in given):
            new, k = f'{n} ({k})'.strip(), k + 1
        names.append(new)
    return [dict(zip(names, r + [None] * (len(rows[0]) - len(r)))) for r in rows[1:]]

def load():
    if a == 'json':
        return json.loads(text_of(), parse_float=num)
    if a == 'yaml':
        import yaml
        class Loader(yaml.SafeLoader):
            pass
        def point(l, node):
            v = num(node.value) if re.fullmatch(r'[-+]?[0-9][0-9_]*(\.[0-9_]*)?([eE][-+]?[0-9]+)?', node.value) else None
            return v if v is not None else l.construct_yaml_float(node)
        Loader.add_constructor('tag:yaml.org,2002:float', point)
        return yaml.load(text_of(), Loader)
    if a == 'toml':
        import tomllib
        return tomllib.loads(text_of(), parse_float=lambda t: float(t) if t.lstrip('+-') in ('inf', 'nan') else num(t))
    if a == 'csv':
        return table()
    sys.exit('Not a data file this reads')

def key(k):
    return k if isinstance(k, str) else 'null' if k is None else str(k).lower() if isinstance(k, bool) else str(k)

# (as JSON; `pad`: each thing on a line of its own, this far in)
def jtext(v, pad=None, at=''):
    if isinstance(v, (dict, list, tuple)):
        o, c = ('{', '}') if isinstance(v, dict) else ('[', ']')
        if not v:
            return o + c
        if isinstance(v, dict):
            kids = [json.dumps(key(k), ensure_ascii=False) + ': ' + jtext(x, None if pad is None else pad + 2, f'{at}.{key(k)}' if at else key(k)) for k, x in v.items()]
        else:
            kids = [jtext(x, None if pad is None else pad + 2, f'{at}[{i}]') for i, x in enumerate(v)]
        if pad is None:
            return o + ', '.join(kids) + c
        line = '\n' + ' ' * (pad + 2)
        return o + line + (',' + line).join(kids) + '\n' + ' ' * pad + c
    if isinstance(v, Num):
        return str(v)
    if isinstance(v, float) and not math.isfinite(v):
        sys.exit(f'“{at}” is {v}, which isn\'t a number JSON can hold')
    return json.dumps(v, ensure_ascii=False, default=str)

d = load()
if b == 'json':
    t = jtext(d, 0)
    open(out, 'w', encoding='utf-8').write(t)
elif b == 'yaml':
    import yaml
    yaml.SafeDumper.add_representer(Num, lambda w, v: w.represent_scalar('tag:yaml.org,2002:float', str(v)))
    yaml.safe_dump(d, open(out, 'w', encoding='utf-8'), allow_unicode=True, sort_keys=False)
elif b == 'csv':
    rows, beside = d, {}
    if isinstance(d, dict):
        lists = [k for k, v in d.items() if isinstance(v, list)]
        rows = d[lists[0]] if len(lists) == 1 else None
        beside = {key(k): v for k, v in d.items() if k != (lists or [None])[0]}
    if not isinstance(rows, list) or not rows or not all(isinstance(r, dict) for r in rows):
        sys.exit('Only a list of records (each with the same kind of fields) can become a table')
    def cell(v, at):
        return jtext(v, None, at) if isinstance(v, (dict, list)) else v
    # (a dict: one look, however many fields there are)
    keys = dict.fromkeys(k for r in rows for k in r)
    more = {}
    for k, v in beside.items():
        while k in keys or k in more:
            k += ' (of all)'
        more[k] = cell(v, k)
        if len(str(more[k])) * len(rows) > 50_000_000:
            sys.exit(f'“{k}” is beside the list and too big to be put in each of its {len(rows)} rows')
    w = csv.DictWriter(open(out, 'w', encoding='utf-8', newline=''), fieldnames=[*keys, *more])
    w.writeheader()
    for i, r in enumerate(rows):
        w.writerow({k: cell(v, f'[{i}].{key(k)}') for k, v in r.items()} | more)
"#;

/// a font into another of its formats, by fontTools
const FONT_PY: &str = r#"
import sys
from fontTools.ttLib import TTFont
src, out, to = sys.argv[1:4]
f = TTFont(src)
cff = 'CFF ' in f or 'CFF2' in f
if to == 'ttf' and cff:
    sys.exit('This font is drawn with PostScript (CFF) curves: make it an OTF')
if to == 'otf' and not cff:
    sys.exit('This font is drawn with TrueType curves: make it a TTF')
f.flavor = to if to in ('woff', 'woff2') else None
f.save(out)
"#;

/// a picture for a whole-set job, read however it can be (ours, else ImageMagick's), as RGB
fn picture_for_set(work: &Path, src: &Path, i: usize, quality: u8) -> Result<image::DynamicImage, String> {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let link = work.join(format!("p{i}.{}", ext_of(&name)));
    std::os::unix::fs::symlink(src, &link).map_err(|e| e.to_string())?;
    match load_image(&link, quality) {
        Ok(img) => Ok(img),
        Err(e) => {
            // (HEIC, AVIF, RAW…: ImageMagick reads it into a PNG first, when it's here)
            let Some(m) = tools().magick else { return Err(format!("“{name}”: {e}")) };
            let png = work.join(format!("p{i}.png"));
            let ok = Command::new(m).arg(&link).arg(&png).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
            if !ok {
                return Err(format!("“{name}”: {e}"));
            }
            load_image(&png, quality)
        }
    }
}

/// every picture a page of one PDF (written here: a PDF of JPEG pages needs no tool), each page
/// as wide as A4 (or as A4 is tall, for a wide picture) and as tall as the picture needs
fn pictures_pdf(job: &Job, work: &Path, sources: &[PathBuf], out: &Path, quality: u8) -> Result<(), String> {
    use std::io::Write;
    let n = sources.len();
    job.total.store(n as u64 * 1000, Ordering::Relaxed);
    // (objects 1 and 2: the catalogue and the page list; then a page, its drawing and its picture each)
    let mut objs: Vec<Vec<u8>> = vec![Vec::new(), Vec::new()];
    let mut kids = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        job.check_stop()?;
        job.note(&src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        job.done.store(i as u64 * 1000, Ordering::Relaxed);
        let mut img = picture_for_set(work, src, i, quality)?;
        if img.width().max(img.height()) > 4000 {
            img = img.resize(4000, 4000, image::imageops::FilterType::Lanczos3);
        }
        // (on white, as JPEG keeps no see-through)
        let rgba = img.to_rgba8();
        let rgb = image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let p = rgba.get_pixel(x, y);
            let a = p[3] as u32;
            let f = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            image::Rgb([f(p[0]), f(p[1]), f(p[2])])
        });
        let (w, h) = rgb.dimensions();
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, pick(quality, [75, 88, 95])).encode_image(&rgb).map_err(|e| e.to_string())?;
        let pw = if w > h { 842.0 } else { 595.0 };
        let ph = pw * h as f64 / w as f64;
        let (page, draw, pic) = (objs.len() + 1, objs.len() + 2, objs.len() + 3);
        kids.push(format!("{page} 0 R"));
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {pic} 0 R >> >> /Contents {draw} 0 R >>").into_bytes());
        let ops_text = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q");
        objs.push(format!("<< /Length {} >>\nstream\n{ops_text}\nendstream", ops_text.len()).into_bytes());
        let mut o = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpg.len()).into_bytes();
        o.extend_from_slice(&jpg);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    objs[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objs[1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    let mut pdf: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        at.push(pdf.len());
        writeln!(pdf, "{} 0 obj", i + 1).unwrap();
        pdf.extend_from_slice(o);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).unwrap();
    for a in at {
        writeln!(pdf, "{a:010} 00000 n ").unwrap();
    }
    write!(pdf, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).unwrap();
    std::fs::write(out, pdf).map_err(|e| e.to_string())
}

/// the pictures as a video, a few seconds each, fading into one another
fn slideshow(job: &Job, work: &Path, sources: &[PathBuf], out: &Path, quality: u8) -> Result<(), String> {
    const EACH: f64 = 3.0;
    const FADE: f64 = 0.6;
    if sources.len() > 300 {
        return Err(tr("That's too many pictures for one slideshow (300 at most)").into());
    }
    job.total.store(2000, Ordering::Relaxed);
    // (each read here first (turned as its camera says, any format we or ImageMagick read), and
    // given to ffmpeg as a plain PNG no larger than the screen)
    let mut frames = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        job.check_stop()?;
        job.done.store((i * 1000 / sources.len()) as u64, Ordering::Relaxed);
        let img = picture_for_set(work, src, i, quality)?;
        let img = if img.width() > 1920 || img.height() > 1080 { img.resize(1920, 1080, image::imageops::FilterType::Lanczos3) } else { img };
        let f = work.join(format!("s{i:04}.png"));
        image::DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(&f, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        frames.push(f);
    }
    let n = frames.len();
    let mut a = Vec::new();
    for f in &frames {
        a.extend(argv(&["-loop", "1", "-t", &format!("{EACH}"), "-framerate", "30"]));
        a.extend(input_of(f));
    }
    let mut graph = String::new();
    for i in 0..n {
        graph += &format!("[{i}:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x131318,setsar=1,format=yuv420p,fps=30[v{i}];");
    }
    let mut last = "v0".to_string();
    for k in 1..n {
        graph += &format!("[{last}][v{k}]xfade=transition=fade:duration={FADE}:offset={:.3}[x{k}];", k as f64 * (EACH - FADE));
        last = format!("x{k}");
    }
    graph.pop();
    a.extend(argv(&["-filter_complex", &graph, "-map", &format!("[{last}]")]));
    a.extend(argv(&h264_words(tools(), quality)));
    a.extend(argv(&["-movflags", "+faststart"]));
    a.push(out.into());
    let len = n as f64 * EACH - (n.saturating_sub(1)) as f64 * FADE;
    ffmpeg_with(job, 1000, Some(len), (0.0, 1.0), &a)
}

// ---- edits and reading text -------------------------------------------------------------------

/// a JPEG's parts before its picture: (marker, the bytes of that part), and where the picture starts
fn jpeg_parts(b: &[u8]) -> Option<(Vec<(u8, std::ops::Range<usize>)>, usize)> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let (mut i, mut v) = (2usize, Vec::new());
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xDA {
            return Some((v, i));
        }
        if (0xD0..=0xD7).contains(&m) || m == 0x01 {
            v.push((m, i..i + 2));
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if len < 2 || i + 2 + len > b.len() {
            return None;
        }
        v.push((m, i..i + 2 + len));
        i += 2 + len;
    }
    None
}

/// the EXIF orientation (1–8) a JPEG's info says it's turned by; 1 when it says none
fn jpeg_orientation(b: &[u8]) -> u16 {
    exif_orientation_at(b).map(|(v, _, _)| v).unwrap_or(1)
}

/// where in a JPEG its orientation is: (the value, where its two bytes are, big-endian?)
fn exif_orientation_at(b: &[u8]) -> Option<(u16, usize, bool)> {
    let (parts, _) = jpeg_parts(b)?;
    for (m, r) in parts {
        if m != 0xE1 || r.len() < 18 || &b[r.start + 4..r.start + 10] != b"Exif\0\0" {
            continue;
        }
        let tiff = r.start + 10;
        let be = match &b[tiff..tiff + 2] {
            b"MM" => true,
            b"II" => false,
            _ => return None,
        };
        let u16_at = |at: usize| -> Option<u16> { let x = b.get(at..at + 2)?; Some(if be { u16::from_be_bytes([x[0], x[1]]) } else { u16::from_le_bytes([x[0], x[1]]) }) };
        let u32_at = |at: usize| -> Option<u32> { let x = b.get(at..at + 4)?; Some(if be { u32::from_be_bytes([x[0], x[1], x[2], x[3]]) } else { u32::from_le_bytes([x[0], x[1], x[2], x[3]]) }) };
        let ifd = tiff + u32_at(tiff + 4)? as usize;
        let n = u16_at(ifd)? as usize;
        for k in 0..n {
            let e = ifd + 2 + k * 12;
            if e + 12 > r.end {
                return None;
            }
            if u16_at(e)? == 0x0112 {
                return Some((u16_at(e + 8)?, e + 8, be));
            }
        }
    }
    None
}

/// a picture whose info says to show it turned or mirrored
fn turned_by_info(b: &[u8]) -> bool {
    use image::ImageDecoder;
    let Ok(r) = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format() else { return false };
    r.into_decoder().ok().and_then(|mut d| d.orientation().ok()).is_some_and(|o| o != image::metadata::Orientation::NoTransforms)
}

/// a JPEG's info told it's no longer turned (its picture has been turned instead)
fn jpeg_upright(b: &mut [u8]) {
    if let Some((_, at, be)) = exif_orientation_at(b) {
        let v = if be { 1u16.to_be_bytes() } else { 1u16.to_le_bytes() };
        b[at..at + 2].copy_from_slice(&v);
    }
    exif_after_turn(b);
}

/// a turned JPEG's info made to fit it: its small preview (the second IFD) let go of, as it still
/// faced the old way, and the width and height it says made the picture's own (#517)
fn exif_after_turn(b: &mut [u8]) {
    let dims = image::ImageReader::new(std::io::Cursor::new(&*b)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    let Some((parts, _)) = jpeg_parts(b) else { return };
    let Some(r) = parts.into_iter().find(|(m, r)| *m == 0xE1 && r.len() >= 18 && &b[r.start + 4..r.start + 10] == b"Exif\0\0").map(|x| x.1) else { return };
    let tiff = r.start + 10;
    let be = match &b[tiff..tiff + 2] {
        b"MM" => true,
        b"II" => false,
        _ => return,
    };
    let u16_at = |b: &[u8], at: usize| -> Option<u16> { let x = b.get(at..at + 2)?; Some(if be { u16::from_be_bytes([x[0], x[1]]) } else { u16::from_le_bytes([x[0], x[1]]) }) };
    let u32_at = |b: &[u8], at: usize| -> Option<u32> { let x = b.get(at..at + 4)?; Some(if be { u32::from_be_bytes([x[0], x[1], x[2], x[3]]) } else { u32::from_le_bytes([x[0], x[1], x[2], x[3]]) }) };
    let put32 = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
    let Some(ifd) = u32_at(b, tiff + 4).map(|o| tiff + o as usize) else { return };
    let Some(n) = u16_at(b, ifd).map(|n| n as usize) else { return };
    let next = ifd + 2 + n * 12;
    if next + 4 > r.end {
        return;
    }
    put32(b, next, 0);
    // (the Exif part's PixelXDimension and PixelYDimension)
    let Some((w, h)) = dims else { return };
    let sub = (0..n).map(|k| ifd + 2 + k * 12).find(|e| u16_at(b, *e) == Some(0x8769)).and_then(|e| u32_at(b, e + 8)).map(|o| tiff + o as usize);
    let Some(sub) = sub else { return };
    let Some(m) = u16_at(b, sub).map(|n| n as usize) else { return };
    for k in 0..m {
        let e = sub + 2 + k * 12;
        if e + 12 > r.end {
            return;
        }
        let v = match u16_at(b, e) {
            Some(0xA002) => w,
            Some(0xA003) => h,
            _ => continue,
        };
        match u16_at(b, e + 2) {
            Some(3) => {
                let x = v.min(u16::MAX as u32) as u16;
                b[e + 8..e + 10].copy_from_slice(&if be { x.to_be_bytes() } else { x.to_le_bytes() });
            }
            Some(4) => put32(b, e + 8, v),
            _ => {}
        }
    }
}

/// a JPEG without its EXIF (camera, place, dates), XMP, IPTC, comments and what the camera's maker
/// puts in; its colours (ICC) kept. Nothing after the picture's own end either: a phone keeps a
/// short video or a second picture there, with the place in it once more
fn jpeg_clean(b: &[u8]) -> Option<Vec<u8>> {
    // (kept of the app parts: JFIF, the colours, and Adobe's, which says how the colours are stored)
    let keeps = |m: u8, part: &[u8]| match m {
        0xE0 | 0xEE => true,
        0xE2 => part.get(4..).is_some_and(|d| d.starts_with(b"ICC_PROFILE\0")),
        0xE1..=0xEF | 0xFE => false,
        _ => true,
    };
    let (parts, pic) = jpeg_parts(b)?;
    let mut out = b[..2].to_vec();
    for (m, r) in parts {
        if keeps(m, &b[r.clone()]) {
            out.extend_from_slice(&b[r]);
        }
    }
    let mut i = pic;
    while i < b.len() {
        // (the next mark: FF and then something other than 00 (a plain FF), D0–D7 (a restart) or
        // FF (filling))
        let at = (i..b.len().saturating_sub(1)).find(|&k| b[k] == 0xFF && !matches!(b[k + 1], 0 | 0xD0..=0xD7 | 0xFF)).unwrap_or(b.len());
        out.extend_from_slice(&b[i..at]);
        if at == b.len() {
            break;
        }
        if b[at + 1] == 0xD9 {
            out.extend_from_slice(&b[at..at + 2]);
            break;
        }
        let len = match b.get(at + 2..at + 4) {
            Some(l) => u16::from_be_bytes([l[0], l[1]]) as usize,
            None => 0,
        };
        let end = (at + 2 + len.max(2)).min(b.len());
        if keeps(b[at + 1], &b[at..end]) {
            out.extend_from_slice(&b[at..end]);
        }
        i = end;
    }
    Some(out)
}

/// a PNG without its EXIF, text (where the camera or app wrote things) and time
fn png_clean(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() < 8 || &b[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let (mut i, mut out) = (8usize, b[..8].to_vec());
    while i + 12 <= b.len() {
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let end = i.checked_add(12 + len).filter(|e| *e <= b.len())?;
        let kind = &b[i + 4..i + 8];
        if !matches!(kind, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME" | b"caBX") {
            out.extend_from_slice(&b[i..end]);
        }
        // (what comes after the picture's end isn't part of it)
        if kind == b"IEND" {
            break;
        }
        i = end;
    }
    Some(out)
}

/// a WebP without its EXIF and XMP
fn webp_clean(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WEBP" {
        return None;
    }
    let (mut i, mut out) = (12usize, b[..12].to_vec());
    // (what comes after the picture's end isn't part of it)
    let b = &b[..(u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize).saturating_add(8).clamp(12, b.len())];
    while i + 8 <= b.len() {
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        let end = (i + 8 + len + (len & 1)).min(b.len());
        let kind = &b[i..i + 4];
        if kind != b"EXIF" && kind != b"XMP " {
            let at = out.len();
            out.extend_from_slice(&b[i..end]);
            if kind == b"VP8X" && out.len() > at + 8 {
                out[at + 8] &= !(0x08 | 0x04);
            }
        }
        i = end;
    }
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}

/// how a JPEG's picture is to be turned to stand as it's seen, then turned right or left once
/// more: jpegtran's words for that (None: as it is)
fn jpeg_turn_words(orientation: u16, right: Option<bool>) -> Option<&'static str> {
    // (an orientation as "mirrored first?, then quarters turned right")
    let (mut q, flip) = match orientation {
        2 => (0, true),
        3 => (2, false),
        4 => (2, true),
        5 => (3, true),
        6 => (1, false),
        7 => (1, true),
        8 => (3, false),
        _ => (0, false),
    };
    q = (q + match right { Some(true) => 1, Some(false) => 3, None => 0 }) % 4;
    match (q, flip) {
        (0, false) => None,
        (1, false) => Some("-rotate 90"),
        (2, false) => Some("-rotate 180"),
        (3, false) => Some("-rotate 270"),
        (0, true) => Some("-flip horizontal"),
        (1, true) => Some("-transverse"),
        (2, true) => Some("-flip vertical"),
        _ => Some("-transpose"),
    }
}

/// a JPEG turned with nothing lost (jpegtran), its info then told it's upright; false: it couldn't
/// be (no jpegtran, or a size that won't turn without cutting an edge)
fn jpeg_turn_lossless(job: &Job, input: &Path, out: &Path, words: &str) -> bool {
    if !tools().jpegtran {
        return false;
    }
    let mut c = Command::new("jpegtran");
    c.args(["-copy", "all", "-perfect"]).args(words.split(' ')).arg("-outfile").arg(out).arg(input);
    if ops::run(job, &mut c, |_| {}).is_err() {
        let _ = std::fs::remove_file(out);
        return false;
    }
    match std::fs::read(out) {
        Ok(mut b) => {
            jpeg_upright(&mut b);
            std::fs::write(out, b).is_ok()
        }
        Err(_) => false,
    }
}

/// a WebP that moves, or a TIFF with more than one page (or one that can't be read that far):
/// turned, only one picture of it would be kept (#514)
pub fn many_pictures(b: &[u8], from: &str) -> bool {
    match from {
        // (VP8X's flags: the animation bit)
        "webp" => b.len() > 21 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" && &b[12..16] == b"VP8X" && b[20] & 0x02 != 0,
        "tif" | "tiff" => {
            let le = match b.get(0..2) {
                Some(b"II") => true,
                Some(b"MM") => false,
                _ => return true,
            };
            let u16_at = |i: usize| b.get(i..i + 2).map(|x| if le { u16::from_le_bytes([x[0], x[1]]) } else { u16::from_be_bytes([x[0], x[1]]) });
            let u32_at = |i: usize| b.get(i..i + 4).map(|x| if le { u32::from_le_bytes([x[0], x[1], x[2], x[3]]) } else { u32::from_be_bytes([x[0], x[1], x[2], x[3]]) });
            if u16_at(2) != Some(42) {
                return true;
            }
            let Some(first) = u32_at(4).map(|x| x as usize) else { return true };
            let Some(n) = u16_at(first).map(|x| x as usize) else { return true };
            u32_at(first + 2 + 12 * n).is_none_or(|next| next != 0)
        }
        _ => false,
    }
}

/// a picture turned a quarter, in its own format
fn turn_picture(job: &Job, input: &Path, from: &str, out: &Path, right: bool, quality: u8) -> Result<(), String> {
    if (from == "webp" || from == "tif" || from == "tiff") && many_pictures(&std::fs::read(input).map_err(|e| e.to_string())?, from) {
        return Err(if from == "webp" { tr("It moves (an animated WebP): turned, only one picture of it would be kept, so it was left as it is").to_string() } else { tr("It has more than one page: turned, only the first would be kept, so it was left as it is").to_string() });
    }
    if from == "jpg" || from == "jpeg" {
        let b = std::fs::read(input).map_err(|e| e.to_string())?;
        if let Some(words) = jpeg_turn_words(jpeg_orientation(&b), Some(right)) {
            if jpeg_turn_lossless(job, input, out, words) {
                return Ok(());
            }
        }
        // (else drawn again, as good as JPEG keeps it, with its info (now upright) kept)
        let img = load_image(input, 2)?;
        let img = if right { img.rotate90() } else { img.rotate270() };
        let mut enc = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut enc, 95).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
        let mut keep: Vec<u8> = enc[..2].to_vec();
        if let Some((parts, _)) = jpeg_parts(&b) {
            for (m, r) in parts {
                if m == 0xE1 || m == 0xE2 {
                    keep.extend_from_slice(&b[r]);
                }
            }
        }
        keep.extend_from_slice(&enc[2..]);
        jpeg_upright(&mut keep);
        return std::fs::write(out, keep).map_err(|e| e.to_string());
    }
    let img = load_image(input, quality)?;
    let img = if right { img.rotate90() } else { img.rotate270() };
    save_image(img, out, from, 2)
}

/// a picture, a song or a video without the info written into it
fn clean_file(job: &Job, base: u64, input: &Path, from: &str, out: &Path, name: &str) -> Result<(), String> {
    let kind = mime::kind_of(mime::db().of_name(name));
    if kind == Kind::Audio || kind == Kind::Video {
        if is_a_list(input) {
            return Err(tr("That is a list of other files, not a recording").into());
        }
        let mut a = input_of(input);
        a.extend(argv(&["-map", "0", "-map_metadata", "-1", "-map_chapters", "-1", "-c", "copy", "-fflags", "+bitexact"]));
        a.push(out.into());
        return ffmpeg_with(job, base, duration(input), (0.0, 1.0), &a);
    }
    let b = std::fs::read(input).map_err(|e| e.to_string())?;
    let clean = match from {
        "jpg" | "jpeg" => {
            // (a photo stood upright by its info is turned for real first: else, without it, it lies on its side)
            let src = match jpeg_turn_words(jpeg_orientation(&b), None) {
                Some(words) => {
                    let upright = out.with_extension("upright.jpg");
                    if jpeg_turn_lossless(job, input, &upright, words) {
                        let u = std::fs::read(&upright).map_err(|e| e.to_string())?;
                        let _ = std::fs::remove_file(&upright);
                        u
                    } else {
                        let img = load_image(input, 2)?;
                        let mut enc = Vec::new();
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut enc, 95).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
                        enc
                    }
                }
                None => b,
            };
            jpeg_clean(&src)
        }
        // (one stood upright by its info is drawn upright first, then cleaned: without the info, it
        // lay on its side (#516))
        "png" | "webp" if turned_by_info(&b) => {
            if from == "webp" && many_pictures(&b, from) {
                return Err(tr("It moves (an animated WebP) and its info turns it: without it, it would lie on its side, so it was left as it is").into());
            }
            save_image(load_image(input, 2)?, out, from, 2)?;
            let again = std::fs::read(out).map_err(|e| e.to_string())?;
            if from == "png" { png_clean(&again) } else { webp_clean(&again) }
        }
        "png" => png_clean(&b),
        "webp" => webp_clean(&b),
        _ => None,
    };
    std::fs::write(out, clean.ok_or_else(|| trf("“{}” isn't a picture this can read", &[&name]))?).map_err(|e| e.to_string())
}

/// ffmpeg's sound settings for a file of this kind, kept as close to it as can be
fn sound_codec_for(ext: &str, quality: u8) -> Vec<String> {
    match ext {
        "mp4" | "m4v" | "mov" | "mkv" | "m4a" | "aac" => ["-c:a", "aac", "-b:a", pick(quality, ["160k", "192k", "256k"])].map(s).to_vec(),
        "webm" | "opus" => ["-c:a", "libopus", "-b:a", pick(quality, ["128k", "160k", "192k"])].map(s).to_vec(),
        // (the codec part of converting to it: its streams are picked by the caller)
        _ => {
            let a = audio_args(ext, quality, false);
            let at = a.iter().position(|w| w == "-c:a").unwrap_or(a.len());
            a[at..].to_vec()
        }
    }
}

/// a song or video cut to its part from..to (seconds), or its loudness evened out
fn trim_or_even(job: &Job, base: u64, input: &Path, from: &str, out: &Path, cut: Option<(f64, f64)>, quality: u8) -> Result<(), String> {
    if is_a_list(input) {
        return Err(tr("That is a list of other files, not a recording").into());
    }
    let len = duration(input);
    let mut a: Vec<std::ffi::OsString> = Vec::new();
    let mut part = len;
    if let Some((s, e)) = cut {
        // (an end not given (its length couldn't be read): to the end (#523))
        a.extend(argv(&["-ss", &format!("{s:.3}")]));
        if e.is_finite() {
            a.extend(argv(&["-to", &format!("{e:.3}")]));
            part = Some(e - s);
        } else {
            part = len.map(|l| l - s);
        }
    }
    a.extend(input_of(input));
    let video = mime::kind_of(mime::db().of_name(&format!("x.{from}"))) == Kind::Video;
    if video {
        // (every camera angle and every sound track kept, not the first only (#524); a cover
        // picture (0:v, not 0:V) isn't drawn again as a video)
        a.extend(argv(&["-map", "0:V", "-map", "0:a?", "-map", "0:s?"]));
        if cut.is_some() {
            // (cut exactly where asked: drawn again, in its own kind of video)
            match from {
                "webm" => a.extend(argv(&["-c:v", "libvpx-vp9", "-crf", pick(quality, ["38", "32", "24"]), "-b:v", "0", "-row-mt", "1"])),
                "avi" => a.extend(argv(&["-c:v", "mpeg4", "-q:v", pick(quality, ["8", "5", "2"])])),
                _ => {
                    a.extend(argv(&h264_words(tools(), quality)));
                    if ["mp4", "m4v", "mov"].contains(&from) {
                        a.extend(argv(&["-movflags", "+faststart"]));
                    }
                }
            }
            a.extend(argv(&["-c:s", "copy"]));
        } else {
            a.extend(argv(&["-c:v", "copy", "-c:s", "copy"]));
        }
        a.extend(sound_codec_for(from, quality).iter().map(std::ffi::OsString::from));
    } else {
        a.extend(argv(&["-map", "0:a", "-map", "0:v?", "-c:v", "copy"]));
        a.extend(sound_codec_for(from, quality).iter().map(std::ffi::OsString::from));
    }
    if cut.is_none() {
        a.extend(argv(&["-af", "loudnorm=I=-14:TP=-1.5:LRA=11"]));
    }
    a.push(out.into());
    ffmpeg_with(job, base, part, (0.0, 1.0), &a)
}

/// the words in a picture, or in each page of a PDF, read by tesseract in the system's language
/// (and English) where its data is there
fn ocr(job: &Job, base: u64, work: &Path, input: &Path, from: &str, out: &Path, quality: u8) -> Result<(), String> {
    let t = tools();
    let want = match lang_code().as_str() {
        "es" => "spa", "de" => "deu", "fr" => "fra", "it" => "ita", "pt" => "por", "nl" => "nld", "pl" => "pol", "cs" => "ces",
        "el" => "ell", "ja" => "jpn", "ko" => "kor", "zh" => "chi_sim", "ro" => "ron", "tr" => "tur", "uk" => "ukr", "ru" => "rus",
        _ => "eng",
    };
    let mut langs: Vec<&str> = [want, "eng"].into_iter().filter(|l| t.ocr_langs.iter().any(|x| x == l)).collect();
    langs.dedup();
    if langs.is_empty() {
        langs.push(t.ocr_langs.first().map(String::as_str).unwrap_or("eng"));
    }
    let langs = langs.join("+");
    let pages: Vec<PathBuf> = if from == "pdf" {
        if !t.pdftoppm {
            return Err(tr("Reading a PDF's pages needs poppler (pdftoppm)").into());
        }
        let mut c = Command::new("pdftoppm");
        c.args(["-r", "300", "-gray", "-png"]).arg(input).arg(work.join("page"));
        ops::run(job, &mut c, |_| {})?;
        let mut v: Vec<PathBuf> = std::fs::read_dir(work).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("page"))).collect();
        v.sort_by(|a, b| natural_key(a).cmp(&natural_key(b)));
        v
    } else {
        // (read here first: turned as the camera says, any format; tesseract gets a plain PNG)
        let png = work.join("page.png");
        image::DynamicImage::ImageRgb8(load_image(input, quality)?.to_rgb8()).save_with_format(&png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        vec![png]
    };
    let mut text = String::new();
    for (i, p) in pages.iter().enumerate() {
        job.check_stop()?;
        job.done.store(base + (i * 1000 / pages.len().max(1)) as u64, Ordering::Relaxed);
        let mut c = Command::new("tesseract");
        c.arg(p).arg(work.join("read")).args(["-l", &langs]);
        ops::run(job, &mut c, |_| {})?;
        let got = std::fs::read_to_string(work.join("read.txt")).unwrap_or_default();
        if i > 0 {
            text.push_str("\n\n");
        }
        text.push_str(got.trim_end());
    }
    if text.trim().is_empty() {
        return Err(tr("No words could be read in it").into());
    }
    text.push('\n');
    std::fs::write(out, text).map_err(|e| e.to_string())
}

/// the system's language, as two letters ("es"); "zh" for Chinese
fn lang_code() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .map(|v| v.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase())
        .unwrap_or_else(|| "en".into())
}

/// a name's numbers in order: page-2 before page-10
fn natural_key(p: &Path) -> (usize, String) {
    let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let digits: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits.len(), digits)
}

/// a picture made small enough to send: at most 2048 across, a JPG
fn shrink(input: &Path, out: &Path, quality: u8) -> Result<(), String> {
    let img = load_image(input, 2)?;
    let img = if img.width().max(img.height()) > 2048 { img.resize(2048, 2048, image::imageops::FilterType::Lanczos3) } else { img };
    let rgb = on_white(&img);
    let mut enc = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut enc, pick(quality, [72, 80, 88])).encode_image(&rgb).map_err(|e| e.to_string())?;
    std::fs::write(out, enc).map_err(|e| e.to_string())
}

/// one file converted; the result's path. `base`: where this file's share of the job's bar starts
fn convert_one(job: &Job, base: u64, src: &Path, target: &Target, quality: u8, dest: &Path) -> Result<PathBuf, String> {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    job.note(&name);
    let (stem, _) = util::split_ext(&name);
    let from = ext_of(&name);
    // (an edit keeps the file's own kind)
    let to = if target.ext.is_empty() { from.as_str() } else { target.ext.as_str() };
    // (what's made from a file, not the file in another format, says so in its name)
    let more = match &target.how {
        How::Small => " (small)",
        How::Sheet => words!(" (contact sheet)"),
        How::Still => " (middle)",
        How::TextArt => words!(" (text art)"),
        How::SongVideo(Look::Wave) => " (waveform)",
        How::SongVideo(Look::Visual) => " (visualiser)",
        How::Shrink => " (small)",
        How::Trim(..) => " (trimmed)",
        How::Even => " (even)",
        _ => "",
    };
    let final_name = format!("{stem}{more}.{to}");
    if let How::Custom(cmd) = &target.how {
        // (your own command gets the real names: a work folder first, so a half-made file never shows)
        let work = WorkDir::new(dest)?;
        let out = work.0.join(&final_name);
        let words: Vec<String> = cmd.iter().map(|w| w.replace("{in}", &src.to_string_lossy()).replace("{out}", &out.to_string_lossy())).collect();
        let mut c = Command::new(&words[0]);
        c.args(&words[1..]).current_dir(src.parent().unwrap_or(Path::new("/")));
        ops::run(job, &mut c, |_| {})?;
        if !out.exists() {
            return Err(trf("“{}” made nothing", &[&(words[0])]));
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
                0 => Err(tr("The PDF has no pages").into()),
                1 => keep(&made[0], dest, &final_name),
                // (many pages: a folder of them)
                _ => keep(&pages, dest, &format!("{stem} ({to})")),
            };
        }
        How::SongVideo(look) => song_video(job, base, &work.0, &input, src, *look, &out, quality)?,
        How::Small => small_video(job, base, &work.0, &input, &name, &out)?,
        How::AnimWebp => {
            if is_a_list(&input) {
                return Err(tr("That is a list of other files, not a recording").into());
            }
            let (fps, w) = pick(quality, [(10, 360), (12, 480), (15, 640)]);
            let mut a = input_of(&input);
            a.extend(argv(&["-vf", &format!("fps={fps},scale='min({w},iw)':-2:flags=lanczos"), "-c:v", "libwebp_anim", "-loop", "0", "-quality", pick(quality, ["60", "75", "90"]), "-an"]));
            a.push(out.clone().into());
            ffmpeg_with(job, base, duration(&input), (0.0, 1.0), &a)?;
        }
        How::Still => {
            if is_a_list(&input) {
                return Err(tr("That is a list of other files, not a recording").into());
            }
            let at = duration(&input).map_or(0.0, |d| d / 2.0);
            let mut a = argv(&["-ss", &format!("{at:.3}")]);
            a.extend(input_of(&input));
            a.extend(argv(&["-frames:v", "1", "-update", "1"]));
            a.push(out.clone().into());
            ffmpeg_with(job, base, None, (0.0, 1.0), &a)?;
        }
        How::Sheet => {
            if is_a_list(&input) {
                return Err(tr("That is a list of other files, not a recording").into());
            }
            let rate = duration(&input).map_or("1/10".to_string(), |d| format!("{:.6}", 16.0 / d.max(0.1)));
            let mut a = input_of(&input);
            a.extend(argv(&["-vf", &format!("fps={rate},scale=480:-2,tile=4x4:padding=8:margin=8:color=0x131318"), "-frames:v", "1", "-update", "1", "-q:v", "3"]));
            a.push(out.clone().into());
            ffmpeg_with(job, base, None, (0.0, 1.0), &a)?;
        }
        How::Seconds => {
            if is_a_list(&input) {
                return Err(tr("That is a list of other files, not a recording").into());
            }
            let frames = work.0.join("frames");
            std::fs::create_dir(&frames).map_err(|e| e.to_string())?;
            let mut a = input_of(&input);
            a.extend(argv(&["-vf", "fps=1", "-q:v", "3"]));
            a.push(frames.join("%05d.jpg").into());
            ffmpeg_with(job, base, duration(&input), (0.0, 1.0), &a)?;
            if std::fs::read_dir(&frames).map_err(|e| e.to_string())?.next().is_none() {
                return Err(trf("“{}” has no pictures in it", &[&name]));
            }
            return keep(&frames, dest, &trf("{} (every second)", &[&stem]));
        }
        How::SubsOut => {
            if is_a_list(&input) {
                return Err(tr("That is a list of other files, not a recording").into());
            }
            // (which subtitles it has, asked first: ffmpeg's own word for none is "Invalid argument")
            let kinds = Command::new("ffprobe")
                .args(["-v", "error", "-protocol_whitelist", "file", "-select_streams", "s", "-show_entries", "stream=codec_name", "-of", "csv=p=0"])
                .arg(&input)
                .stderr(std::process::Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>())
                .unwrap_or_default();
            const PICTURES: &[&str] = &["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "xsub"];
            let Some(at) = kinds.iter().position(|k| !PICTURES.contains(&k.as_str())) else {
                return Err(if kinds.is_empty() { trf("“{}” has no subtitles in it", &[&name]) } else { trf("“{}”'s subtitles are pictures, not text: they can't become an SRT", &[&name]) });
            };
            let mut a = input_of(&input);
            a.extend(argv(&["-map", &format!("0:s:{at}"), "-c:s", "srt"]));
            a.push(out.clone().into());
            ffmpeg_with(job, base, None, (0.0, 1.0), &a)?;
        }
        How::Subs => {
            let mut a = input_of(&input);
            a.push(out.clone().into());
            ffmpeg_with(job, base, None, (0.0, 1.0), &a)?;
        }
        How::Data => {
            let mut c = Command::new("python3");
            c.args(["-I", "-c", DATA_PY]).arg(&input).arg(&out).args([from.as_str(), to]);
            ops::run(job, &mut c, |_| {})?;
        }
        How::Font => {
            let mut c = Command::new("python3");
            c.args(["-I", "-c", FONT_PY]).arg(&input).arg(&out).arg(to);
            ops::run(job, &mut c, |_| {})?;
        }
        How::Ebook => {
            let mut c = Command::new("ebook-convert");
            c.arg(&input).arg(&out);
            ops::run(job, &mut c, |_| {})?;
        }
        How::Ocr => ocr(job, base, &work.0, &input, &from, &out, quality)?,
        How::SplitPdf => {
            let pages = work.0.join("pages");
            std::fs::create_dir(&pages).map_err(|e| e.to_string())?;
            let mut c = Command::new("pdfseparate");
            // (named after: a % in the PDF's own name was read as a number's place, and it gave up)
            c.current_dir(&pages).arg(&input).arg("%d.pdf");
            ops::run(job, &mut c, |_| {})?;
            for f in std::fs::read_dir(&pages).map_err(|e| e.to_string())?.flatten() {
                let name = format!("{stem} - page {}", f.file_name().to_string_lossy()); // (not words)
                std::fs::rename(f.path(), pages.join(name)).map_err(|e| e.to_string())?;
            }
            return keep(&pages, dest, &trf("{} (pages)", &[&stem]));
        }
        How::Turn(right) => turn_picture(job, &input, &from, &out, *right, quality)?,
        How::Clean => clean_file(job, base, &input, &from, &out, &name)?,
        How::Shrink => shrink(&input, &out, quality)?,
        How::Trim(a, b) => trim_or_even(job, base, &input, &from, &out, Some((*a, *b)), quality)?,
        How::Even => trim_or_even(job, base, &input, &from, &out, None, quality)?,
        How::Trace => trace(job, &work.0, &input, &out, quality)?,
        How::TextArt => text_art(&input, &out, quality)?,
        How::Pack | How::Repack | How::Custom(_) | How::Together(_) | How::MergePdf | How::Smaller(_) => unreachable!(),
    }
    if !out.is_file() {
        return Err(trf("“{}” couldn't be converted", &[&name]));
    }
    if target.how.in_place() {
        // (cleaned of what it says about you: what other apps wrote on it goes too)
        return Ok(replace_with(job, src, &out, !matches!(target.how, How::Clean))?.0);
    }
    keep(&out, dest, &final_name)
}

/// a file changed in place: the new one takes its name (and its rights), the old one goes to the
/// trash. (where it is, the old one in the trash, its trash record)
fn replace_with(job: &Job, src: &Path, new: &Path, marks: bool) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    use std::os::unix::fs::PermissionsExt;
    job.check_stop()?;
    // (a link: the file it points to is the one changed, and the link stays a link: it was put in
    // the trash and a plain file left in its place, no longer the target's (#518))
    let (real, asked);
    asked = src.to_path_buf();
    let src = if std::fs::symlink_metadata(src).is_ok_and(|m| m.file_type().is_symlink()) {
        real = std::fs::canonicalize(src).map_err(|e| trf("What the link points to isn't there: {}", &[&e]))?;
        real.as_path()
    } else {
        src
    };
    // (the new one beside it first: the same drive, so the last step is one rename)
    let next = util::unique(src.parent().ok_or(tr("No folder"))?, ".strata-new");
    if let Err(e) = std::fs::copy(new, &next) {
        // (a copy cut short (the drive full) isn't left behind, hidden (#520))
        let _ = std::fs::remove_file(&next);
        return Err(e.to_string());
    }
    if marks {
        ops::marks_to(src, &next);
    }
    if let Ok(m) = std::fs::metadata(src) {
        let _ = std::fs::set_permissions(&next, std::fs::Permissions::from_mode(m.permissions().mode() & 0o7777));
    }
    let (in_trash, record, _) = match ops::trash_one(src) {
        Ok(x) => x,
        Err(e) => {
            let _ = std::fs::remove_file(&next);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&next, src) {
        let _ = std::fs::remove_file(&next);
        // (put back as it was; its trash record kept when it couldn't be, so it can still be put
        // back from the trash, and where it is said (#519))
        return Err(match std::fs::rename(&in_trash, src) {
            Ok(()) => {
                let _ = std::fs::remove_file(&record);
                e.to_string()
            }
            Err(_) => trf("{}. The old one is in the trash ({}): put it back from there", &[&e, &(util::tilde(&in_trash))]),
        });
    }
    job.replaced.lock().unwrap().push(ops::Changed::of(src.to_path_buf(), (in_trash.clone(), record.clone(), src.to_path_buf())));
    Ok((asked, in_trash, record))
}

/// `replace_with`, for a new one that may be of another kind (`to`, its ending): it takes the old
/// one's name with its own ending
pub fn replace_as(job: &Job, src: &Path, new: &Path, to: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if ext_of(&name) == to {
        return Ok(replace_with(job, src, new, true)?.0);
    }
    job.check_stop()?;
    let dir = src.parent().ok_or(tr("No folder"))?;
    let named = format!("{}.{to}", util::split_ext(&name).0);
    // (a link can't be a link to another kind of file: the new one goes beside it)
    if std::fs::symlink_metadata(src).is_ok_and(|m| m.file_type().is_symlink()) {
        return keep(new, dir, &named);
    }
    ops::marks_to(src, new);
    if let Ok(m) = std::fs::metadata(src) {
        let _ = std::fs::set_permissions(new, std::fs::Permissions::from_mode(m.permissions().mode() & 0o7777));
    }
    let at = keep(new, dir, &named)?;
    match ops::trash_one(src) {
        Ok(old) => {
            job.replaced.lock().unwrap().push(ops::Changed::moved(at.clone(), src.to_path_buf(), old));
            Ok(at)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&at);
            Err(e)
        }
    }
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
    // (how much there is to pack: 7z says how far it is itself, the others are watched reading)
    let all: Vec<PathBuf> = names.iter().map(|n| cwd.join(n)).collect();
    let (bytes, _, _) = ops::measure(&all, &job.cancel);
    // (its count is of the files it has read, well ahead of what is packed: not taken for files done)
    let percent = |line: &str| seven_says(job, line, bytes, false);
    let mut gauge = ops::Gauge::Reads(bytes);
    let mut c;
    match ext {
        "zip" | "7z" if t.sevenz.is_some() => {
            c = Command::new(t.sevenz.unwrap());
            c.args(["a", if ext == "zip" { "-tzip" } else { "-t7z" }, pick(quality, ["-mx=1", "-mx=5", "-mx=9"]), "-bsp1", "-bso0", "-y"]).arg(out).args(&args);
            gauge = ops::Gauge::None;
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
            c = Command::new(t.tar.ok_or(tr("needs tar"))?);
            let flag = match ext {
                "tar.gz" => "--gzip",
                "tar.xz" => "--xz",
                "tar.zst" => "--zstd",
                "tar.bz2" => "--bzip2",
                _ => "--no-auto-compress",
            };
            // (gzip uses one core; Strata's own all of them, at the quality asked for)
            let own = (ext == "tar.gz").then(|| crate::gz::for_tar(t.tar.unwrap_or("tar"), pick(quality, ["1", "6", "9"]))).flatten();
            c.arg(own.as_deref().unwrap_or(flag)).arg("-cf").arg(out).args(&args);
        }
    }
    c.current_dir(cwd);
    ops::run_gauged(job, &mut c, gauge, percent)
}

/// a line of 7z's progress (" 45% 12 - folder/file"): the percent, the files so far, the one it is on
fn seven_line(line: &str) -> Option<(u64, Option<u64>, Option<&str>)> {
    let (p, rest) = line.split_once('%')?;
    let p = p.trim().parse::<u64>().ok()?.min(100);
    let mut it = rest.trim().splitn(3, ' ');
    let files = it.next().and_then(|n| n.parse::<u64>().ok());
    let name = match (files, it.next(), it.next()) {
        (Some(_), Some(sign), Some(name)) if sign.len() == 1 => Some(name.trim()).filter(|n| !n.is_empty()),
        _ => None,
    };
    Some((p, files, name))
}

/// …taken up by the job: how far (in bytes of `size` when that is known, else a share), the
/// files so far (unpacking: `counts`), the one it is on
fn seven_says(job: &Job, line: &str, size: u64, counts: bool) {
    let Some((p, files, name)) = seven_line(line) else { return };
    if size > 0 {
        job.count_in(ops::Unit::Bytes);
        job.total.store(size, Ordering::Relaxed);
        job.done.store((size as f64 * p as f64 / 100.0) as u64, Ordering::Relaxed);
    } else {
        job.total.store(1000, Ordering::Relaxed);
        job.done.store(p * 10, Ordering::Relaxed);
    }
    if let Some(f) = files.filter(|_| counts) {
        job.items_done.store(f, Ordering::Relaxed);
    }
    if let Some(n) = name.and_then(|n| n.rsplit('/').next()) {
        job.note(n);
    }
}

/// an archive unpacked into the folder `into` (which exists and is empty)
pub fn unpack(job: &Job, archive: &Path, into: &Path) -> Result<(), String> {
    let t = tools();
    let name = archive.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = ext_of(&name);
    let tarred = ext.starts_with("tar") || ["tbz2", "txz", "tzst", "tbz"].contains(&ext.as_str());
    // (7z says how far it is itself; the others are watched: how far into the archive they have
    // read, and the files they have made)
    let size = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    let percent = |line: &str| seven_says(job, line, size, true);
    let mut gauge = ops::Gauge::File(archive, into);
    job.items_done.store(0, Ordering::Relaxed);
    let mut c;
    if tarred && t.tar.is_some() {
        c = Command::new(t.tar.unwrap());
        c.arg("-xf").arg(archive).arg("-C").arg(into);
    } else if ext == "rar" && util::has("unrar") {
        c = Command::new("unrar");
        let mut d = into.as_os_str().to_os_string();
        d.push("/");
        c.args(["x", "-o+", "-idq", "-y", "-p-", "--"]).arg(archive).arg(d);
    // (p7zip 16.02, still some distros' "7z", follows a link the archive made a moment before
    // ("l" → your home, then "l/.bashrc"): unpacked with bsdtar instead, which refuses that.
    // Not left to the version's name alone: an archive whose own list shows that trick, or a
    // name outside the folder, goes to bsdtar too, or isn't unpacked)
    } else if let Some(z) = t.sevenz.filter(|z| !(old_p7zip(z) && util::has("bsdtar"))) {
        match unsafe_entry(z, archive) {
            Some(_) if util::has("bsdtar") => {
                c = Command::new("bsdtar");
                c.arg("-xf").arg(archive).arg("-C").arg(into);
            }
            Some(why) => return Err(why),
            None => {
                c = Command::new(z);
                let mut o = std::ffi::OsString::from("-o");
                o.push(into);
                c.args(["x", "-y", "-bsp1", "-bso0", "-p"]).arg(o).arg(archive);
                gauge = ops::Gauge::None;
            }
        }
    } else if ext == "zip" && t.unzip {
        c = Command::new("unzip");
        c.arg("-q").arg(archive).arg("-d").arg(into);
    } else if util::has("bsdtar") {
        c = Command::new("bsdtar");
        c.arg("-xf").arg(archive).arg("-C").arg(into);
    } else {
        return Err(tr("Opening this archive needs 7z").into());
    }
    ops::run_gauged(job, &mut c, gauge, percent)
}

/// what an archive's list (7z's own) shows that must not be unpacked by a program trusted
/// blindly, if anything: a name that leaves the folder ("/x", "../x"), or a file that goes
/// under a link the archive makes itself
fn unsafe_entry(z: &str, archive: &Path) -> Option<String> {
    let out = util::output_within(Command::new(z).args(["l", "-slt", "-ba", "-p", "--"]).arg(archive).stderr(std::process::Stdio::null()), std::time::Duration::from_secs(20));
    // (no list in that time: not known to be safe, so not unpacked by a program trusted blindly)
    let Some(out) = out else { return Some(tr("This archive couldn't be looked through in time, so it wasn't unpacked").into()) };
    unsafe_in_list(&String::from_utf8_lossy(&out.stdout))
}

fn unsafe_in_list(list: &str) -> Option<String> {
    let (mut links, mut names) = (Vec::new(), Vec::new());
    let (mut path, mut link) = (None::<String>, false);
    let end = |path: &mut Option<String>, link: &mut bool, links: &mut Vec<String>, names: &mut Vec<String>| {
        if let Some(p) = path.take() {
            if *link { links.push(p) } else { names.push(p) }
        }
        *link = false;
    };
    for l in list.lines().chain([""]) {
        if let Some(p) = l.strip_prefix("Path = ") {
            end(&mut path, &mut link, &mut links, &mut names);
            path = Some(p.trim_end_matches('/').to_string());
        } else if let Some(v) = l.strip_prefix("Symbolic Link = ").or_else(|| l.strip_prefix("Hard Link = ")) {
            link |= !v.trim().is_empty();
        } else if let Some(v) = l.strip_prefix("Attributes = ") {
            // (a zip from Unix: its rights as ls writes them, "lrwxrwxrwx")
            link |= v.split_whitespace().last().is_some_and(|m| m.len() == 10 && m.starts_with('l'));
        }
    }
    end(&mut path, &mut link, &mut links, &mut names);
    for n in names.iter().chain(&links) {
        if n.starts_with('/') || n.split(['/', '\\']).any(|c| c == "..") {
            return Some(trf("This archive holds a name that leaves the folder it is unpacked in (“{}”): not unpacked", &[&n]));
        }
    }
    for l in &links {
        let under = format!("{l}/");
        if let Some(n) = names.iter().chain(&links).find(|n| n.starts_with(&under)) {
            return Some(trf("This archive puts “{}” through a link of its own (“{}”), which can write outside the folder: not unpacked", &[&n, &l]));
        }
    }
    None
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
    if stem.is_empty() { tr("Archive").into() } else { stem.to_string() }
}

/// One of several couldn't be done: the others still are, and this is said at the end, with its
/// name. Not when you stopped it, or when there's nowhere left to put them (the folder gone, the
/// drive full)
fn past(job: &Job, src: &Path, dest: &Path, e: String, failed: &mut Vec<String>) -> Result<(), String> {
    job.check_stop()?;
    if !dest.is_dir() || util::free_space(dest).is_some_and(|b| b < 1 << 20) {
        return Err(e);
    }
    let name = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    failed.push(if e.contains(&name) { e } else { format!("“{name}”: {e}") });
    Ok(())
}
/// …what is said then: one alone says just what went wrong
fn told(n: usize, failed: &[String], src: &Path) -> Result<(), String> {
    let Some(first) = failed.first() else { return Ok(()) };
    if n > 1 {
        return Err(ops::say_failed(failed, false));
    }
    let name = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Err(first.strip_prefix(&format!("“{name}”: ")).unwrap_or(first).to_string())
}

/// Archives unpacked beside themselves, each into a folder named after it (one thing inside:
/// that thing itself, no folder around it)
pub fn extract(ctx: &egui::Context, archives: Vec<PathBuf>, dest: PathBuf) -> JobRef {
    let n = archives.len();
    let title = if n == 1 { trf("Extracting “{}”", &[&(archives[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())]) } else { trf("Extracting {} archives", &[&n]) };
    let what = if n == 1 { ops::What::new(tr("Extracting"), &archives, Some(&dest)) } else { ops::What::said(&title, Some(&dest)) };
    let job = ops::spawn(title, ctx, move |job| {
        let mut made = Vec::new();
        // (one that can't be unpacked: the others still are, and can be taken back)
        let mut failed = Vec::new();
        let r = (|| -> Result<(), String> {
        for a in &archives {
            if job.stopped() {
                break;
            }
            let name = a.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            job.note(&name);
            job.total.store(0, Ordering::Relaxed);
            let one = (|| -> Result<PathBuf, String> {
                let work = WorkDir::new(&dest)?;
                let out = work.0.join("out");
                std::fs::create_dir(&out).map_err(|e| e.to_string())?;
                unpack(job, a, &out)?;
                let inside: Vec<PathBuf> = std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
                match inside.as_slice() {
                    [] => Err(trf("“{}” is empty", &[&name])),
                    [one] => keep(one, &dest, one.file_name().unwrap_or_default()),
                    _ => keep(&out, &dest, &archive_stem(&name)),
                }
            })();
            match one {
                Ok(p) => made.push(p),
                Err(e) => past(job, a, &dest, e, &mut failed)?,
            }
        }
        told(n, &failed, &archives[0])
        })();
        *job.undo.lock().unwrap() = Some(ops::Undo::made(made.clone()));
        *job.made.lock().unwrap() = made;
        r
    });
    *job.what.lock().unwrap() = Some(what);
    job
}

/// the name an archive of these things gets
fn pack_name(sources: &[PathBuf], dest: &Path, ext: &str) -> String {
    let stem = match sources {
        [one] => {
            let n = one.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if one.is_dir() { n } else { archive_stem(&n) }
        }
        _ => dest.file_name().map(|s| s.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Archive").into()),
    };
    format!("{stem}.{ext}")
}

/// The things chosen turned into `target`; the results go in `dest`.
pub fn start(ctx: &egui::Context, sources: Vec<PathBuf>, target: Target, quality: u8, dest: PathBuf) -> JobRef {
    start_named(ctx, sources, target, quality, dest, None)
}

/// the archives that can be made of anything
pub fn archives() -> Vec<Target> {
    archive_targets(tools(), How::Pack)
}

/// `start`, the archive made called `name` (without its ending)
pub fn start_named(ctx: &egui::Context, sources: Vec<PathBuf>, target: Target, quality: u8, dest: PathBuf, name: Option<String>) -> JobRef {
    let n = sources.len();
    let one = sources.first().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let title = match &target.how {
        How::Pack => trf("Making a {} archive", &[&target.label]),
        How::Together(Join::Pdf) => trf("Making one PDF of {} pictures", &[&n]),
        How::Together(Join::Slides) => trf("Making a slideshow of {} pictures", &[&n]),
        How::MergePdf => trf("Putting {} PDFs into one", &[&n]),
        How::Turn(_) if n == 1 => trf("Turning “{}”", &[&one]),
        How::Turn(_) => trf("Turning {} pictures", &[&n]),
        How::Clean if n == 1 => trf("Taking the info out of “{}”", &[&one]),
        How::Clean => trf("Taking the info out of {} files", &[&n]),
        How::Trim(..) => trf("Trimming “{}”", &[&one]),
        How::Even if n == 1 => trf("Evening out “{}”", &[&one]),
        How::Even => trf("Evening out {} files", &[&n]),
        How::Smaller(_) if n == 1 => trf("Compressing “{}”", &[&one]),
        How::Smaller(_) => trf("Compressing {} files", &[&n]),
        How::Ocr if n == 1 => trf("Reading the text in “{}”", &[&one]),
        _ if n == 1 => trf("Converting “{}” to {}", &[&one, &target.label]),
        _ => trf("Converting {} files to {}", &[&n, &target.label]),
    };
    let what = match &target.how {
        How::Pack => ops::What::new(tr("Compressing"), &sources, Some(&dest)),
        _ => ops::What::said(&title, Some(&dest)),
    };
    let job = ops::spawn(title, ctx, move |job| {
        let mut made = Vec::new();
        let r = (|| -> Result<(), String> {
            match &target.how {
                How::Pack => {
                    let name = name.as_ref().map_or_else(|| pack_name(&sources, &dest, &target.ext), |n| format!("{n}.{}", target.ext));
                    let work = WorkDir::new(&dest)?;
                    let out = work.0.join(format!("out.{}", target.ext));
                    let (cwd, names) = pack_inputs(job, &sources, &work.0)?;
                    pack(job, &cwd, &names, &out, &target.ext, quality)?;
                    made.push(keep(&out, &dest, &name)?);
                }
                How::Together(join) => {
                    let name = pack_name(&sources, &dest, &target.ext);
                    let work = WorkDir::new(&dest)?;
                    let out = work.0.join(format!("out.{}", target.ext));
                    match join {
                        Join::Pdf => pictures_pdf(job, &work.0, &sources, &out, quality)?,
                        Join::Slides => slideshow(job, &work.0, &sources, &out, quality)?,
                    }
                    made.push(keep(&out, &dest, &name)?);
                }
                How::Smaller(w) => crate::smaller::all(job, &sources, w, &dest, &mut made)?,
                How::MergePdf => {
                    let name = pack_name(&sources, &dest, "pdf");
                    let work = WorkDir::new(&dest)?;
                    let out = work.0.join("out.pdf");
                    let mut c = Command::new("pdfunite");
                    c.args(&sources).arg(&out);
                    ops::run(job, &mut c, |_| {})?;
                    made.push(keep(&out, &dest, &name)?);
                }
                How::Repack => {
                    let mut failed = Vec::new();
                    for a in &sources {
                        job.check_stop()?;
                        let name = a.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        job.note(&name);
                        job.total.store(0, Ordering::Relaxed);
                        let one = (|| -> Result<PathBuf, String> {
                            let work = WorkDir::new(&dest)?;
                            let inside = work.0.join("inside");
                            std::fs::create_dir(&inside).map_err(|e| e.to_string())?;
                            unpack(job, a, &inside)?;
                            let names: Vec<std::ffi::OsString> = std::fs::read_dir(&inside).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
                            if names.is_empty() {
                                return Err(trf("“{}” is empty", &[&name]));
                            }
                            let out = work.0.join(format!("out.{}", target.ext));
                            pack(job, &inside, &names, &out, &target.ext, quality)?;
                            keep(&out, &dest, &format!("{}.{}", archive_stem(&name), target.ext))
                        })();
                        match one {
                            Ok(p) => made.push(p),
                            Err(e) => past(job, a, &dest, e, &mut failed)?,
                        }
                    }
                    told(n, &failed, &sources[0])?;
                }
                _ => {
                    job.total.store(n as u64 * 1000, Ordering::Relaxed);
                    job.items.store(n as u64, Ordering::Relaxed);
                    let mut failed = Vec::new();
                    for (i, src) in sources.iter().enumerate() {
                        job.check_stop()?;
                        let base = i as u64 * 1000;
                        job.done.store(base, Ordering::Relaxed);
                        match convert_one(job, base, src, &target, quality, &dest) {
                            Ok(p) => made.push(p),
                            Err(e) => past(job, src, &dest, e, &mut failed)?,
                        }
                        job.done.store(base + 1000, Ordering::Relaxed);
                        job.items_done.store(i as u64 + 1, Ordering::Relaxed);
                    }
                    if let Some(first) = sources.first() {
                        told(n, &failed, first)?;
                    }
                }
            }
            Ok(())
        })();
        let replaced = job.replaced.lock().unwrap().clone();
        if !replaced.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::Replaced(replaced));
        } else if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    });
    *job.what.lock().unwrap() = Some(what);
    job
}

/// how many files of each kind these folders hold (looked through to the bottom; stops at 20000,
/// and then says so: the counts are only of what was looked at (#133))
pub fn scan_inside(folders: &[PathBuf]) -> (Vec<(Kind, usize, Vec<String>)>, bool) {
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
    (found, budget == 0)
}

/// The files of one kind inside these folders converted, into a new folder beside each
/// ("Album (mp3)") laid out the same way; with `rest`, the other files (covers, notes) come along.
pub fn start_inside(ctx: &egui::Context, folders: Vec<PathBuf>, kind: Kind, target: Target, quality: u8, rest: bool) -> JobRef {
    let title = trf("Converting what is inside to {}", &[&target.label]);
    let what = ops::What::said(&match folders.as_slice() {
        [one] => trf("Converting what is inside “{}” to {}", &[&(one.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()), &target.label]),
        more => trf("Converting what is inside {} folders to {}", &[&(more.len()), &target.label]),
    }, None);
    let job = ops::spawn(title, ctx, move |job| {
        // (what couldn't be read is counted, to be said at the end, not left out quietly (#132))
        fn gather(job: &Job, dir: &Path, rel: &Path, out: &mut Vec<PathBuf>, missed: &mut Vec<String>) {
            // (Stop heard while looking through, too (#135))
            if job.stopped() {
                return;
            }
            let Ok(rd) = std::fs::read_dir(dir) else {
                missed.push(rel.to_string_lossy().into_owned());
                return;
            };
            for e in rd {
                let Ok(e) = e else {
                    missed.push(rel.to_string_lossy().into_owned());
                    continue;
                };
                let r = rel.join(e.file_name());
                let Ok(ft) = e.file_type() else {
                    missed.push(r.to_string_lossy().into_owned());
                    continue;
                };
                if ft.is_dir() {
                    gather(job, &e.path(), &r, out, missed);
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
        let mut missed = Vec::new();
        for f in &folders {
            let mut files = Vec::new();
            gather(job, f, Path::new(""), &mut files, &mut missed);
            job.check_stop()?;
            files.sort();
            count += files.iter().filter(|r| is_kind(&r.to_string_lossy())).count() as u64;
            plans.push((f.clone(), files));
        }
        if count == 0 {
            return Err(tr("Nothing inside to convert").into());
        }
        job.total.store(count * 1000, Ordering::Relaxed);
        job.items.store(count, Ordering::Relaxed);
        let mut made = Vec::new();
        let (mut at, mut well) = (0u64, 0u64);
        let mut failed = Vec::new();
        let r = (|| -> Result<(), String> {
            for (folder, files) in &plans {
                let parent = folder.parent().ok_or(tr("No folder"))?;
                let name = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                job.check_stop()?;
                let root = util::unique_folder(parent, &format!("{name} ({})", target.ext));
                std::fs::create_dir(&root).map_err(|e| trf("Couldn't make “{}”: {}", &[&(root.display()), &e]))?;
                made.push(root.clone());
                for rel in files {
                    job.check_stop()?;
                    let dest = root.join(rel.parent().unwrap_or(Path::new("")));
                    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                    let src = folder.join(rel);
                    if is_kind(&rel.to_string_lossy()) {
                        job.done.store(at * 1000, Ordering::Relaxed);
                        // (one that won't convert: the rest of the album still does)
                        match convert_one(job, at * 1000, &src, &target, quality, &dest) {
                            Ok(_) => well += 1,
                            Err(e) => past(job, &src, &dest, e, &mut failed)?,
                        }
                        at += 1;
                        job.done.store(at * 1000, Ordering::Relaxed);
                        job.items_done.store(at, Ordering::Relaxed);
                    } else if rest {
                        if let Some(n) = rel.file_name() {
                            if let Err(e) = std::fs::copy(&src, util::unique_os(&dest, n)) {
                                missed.push(format!("{} ({e})", rel.to_string_lossy()));
                            }
                        }
                    }
                }
            }
            if !failed.is_empty() && well == 0 {
                return Err(ops::say_failed(&failed, false));
            }
            missed.append(&mut failed);
            // (done, but not all of it: said, with the first few (#132))
            if !missed.is_empty() {
                let some = missed.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                return Err(trf(if missed.len() == 1 { "Converted, but {} thing couldn't be read or brought along: {}{}" } else { "Converted, but {} things couldn't be read or brought along: {}{}" }, &[&(missed.len()), &some, &(if missed.len() > 3 { "…" } else { "" })]));
            }
            Ok(())
        })();
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    });
    *job.what.lock().unwrap() = Some(what);
    job
}

#[cfg(test)]
mod tests {
    /// an archive's own list is read for the link trick and for names that leave the folder,
    /// whatever the 7z is called (#58)
    #[test]
    fn an_archive_that_writes_through_its_own_link_is_seen_in_its_list() {
        let evil = "Path = l\nFolder = -\nSize = 51\nAttributes =  lrwxrwxrwx\nHost OS = Unix\n\nPath = l/owned.txt\nFolder = -\nAttributes = V 01800000 0rw-------\n";
        assert!(unsafe_in_list(evil).is_some_and(|w| w.contains("l/owned.txt")));
        // (a tar read by 7z names its links this way)
        let tar = "Path = docs/l\nSymbolic Link = /home/you\nHard Link = \n\nPath = docs/l/.bashrc\nSymbolic Link = \nHard Link = \n";
        assert!(unsafe_in_list(tar).is_some());
        let fine = "Path = docs/readme.txt\nAttributes = V 01800000 0rw-------\n\nPath = docs/latest\nAttributes =  lrwxrwxrwx\n\nPath = docs/later.txt\nAttributes = V 0rw-------\n\nPath = a.txt\n";
        assert_eq!(unsafe_in_list(fine), None, "a link nothing goes under is an everyday thing");
        assert!(unsafe_in_list("Path = ../up.txt\n\nPath = ok.txt\n").is_some());
        assert!(unsafe_in_list("Path = /etc/passwd\n").is_some());
        assert_eq!(unsafe_in_list("Path = a..b/c.txt\n\nPath = notes...txt\n"), None);
        assert_eq!(unsafe_in_list(""), None);
    }

    /// …and with the real 7z: the trick archive isn't unpacked through its link
    #[test]
    fn the_link_trick_never_writes_outside() {
        if !util::has("7z") || !util::has("python3") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-trick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("target")).unwrap();
        std::fs::create_dir_all(d.join("out")).unwrap();
        let py = "import zipfile,stat,sys\nz=zipfile.ZipFile(sys.argv[1],'w')\ni=zipfile.ZipInfo('l');i.create_system=3;i.external_attr=(stat.S_IFLNK|0o777)<<16;z.writestr(i,sys.argv[2])\nz.writestr('l/owned.txt','x')\nz.close()";
        assert!(Command::new("python3").args(["-I", "-c", py]).arg(d.join("evil.zip")).arg(d.join("target")).status().unwrap().success());
        assert!(unsafe_entry("7z", &d.join("evil.zip")).is_some());
        let ctx = egui::Context::default();
        let d2 = d.clone();
        let j = ops::spawn("t", &ctx, move |job| unpack(job, &d2.join("evil.zip"), &d2.join("out")));
        while !j.finished.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!d.join("target/owned.txt").exists(), "written through the archive's own link");
        let _ = std::fs::remove_dir_all(&d);
    }

    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn seven_zip_s_progress_lines() {
        assert_eq!(seven_line("  0%"), Some((0, None, None)));
        assert_eq!(seven_line(" 45% 12 - Photos/2019/holiday.jpg"), Some((45, Some(12), Some("Photos/2019/holiday.jpg"))));
        assert_eq!(seven_line(" 99% 1204 + a name with spaces.txt"), Some((99, Some(1204), Some("a name with spaces.txt"))));
        assert_eq!(seven_line("100% 3"), Some((100, Some(3), None)));
        assert_eq!(seven_line("Everything is Ok"), None);
        assert_eq!(seven_line("7-Zip 24.09"), None);
        // (taken up by the job: bytes of the archive's size, the files so far, the one it is on)
        let ctx = egui::Context::default();
        let j = ops::spawn("t", &ctx, |job| {
            seven_says(job, " 45% 12 - Photos/2019/holiday.jpg", 2000, true);
            Ok(())
        });
        while !j.finished.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        assert_eq!((j.total.load(Ordering::Relaxed), j.done.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed), j.unit()), (2000, 900, 12, ops::Unit::Bytes));
        assert_eq!(*j.note.lock().unwrap(), "holiday.jpg");
    }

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
        assert_eq!(exts(&audio, Group::Audio), ["mp3", "flac", "ogg", "opus", "m4a", "wav", "aiff"]);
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
    fn songs_videos_pictures_and_more_become_something_new() {
        let t = tools();
        let d = scratch("new");
        let ctx = egui::Context::default();
        let run = |src: Vec<PathBuf>, tg: &Target| -> Result<Vec<PathBuf>, String> {
            let j = start(&ctx, src, tg.clone(), 0, d.clone());
            match wait(&j) { None => Ok(j.made.lock().unwrap().clone()), Some(e) => Err(e) }
        };
        let ff = |args: &[&str], out: &Path| assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap().success());
        let probe_len = |p: &Path| duration(p).unwrap_or(0.0);

        // ---- what's offered
        for n in ["a.srt", "f.ttf", "c.json", "s.csv", "p1.png", "p2.png", "song.mp3", "b.epub"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        let groups = |n: &[&str]| -> Vec<Group> { targets_for(&n.iter().map(|n| entry(&d.join(n))).collect::<Vec<_>>()).iter().map(|t| t.group).collect() };
        assert!(groups(&["a.srt"]).contains(&Group::Subtitles));
        assert!(groups(&["f.ttf"]).contains(&Group::Font));
        let data = groups(&["c.json"]);
        assert!(data.contains(&Group::Data) && !data.contains(&Group::Document), "data isn't offered as a document");
        assert!(groups(&["s.csv"]).contains(&Group::Data), "a table can become records");
        assert!(groups(&["b.epub"]).contains(&Group::Ebook));
        let two = targets_for(&[entry(&d.join("p1.png")), entry(&d.join("p2.png"))]);
        assert!(two.iter().any(|t| t.how == How::Together(Join::Pdf)) && two.iter().any(|t| t.how == How::Together(Join::Slides)));
        assert!(!targets_for(&[entry(&d.join("p1.png"))]).iter().any(|t| matches!(t.how, How::Together(_))), "one picture isn't a set");
        assert!(targets_for(&[entry(&d.join("song.mp3"))]).iter().any(|t| t.how == How::SongVideo(Look::Cover)));
        for n in ["a.srt", "f.ttf", "c.json", "s.csv", "p1.png", "p2.png", "song.mp3", "b.epub"] {
            std::fs::remove_file(d.join(n)).unwrap();
        }

        // ---- pictures: one PDF of them all, traced, as letters
        for (i, c) in [[200u8, 40, 40], [40, 200, 40], [40, 40, 200]].iter().enumerate() {
            let mut img = image::RgbImage::from_pixel(300, if i == 1 { 500 } else { 200 }, image::Rgb([250, 250, 250]));
            for y in 50..150 { for x in 60..240 { img.put_pixel(x, y, image::Rgb(*c)); } }
            img.save(d.join(format!("pic{i}.png"))).unwrap();
        }
        let pics: Vec<PathBuf> = (0..3).map(|i| d.join(format!("pic{i}.png"))).collect();
        let set = targets_for(&pics.iter().map(|p| entry(p)).collect::<Vec<_>>());
        let pdf = run(pics.clone(), of(&set, "pdf", &How::Together(Join::Pdf))).unwrap();
        let bytes = std::fs::read(&pdf[0]).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4") && bytes.windows(8).any(|w| w == b"/Count 3"), "one PDF, three pages");
        if t.pdftotext {
            assert!(Command::new("pdfinfo").arg(&pdf[0]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("Pages:           3")).unwrap_or(true), "a PDF poppler reads");
        }
        let one = targets_for(&[entry(&pics[0])]);
        if t.potrace {
            let svg = run(vec![pics[0].clone()], of(&one, "svg", &How::Trace)).unwrap();
            let s = std::fs::read_to_string(&svg[0]).unwrap();
            assert!(s.contains("<svg") && s.contains("<path"), "traced");
        }
        let art = run(vec![pics[0].clone()], of(&one, "txt", &How::TextArt)).unwrap();
        let a = std::fs::read_to_string(&art[0]).unwrap();
        assert!(a.lines().count() > 10 && a.contains(['@', '%', '#', '*']) && art[0].to_string_lossy().ends_with("pic0 (text art).txt"), "{a}");

        // ---- data
        std::fs::write(d.join("people.json"), r#"[{"name": "Ana", "age": 30, "tags": ["a", "b"]}, {"name": "Bo", "city": "Lima"}]"#).unwrap();
        std::fs::write(d.join("conf.toml"), "title = \"x\"\n[server]\nport = 8080\n").unwrap();
        if t.python {
            let p = targets_for(&[entry(&d.join("people.json"))]);
            let csv = run(vec![d.join("people.json")], of(&p, "csv", &How::Data)).unwrap();
            let c = std::fs::read_to_string(&csv[0]).unwrap();
            assert!(c.starts_with("name,age,tags,city") && c.contains("Bo,,,Lima"), "{c}");
            let back = run(vec![csv[0].clone()], of(&targets_for(&[entry(&csv[0])]), "json", &How::Data)).unwrap();
            assert!(std::fs::read_to_string(&back[0]).unwrap().contains("\"Lima\""));
            let tj = run(vec![d.join("conf.toml")], of(&targets_for(&[entry(&d.join("conf.toml"))]), "json", &How::Data)).unwrap();
            assert!(std::fs::read_to_string(&tj[0]).unwrap().contains("8080"));
            if t.pyyaml {
                let y = run(vec![d.join("people.json")], of(&p, "yaml", &How::Data)).unwrap();
                assert!(std::fs::read_to_string(&y[0]).unwrap().contains("name: Ana"));
            }
            // (a table can only be made from records)
            assert!(run(vec![d.join("conf.toml")], &target("CSV", "csv", Group::Data, How::Data, None)).unwrap_err().contains("list of records"));
            // (nothing lost on the way)
            let data = |name: &str, text: &str, to: &str| {
                std::fs::write(d.join(name), text).unwrap();
                run(vec![d.join(name)], &target(to, to, Group::Data, How::Data, None)).map(|v| std::fs::read_to_string(&v[0]).unwrap())
            };
            let j = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
            // (two columns of one name, one that is already called as the second would be (#899);
            // the mark before the first name (#900); a row longer and one shorter than the names)
            let got = data("twice.csv", "\u{feff}Name,Name,Name (2),Age\r\nAnn,Lee,x,30\r\nBob,Ray\r\nCy,Fox,y,5,more\r\n", "json").unwrap();
            assert_eq!(j(&got), serde_json::json!([{"Name": "Ann", "Name (3)": "Lee", "Name (2)": "x", "Age": "30"}, {"Name": "Bob", "Name (3)": "Ray", "Name (2)": null, "Age": null}, {"Name": "Cy", "Name (3)": "Fox", "Name (2)": "y", "Age": "5", "Column 5": "more"}]));
            assert_eq!(j(&data("plain.csv", "Name,Age\nAnn,30\n", "json").unwrap()), serde_json::json!([{"Name": "Ann", "Age": "30"}]));
            assert!(data("mark.json", "\u{feff}{\"a\": 1}", "yaml").is_ok());
            // (not a number (#901))
            let e = data("odd.toml", "[a]\nb = [1.5, inf]\n", "json").unwrap_err();
            assert!(e.contains("a.b[1]") && e.contains("inf"), "{e}");
            // (what is beside the records (#902), and every digit (#903))
            let long = "0.12345678901234567890123";
            let got = data("beside.json", &format!(r#"{{"made": "today", "id": 7, "by": {{"x": {long}}}, "people": [{{"id": {long}, "in": [{long}]}}, {{"id": 1e400}}]}}"#), "csv").unwrap();
            let row = format!(r#"{long},[{long}],today,7,"{{""x"": {long}}}""#);
            assert_eq!(got.lines().collect::<Vec<_>>(), ["id,in,made,id (of all),by", row.as_str(), r#"1e400,,today,7,"{""x"": 0.12345678901234567890123}""#]);
            assert!(data("digits.toml", &format!("a = {long}\nb = 1_0.50\nc = 1979-05-27\n"), "json").unwrap().contains(long));
            assert!(data("digits.json", &format!("{{\"a\": {long}}}"), "yaml").unwrap().contains(long));
            assert!(data("digits.yaml", &format!("a: {long}\n1: [.5, 2.]\n"), "json").unwrap().contains(long));
        }

        if !t.ffmpeg || !t.encoders.contains("libx264") {
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        // ---- several pictures as a slideshow: 3 s each, fading 0.6 s
        let show = run(pics.clone(), of(&set, "mp4", &How::Together(Join::Slides))).unwrap();
        assert!((probe_len(&show[0]) - 7.8).abs() < 0.3, "{}", probe_len(&show[0]));

        // ---- a song: on its cover, with a waveform, a visualiser
        ff(&["-f", "lavfi", "-i", "sine=frequency=330:duration=3"], &d.join("bare.wav"));
        assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-i"]).arg(&pics[1]).args(["-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame", "-c:v", "png", "-disposition:v", "attached_pic", "-id3v2_version", "3"]).arg(d.join("song.mp3")).status().unwrap().success());
        let song = d.join("song.mp3");
        let s = targets_for(&[entry(&song)]);
        for look in [Look::Cover, Look::Wave, Look::Visual] {
            let v = run(vec![song.clone()], of(&s, "mp4", &How::SongVideo(look))).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            assert_eq!(&magic(&v[0], 8)[4..], b"ftyp", "{look:?}");
            assert!((probe_len(&v[0]) - 3.0).abs() < 0.5, "{look:?} {}", probe_len(&v[0]));
        }
        let bare = targets_for(&[entry(&d.join("bare.wav"))]);
        assert!(run(vec![d.join("bare.wav")], of(&bare, "mp4", &How::SongVideo(Look::Cover))).unwrap_err().contains("no cover art"));
        assert!(run(vec![d.join("bare.wav")], of(&bare, "mp4", &How::SongVideo(Look::Wave))).is_ok(), "a waveform needs no cover");
        // (a cover beside the song, by its own name)
        std::fs::copy(&pics[2], d.join("bare.png")).unwrap();
        assert!(run(vec![d.join("bare.wav")], of(&bare, "mp4", &How::SongVideo(Look::Cover))).is_ok(), "the picture beside it");

        // ---- a video with subtitles: small, animated, pictures, its subtitles
        std::fs::write(d.join("words.srt"), "1\n00:00:00,500 --> 00:00:02,000\nHello there\n\n2\n00:00:03,000 --> 00:00:05,000\nSecond line\n").unwrap();
        assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=6", "-f", "lavfi", "-i", "sine=duration=6", "-i"]).arg(d.join("words.srt")).args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-crf", "10", "-c:a", "aac", "-c:s", "srt"]).arg(d.join("clip.mkv")).status().unwrap().success());
        let clip = d.join("clip.mkv");
        let v = targets_for(&[entry(&clip)]);
        let small = run(vec![clip.clone()], of(&v, "mp4", &How::Small)).unwrap();
        assert!(std::fs::metadata(&small[0]).unwrap().len() <= 10_000_000 && small[0].to_string_lossy().ends_with("clip (small).mp4"));
        let webp = run(vec![clip.clone()], of(&v, "webp", &How::AnimWebp)).unwrap();
        assert!(magic(&webp[0], 4) == b"RIFF" && std::fs::read(&webp[0]).unwrap().windows(4).any(|w| w == b"ANIM"), "an animated WebP");
        let still = run(vec![clip.clone()], of(&v, "png", &How::Still)).unwrap();
        assert_eq!(image::image_dimensions(&still[0]).unwrap(), (1280, 720));
        let sheet = run(vec![clip.clone()], of(&v, "jpg", &How::Sheet)).unwrap();
        let (sw, _) = image::image_dimensions(&sheet[0]).unwrap();
        assert!(sw > 4 * 480, "four across: {sw}");
        let secs = run(vec![clip.clone()], of(&v, "jpg", &How::Seconds)).unwrap();
        assert!(secs[0].is_dir() && (5..=7).contains(&std::fs::read_dir(&secs[0]).unwrap().count()), "a folder, a picture a second");
        let subs = run(vec![clip.clone()], of(&v, "srt", &How::SubsOut)).unwrap();
        assert!(std::fs::read_to_string(&subs[0]).unwrap().contains("Second line"));
        let nosubs = run(vec![d.join("clip (small).mp4")], of(&v, "srt", &How::SubsOut)).unwrap_err();
        assert!(nosubs.contains("no subtitles"), "{nosubs}");

        // ---- subtitles into other subtitles
        let st = targets_for(&[entry(&d.join("words.srt"))]);
        let vtt = run(vec![d.join("words.srt")], of(&st, "vtt", &How::Subs)).unwrap();
        assert!(std::fs::read_to_string(&vtt[0]).unwrap().starts_with("WEBVTT"));
        let ass = run(vec![d.join("words.srt")], of(&st, "ass", &How::Subs)).unwrap();
        assert!(std::fs::read_to_string(&ass[0]).unwrap().contains("[Script Info]"));
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".strata-work")), "no work folder left");
        // (STRATA_KEEP=1: the results left there to look at)
        if std::env::var_os("STRATA_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// a JPEG of w×h with its info saying it's turned by `orientation`, and a camera's name in it;
    /// red in the top-left corner of its pixels
    fn photo(path: &Path, w: u32, h: u32, orientation: u16) {
        let img = image::RgbImage::from_fn(w, h, |x, y| if x < w / 4 && y < h / 4 { image::Rgb([230, 20, 20]) } else { image::Rgb([20, 20, 230 - (y * 100 / h) as u8]) });
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 95).encode_image(&img).unwrap();
        // (EXIF, big-endian: IFD0 with Make "TestCam" and Orientation)
        let mut tiff: Vec<u8> = b"MM\0\x2a\0\0\0\x08".to_vec();
        tiff.extend_from_slice(&2u16.to_be_bytes());
        tiff.extend_from_slice(&[0x01, 0x0F, 0, 2, 0, 0, 0, 8]);
        tiff.extend_from_slice(&38u32.to_be_bytes());
        tiff.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1]);
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_be_bytes());
        tiff.extend_from_slice(b"TestCam\0");
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let mut out = jpg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpg[2..]);
        std::fs::write(path, out).unwrap();
    }

    /// a photo to be shared: its place (a made-up one) in its EXIF, its XMP, a maker's part, a comment
    /// and a second picture kept after its end: none of it is left, the picture is the same, and the
    /// one with all of it in it is in the trash still
    #[test]
    fn a_clean_photo_says_nothing() {
        let d = scratch("gps");
        let p = d.join("beach.jpg");
        photo(&p, 64, 32, 1);
        let b = std::fs::read(&p).unwrap();
        let part = |m: u8, text: &str| [&[0xFF, m][..], &((text.len() + 2) as u16).to_be_bytes(), text.as_bytes()].concat();
        let secret = "SECRET 12.345 N";
        let mut with = b[..2].to_vec();
        for (m, head) in [(0xE1, "http://ns.adobe.com/xap/1.0/\0"), (0xE2, "MPF\0"), (0xE4, ""), (0xEB, "JP"), (0xED, "Photoshop"), (0xFE, "")] {
            with.extend(part(m, &format!("{head}{secret}")));
        }
        with.extend(part(0xE2, "ICC_PROFILE\0colours"));
        with.extend_from_slice(&b[2..]);
        with.extend_from_slice(&b);
        with.extend_from_slice(format!("ftypmp42 {secret}").as_bytes());
        std::fs::write(&p, &with).unwrap();
        let clean = jpeg_clean(&with).unwrap();
        for s in [secret.as_bytes(), b"TestCam", b"Exif", b"MPF"] {
            assert!(!clean.windows(s.len()).any(|w| w == s), "{}", String::from_utf8_lossy(s));
        }
        assert!(clean.windows(11).any(|w| w == b"ICC_PROFILE") && clean.ends_with(&[0xFF, 0xD9]) && clean.len() < b.len() + 40);
        std::fs::write(&p, &clean).unwrap();
        std::fs::write(d.join("before.jpg"), &b).unwrap();
        assert_eq!(image::open(&p).unwrap(), image::open(d.join("before.jpg")).unwrap(), "the same picture, to the dot");
        // (one whose picture comes in several passes)
        if Command::new("jpegtran").args(["-progressive", "-copy", "all", "-outfile"]).arg(d.join("prog.jpg")).arg(d.join("before.jpg")).status().is_ok_and(|s| s.success()) {
            let prog = std::fs::read(d.join("prog.jpg")).unwrap();
            std::fs::write(&p, jpeg_clean(&[prog, secret.as_bytes().to_vec()].concat()).unwrap()).unwrap();
            assert_eq!(image::open(&p).unwrap(), image::open(d.join("before.jpg")).unwrap());
            assert!(!std::fs::read(&p).unwrap().windows(6).any(|w| w == b"SECRET"));
        }
        // (a PNG and a WebP with something after their end)
        for ext in ["png", "webp"] {
            let f = d.join(format!("p.{ext}"));
            image::open(d.join("before.jpg")).unwrap().to_rgba8().save(&f).unwrap();
            let b = std::fs::read(&f).unwrap();
            let long = [&b[..], secret.as_bytes()].concat();
            assert_eq!(if ext == "png" { png_clean(&long) } else { webp_clean(&long) }.unwrap(), b, "{ext}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    fn near(a: &image::DynamicImage, b: &image::DynamicImage) -> bool {
        let (a, b) = (a.to_rgb8(), b.to_rgb8());
        if a.dimensions() != b.dimensions() {
            return false;
        }
        let diff: u64 = a.pixels().zip(b.pixels()).map(|(p, q)| (0..3).map(|i| (p[i] as i32 - q[i] as i32).unsigned_abs() as u64).sum::<u64>()).sum();
        diff / (a.width() * a.height()) as u64 <= 12
    }

    /// turned and cleaned in place, then Undo: needs XDG_DATA_HOME in a scratch folder (the old
    /// ones go to the trash there): XDG_DATA_HOME=… cargo test edited_in_place -- --ignored
    #[test]
    #[ignore]
    fn edited_in_place() {
        let data = std::env::var("XDG_DATA_HOME").unwrap_or_default();
        assert!(data.starts_with(&*std::env::temp_dir().to_string_lossy()) && data.contains("strata"), "XDG_DATA_HOME must be a scratch folder under the temp folder");
        let d = scratch("inplace");
        let ctx = egui::Context::default();
        let run = |src: Vec<PathBuf>, tg: &Target| -> JobRef {
            let j = start(&ctx, src, tg.clone(), 1, d.clone());
            assert_eq!(wait(&j), None, "{:?}", tg.how);
            j
        };
        // a phone photo standing upright by its info (6: turned right), turned right once more
        for (name, w, h) in [("even.jpg", 64u32, 32u32), ("odd.jpg", 61, 37)] {
            let p = d.join(name);
            photo(&p, w, h, 6);
            let seen = load_image(&p, 2).unwrap();
            assert_eq!((seen.width(), seen.height()), (h, w), "its info turns it");
            let before = std::fs::read(&p).unwrap();
            let ed = edits_for(&[entry(&p)]);
            let j = run(vec![p.clone()], of(&ed, "", &How::Turn(true)));
            let b = std::fs::read(&p).unwrap();
            assert_eq!(jpeg_orientation(&b), 1, "{name}: told it's upright now");
            assert!(b.windows(7).any(|x| x == b"TestCam"), "{name}: its info kept");
            assert!(near(&load_image(&p, 2).unwrap(), &seen.rotate90()), "{name}: turned a quarter right from how it was seen");
            // Undo brings the old one back, exactly
            let u = j.undo.lock().unwrap().clone().unwrap();
            assert!(matches!(u, ops::Undo::Replaced(_)));
            let back = ops::undo(&ctx, u);
            assert_eq!(wait(&back), None);
            assert_eq!(std::fs::read(&p).unwrap(), before, "{name}: put back as it was");
        }
        // left on a PNG
        let png = d.join("pic.png");
        image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([x as u8 * 6, 0, 0, 255])).save(&png).unwrap();
        // (Dolphin's stars on it stay; cleaned, they go)
        let tagged = ops::tests::tag_file(&png, "user.baloo.rating", b"8");
        run(vec![png.clone()], of(&edits_for(&[entry(&png)]), "", &How::Turn(false)));
        if tagged {
            assert_eq!(ops::tests::tag_of(&png, "user.baloo.rating").as_deref(), Some(&b"8"[..]), "turned: its stars kept");
            let own = d.join("own.png");
            std::fs::copy(&png, &own).unwrap();
            assert!(ops::tests::tag_file(&own, "user.baloo.rating", b"8"));
            run(vec![own.clone()], of(&edits_for(&[entry(&own)]), "", &How::Clean));
            assert_eq!(ops::tests::tag_of(&own, "user.baloo.rating"), None, "cleaned: they went too");
        }
        let img = image::open(&png).unwrap();
        assert_eq!((img.width(), img.height()), (20, 40));
        assert!(img.to_rgba8().get_pixel(0, 0)[0] > 200, "the right edge is on top after a left turn");
        // turned through a link: what it points to is turned, the link stays a link (#518)
        let link = d.join("pic-link.png");
        std::os::unix::fs::symlink(&png, &link).unwrap();
        run(vec![link.clone()], of(&edits_for(&[entry(&link)]), "", &How::Turn(true)));
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "still a link");
        assert_eq!(image::image_dimensions(&png).unwrap(), (40, 20), "what it points to was turned");
        // the info taken out: no camera, no EXIF, and still standing as it was seen
        let p = d.join("clean.jpg");
        photo(&p, 64, 32, 6);
        let seen = load_image(&p, 2).unwrap();
        run(vec![p.clone()], of(&edits_for(&[entry(&p)]), "", &How::Clean));
        let b = std::fs::read(&p).unwrap();
        assert!(!b.windows(7).any(|x| x == b"TestCam") && !b.windows(4).any(|x| x == b"Exif"), "no info left");
        assert!(near(&image::open(&p).unwrap(), &seen), "it stands as it was seen, without the info that stood it up");
        // a PNG stood up by its info (6): drawn upright, then its info taken out (#516)
        let png6 = d.join("turned.png");
        {
            let mut b = Vec::new();
            image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([x as u8 * 6, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
            let mut tiff: Vec<u8> = b"MM\0\x2a\0\0\0\x08".to_vec();
            tiff.extend_from_slice(&1u16.to_be_bytes());
            tiff.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0]);
            tiff.extend_from_slice(&0u32.to_be_bytes());
            let crc = |data: &[u8]| -> u32 {
                let mut c = 0xFFFF_FFFFu32;
                for &x in data {
                    c ^= x as u32;
                    for _ in 0..8 {
                        c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                    }
                }
                !c
            };
            let mut chunk = (tiff.len() as u32).to_be_bytes().to_vec();
            let mut body = b"eXIf".to_vec();
            body.extend_from_slice(&tiff);
            chunk.extend_from_slice(&body);
            chunk.extend_from_slice(&crc(&body).to_be_bytes());
            let ihdr_end = 8 + 12 + 13;
            b.splice(ihdr_end..ihdr_end, chunk);
            std::fs::write(&png6, b).unwrap();
        }
        assert_eq!(load_image(&png6, 2).unwrap().width(), 20, "its info turns it");
        run(vec![png6.clone()], of(&edits_for(&[entry(&png6)]), "", &How::Clean));
        let b = std::fs::read(&png6).unwrap();
        assert!(!b.windows(4).any(|x| x == b"eXIf"), "no info left");
        assert_eq!(image::image_dimensions(&png6).unwrap(), (20, 40), "standing as it was seen");
        // a video's info (its place, its title) taken out, its streams kept
        let t = tools();
        if t.ffmpeg && t.encoders.contains("libx264") {
            let v = d.join("trip.mp4");
            assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=2", "-f", "lavfi", "-i", "sine=duration=2", "-c:v", "libx264", "-c:a", "aac", "-metadata", "title=Secret trip", "-metadata", "location=+40.6892-074.0445/"]).arg(&v).status().unwrap().success());
            run(vec![v.clone()], of(&edits_for(&[entry(&v)]), "", &How::Clean));
            let info = String::from_utf8_lossy(&Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags:stream=codec_type", "-of", "default"]).arg(&v).output().unwrap().stdout).into_owned();
            assert!(!info.contains("Secret") && !info.contains("40.6892"), "{info}");
            assert!(info.contains("codec_type=video") && info.contains("codec_type=audio"), "{info}");
        }
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".strata")), "nothing half-made left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn edits_and_reading_text() {
        let t = tools();
        let d = scratch("edits");
        let ctx = egui::Context::default();
        let run = |src: Vec<PathBuf>, tg: &Target| -> Result<Vec<PathBuf>, String> {
            let j = start(&ctx, src, tg.clone(), 1, d.clone());
            match wait(&j) { None => Ok(j.made.lock().unwrap().clone()), Some(e) => Err(e) }
        };
        // a big photo made small enough to send, standing as it was seen
        let p = d.join("big.jpg");
        photo(&p, 4000, 2000, 6);
        let small = run(vec![p.clone()], of(&edits_for(&[entry(&p)]), "jpg", &How::Shrink)).unwrap();
        assert!(small[0].to_string_lossy().ends_with("big (small).jpg"));
        assert_eq!(image::image_dimensions(&small[0]).unwrap(), (1024, 2048));
        // what's offered
        let names = |e: &[Target]| e.iter().map(|t| t.label.clone()).collect::<Vec<_>>();
        assert!(edits_for(&[entry(&d.join("big.jpg")), entry(&small[0])]).len() >= 4);
        std::fs::create_dir(d.join("f")).unwrap();
        assert!(edits_for(&[entry(&d.join("f"))]).is_empty(), "a folder has nothing to edit");
        if t.ffmpeg {
            assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-af", "volume=0.05"]).arg(d.join("quiet.mp3")).status().unwrap().success());
            let song = d.join("quiet.mp3");
            let e = edits_for(&[entry(&song)]);
            assert!(names(&e).contains(&"Trim…".to_string()), "{:?}", names(&e));
            let cut = run(vec![song.clone()], &Target { how: How::Trim(1.0, 3.5), ..of(&e, "", &How::Trim(0.0, 0.0)).clone() }).unwrap();
            assert!(cut[0].to_string_lossy().ends_with("quiet (trimmed).mp3"));
            assert!((duration(&cut[0]).unwrap() - 2.5).abs() < 0.15, "{:?}", duration(&cut[0]));
            let even = run(vec![song.clone()], of(&e, "", &How::Even)).unwrap();
            // (louder than the quiet one it came from)
            let peak = |p: &Path| -> f64 {
                let o = Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-i"]).arg(p).args(["-af", "volumedetect", "-f", "null", "-"]).output().unwrap();
                let s = String::from_utf8_lossy(&o.stderr).into_owned();
                s.lines().find_map(|l| l.split("mean_volume:").nth(1)).and_then(|v| v.trim().trim_end_matches(" dB").parse().ok()).unwrap()
            };
            assert!(peak(&even[0]) > peak(&song) + 10.0, "{} vs {}", peak(&even[0]), peak(&song));
            if t.encoders.contains("libx264") {
                assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=25:duration=6", "-f", "lavfi", "-i", "sine=duration=6", "-c:v", "libx264", "-c:a", "aac", "-shortest"]).arg(d.join("clip.mp4")).status().unwrap().success());
                let clip = d.join("clip.mp4");
                let cut = run(vec![clip.clone()], &Target { how: How::Trim(2.0, 4.0), ..of(&edits_for(&[entry(&clip)]), "", &How::Trim(0.0, 0.0)).clone() }).unwrap();
                assert!((duration(&cut[0]).unwrap() - 2.0).abs() < 0.15, "{:?}", duration(&cut[0]));
                // (two sound tracks: both kept (#524))
                assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=25:duration=6", "-f", "lavfi", "-i", "sine=duration=6", "-f", "lavfi", "-i", "sine=frequency=220:duration=6", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-c:a", "aac", "-shortest"]).arg(d.join("two.mkv")).status().unwrap().success());
                let two = d.join("two.mkv");
                let cut = run(vec![two.clone()], &Target { how: How::Trim(1.0, 3.0), ..of(&edits_for(&[entry(&two)]), "", &How::Trim(0.0, 0.0)).clone() }).unwrap();
                let info = String::from_utf8_lossy(&Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"]).arg(&cut[0]).output().unwrap().stdout).into_owned();
                assert_eq!(info.lines().filter(|l| l.trim() == "audio").count(), 2, "{info}");
            }
        }
        // the words in a picture, and in a scanned PDF
        if t.tesseract && tools().magick.is_some() {
            let m = tools().magick.clone().unwrap();
            assert!(Command::new(&m).args(["-size", "900x200", "xc:white", "-fill", "black", "-pointsize", "64", "-annotate", "+30+120", "Hello Strata 42"]).arg(d.join("words.png")).status().unwrap().success());
            let w = d.join("words.png");
            let txt = run(vec![w.clone()], of(&targets_for(&[entry(&w)]), "txt", &How::Ocr)).unwrap();
            let s = std::fs::read_to_string(&txt[0]).unwrap();
            assert!(s.contains("Hello") && s.contains("Strata"), "{s}");
            if t.pdftoppm && Command::new(&m).arg(&w).arg(&w).arg(d.join("scan.pdf")).status().is_ok_and(|s| s.success()) {
                // (a % in its name: pdfseparate takes one for a number's place)
                let pdf = d.join("50% scan.pdf");
                std::fs::rename(d.join("scan.pdf"), &pdf).unwrap();
                let txt = run(vec![pdf.clone()], of(&targets_for(&[entry(&pdf)]), "txt", &How::Ocr)).unwrap();
                let s = std::fs::read_to_string(&txt[0]).unwrap();
                assert_eq!(s.matches("Strata").count(), 2, "both pages read: {s}");
                // a PDF for each page, then them put together again
                if t.pdfseparate && t.pdfunite {
                    let split = run(vec![pdf.clone()], of(&targets_for(&[entry(&pdf)]), "pdf", &How::SplitPdf)).unwrap();
                    let mut pages: Vec<PathBuf> = std::fs::read_dir(&split[0]).unwrap().flatten().map(|e| e.path()).collect();
                    pages.sort();
                    assert_eq!(pages.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), ["50% scan - page 1.pdf", "50% scan - page 2.pdf"]);
                    let both = targets_for(&pages.iter().map(|p| entry(p)).collect::<Vec<_>>());
                    let one = run(pages.clone(), of(&both, "pdf", &How::MergePdf)).unwrap();
                    let info = String::from_utf8_lossy(&Command::new("pdfinfo").arg(&one[0]).output().unwrap().stdout).into_owned();
                    assert!(info.contains("Pages:           2"), "{info}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// STRATA_CONVERT="<file>\t<what it's offered as>" STRATA_DEST=<folder>: one real file
    /// converted (cargo test converted_for_real -- --ignored)
    #[test]
    #[ignore]
    fn converted_for_real() {
        let (Ok(arg), Ok(dest)) = (std::env::var("STRATA_CONVERT"), std::env::var("STRATA_DEST")) else { return };
        let (file, label) = arg.split_once('\t').unwrap();
        let src = PathBuf::from(file);
        let offered = targets_for(&[entry(&src)]);
        let tg = offered.iter().find(|t| t.label == label).unwrap_or_else(|| panic!("not offered: {label}; offered {:?}", offered.iter().map(|t| &t.label).collect::<Vec<_>>()));
        let j = start(&egui::Context::default(), vec![src], tg.clone(), 1, PathBuf::from(dest));
        let r = wait(&j);
        println!("result: {r:?} {:?}", j.made.lock().unwrap());
    }

    /// a turned JPEG's info: upright, no stale preview, its size the picture's own (#517)
    #[test]
    fn turned_jpeg_info_fits_it() {
        let img = image::RgbImage::new(16, 8);
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90).encode_image(&img).unwrap();
        let mut t: Vec<u8> = b"MM\0\x2a\0\0\0\x08".to_vec();
        t.extend_from_slice(&2u16.to_be_bytes());
        t.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0]);
        t.extend_from_slice(&[0x87, 0x69, 0, 4, 0, 0, 0, 1, 0, 0, 0, 38]);
        t.extend_from_slice(&68u32.to_be_bytes());
        t.extend_from_slice(&2u16.to_be_bytes());
        t.extend_from_slice(&[0xA0, 0x02, 0, 3, 0, 0, 0, 1, 0x03, 0xE7, 0, 0]);
        t.extend_from_slice(&[0xA0, 0x03, 0, 4, 0, 0, 0, 1, 0, 0, 0x03, 0x78]);
        t.extend_from_slice(&0u32.to_be_bytes());
        t.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&t);
        let mut b = jpg[..2].to_vec();
        b.extend_from_slice(&[0xFF, 0xE1]);
        b.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        b.extend_from_slice(&app1);
        b.extend_from_slice(&jpg[2..]);
        jpeg_upright(&mut b);
        assert_eq!(jpeg_orientation(&b), 1);
        let tiff = 2 + 4 + 6;
        let be32 = |at: usize| u32::from_be_bytes(b[tiff + at..tiff + at + 4].try_into().unwrap());
        assert_eq!(be32(34), 0, "the old preview let go of");
        assert_eq!(u16::from_be_bytes([b[tiff + 48], b[tiff + 49]]), 16, "width");
        assert_eq!(be32(60), 8, "height");
    }

    /// a 16-bit TIFF saved again stays 16-bit (#515)
    #[test]
    fn deep_tiffs_stay_deep() {
        let d = scratch("deep-tiff");
        let out = d.join("deep.tiff");
        let img = image::DynamicImage::ImageRgb16(image::ImageBuffer::from_fn(4, 3, |x, _| image::Rgb([x as u16 * 1000 + 7, 3, 65535])));
        save_image(img, &out, "tiff", 1).unwrap();
        let back = image::open(&out).unwrap();
        assert_eq!(back.color(), image::ColorType::Rgba16);
        assert_eq!(back.to_rgba16().get_pixel(1, 0)[0], 1007, "no tone lost");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    /// a moving WebP and a TIFF with pages are told from still ones (#514)
    fn moving_and_paged_pictures_are_told() {
        let mut still = Vec::new();
        image::RgbaImage::new(3, 2).write_to(&mut std::io::Cursor::new(&mut still), image::ImageFormat::Tiff).unwrap();
        assert!(!many_pictures(&still, "tiff"));
        // (a second page: the first one's "next" pointing somewhere)
        let mut paged = still.clone();
        let first = u32::from_le_bytes(paged[4..8].try_into().unwrap()) as usize;
        let n = u16::from_le_bytes(paged[first..first + 2].try_into().unwrap()) as usize;
        paged[first + 2 + 12 * n..first + 6 + 12 * n].copy_from_slice(&(first as u32).to_le_bytes());
        assert!(many_pictures(&paged, "tiff"));
        let mut anim = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0\0\0\0\0\0\0".to_vec();
        assert!(many_pictures(&anim, "webp"));
        anim[20] = 0x10;
        assert!(!many_pictures(&anim, "webp"));
        let mut plain = Vec::new();
        image::RgbaImage::new(3, 2).write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut plain)).unwrap();
        assert!(!many_pictures(&plain, "webp"));
    }

    #[test]
    /// picked from two folders (Starred, a search): each the one picked, a name twice kept twice (#131)
    fn mixed_folders_pack_what_was_picked() {
        let d = scratch("arch-mixed");
        let ctx = egui::Context::default();
        for (f, t) in [("A/one.txt", "A one"), ("A/two.txt", "A two (not picked)"), ("B/two.txt", "B two"), ("B/one.txt", "B one")] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), t).unwrap();
        }
        let srcs = vec![d.join("A/one.txt"), d.join("B/two.txt"), d.join("B/one.txt")];
        let all = targets_for(&srcs.iter().map(|p| entry(p)).collect::<Vec<_>>());
        let tg = of(&all, "tar.gz", &How::Pack).clone();
        if tg.missing.is_some() {
            return;
        }
        let out = d.join("out");
        std::fs::create_dir(&out).unwrap();
        assert_eq!(wait(&start(&ctx, srcs, tg, 1, out.clone())), None);
        let arc = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".tar.gz")).expect("made");
        let x = d.join("x");
        std::fs::create_dir(&x).unwrap();
        assert_eq!(wait(&extract(&ctx, vec![arc], x.clone())), None);
        let mut got: Vec<(String, String)> = Vec::new();
        fn walk(p: &Path, got: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                if e.path().is_dir() { walk(&e.path(), got) } else { got.push((e.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).unwrap())) }
            }
        }
        walk(&x, &mut got);
        got.sort();
        assert_eq!(got, [("one (1).txt".to_string(), "B one".to_string()), ("one.txt".into(), "A one".into()), ("two.txt".into(), "B two".into())]);
        assert_eq!(std::fs::read_to_string(d.join("A/two.txt")).unwrap(), "A two (not picked)");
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

    /// one of several that can't be done: the ones after it still are, and it is named
    #[test]
    fn one_that_fails_stops_none_of_the_others() {
        let d = scratch("goes-on");
        let ctx = egui::Context::default();
        for n in ["a.png", "c.png"] {
            image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 90, 200, 255])).save(d.join(n)).unwrap();
        }
        std::fs::write(d.join("b.png"), "no picture").unwrap();
        let srcs: Vec<PathBuf> = ["a.png", "b.png", "c.png"].iter().map(|n| d.join(n)).collect();
        let tg = of(&targets_for(&srcs.iter().map(|p| entry(p)).collect::<Vec<_>>()), "jpg", &How::Image).clone();
        let said = wait(&start(&ctx, srcs.clone(), tg.clone(), 1, d.clone())).expect("the broken one is told");
        assert!(said.contains("b.png"), "{said}");
        assert!(d.join("a.jpg").is_file() && d.join("c.jpg").is_file() && !d.join("b.jpg").exists());
        // …alone: only what went wrong
        let said = wait(&start(&ctx, vec![srcs[1].clone()], tg.clone(), 1, d.clone())).unwrap();
        assert!(!said.starts_with("“b.png”: "), "{said}");
        // …inside a folder
        std::fs::create_dir(d.join("Pics")).unwrap();
        for p in &srcs {
            std::fs::copy(p, d.join("Pics").join(p.file_name().unwrap())).unwrap();
        }
        let said = wait(&start_inside(&ctx, vec![d.join("Pics")], Kind::Image, tg, 1, false)).expect("told there too");
        assert!(said.contains("b.png"), "{said}");
        assert!(d.join("Pics (jpg)/a.jpg").is_file() && d.join("Pics (jpg)/c.jpg").is_file());
        // …and archives
        if pack_missing(tools(), "zip").is_none() {
            std::fs::write(d.join("x.txt"), "x").unwrap();
            std::fs::write(d.join("z.txt"), "z").unwrap();
            for n in ["x", "z"] {
                let one = targets_for(&[entry(&d.join(format!("{n}.txt")))]);
                assert_eq!(wait(&start(&ctx, vec![d.join(format!("{n}.txt"))], of(&one, "zip", &How::Pack).clone(), 1, d.clone())), None);
            }
            std::fs::write(d.join("y.zip"), "no archive").unwrap();
            let out = d.join("out");
            std::fs::create_dir(&out).unwrap();
            let j = extract(&ctx, ["x.zip", "y.zip", "z.zip"].iter().map(|n| d.join(n)).collect(), out.clone());
            let said = wait(&j).expect("the broken archive is told");
            assert!(said.contains("y.zip"), "{said}");
            assert!(out.join("x.txt").is_file() && out.join("z.txt").is_file());
            assert_eq!(j.made.lock().unwrap().len(), 2);
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2, "nothing half made is left");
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
        let (found, capped) = scan_inside(&[d.join("Album")]);
        assert!(!capped);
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
