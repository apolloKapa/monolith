//! Compress: videos, sound and pictures made smaller, by how much you want to keep of them or to
//! fit a size (a chat's limit). Each keeps its kind where that can be small (an MP4 stays an MP4);
//! what can't becomes the common one that can: WAV and FLAC an MP3, AVI and the like an MP4, PNG a
//! WebP. One that wouldn't get smaller is left alone, and it is said.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;

use crate::convert::{self, argv, ffmpeg_with, input_of, tools};
use crate::dir::Entry;
use crate::i18n::{tr, trf};
use crate::mime::Kind;
use crate::ops::{self, Job};
use crate::util;

/// a chat's or a mail's size, in MB
pub const SIZES: [f64; 4] = [10.0, 25.0, 50.0, 100.0];
pub const HEIGHTS: [u32; 4] = [0, 1080, 720, 480];
/// a level that is a size to fit
pub const FIT: u8 = 3;

/// how it's wanted: remembered for the next time
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    /// 0 light, 1 balanced, 2 small, 3 (FIT) each file under `mb`
    pub level: u8,
    pub mb: f64,
    /// a video's shorter side at most (0: worked out)
    pub height: u32,
    /// the original goes to the trash and the small one takes its place
    pub replace: bool,
}

impl Default for Want {
    fn default() -> Self {
        Want { level: 1, mb: SIZES[0], height: 0, replace: false }
    }
}

impl Want {
    pub fn read(j: &serde_json::Value) -> Want {
        let d = Want::default();
        Want {
            level: j["level"].as_u64().map_or(d.level, |l| l.min(FIT as u64) as u8),
            mb: j["mb"].as_f64().filter(|m| (0.1..=100_000.0).contains(m)).unwrap_or(d.mb),
            height: j["height"].as_u64().map(|h| h as u32).filter(|h| HEIGHTS.contains(h)).unwrap_or(d.height),
            replace: j["replace"].as_bool().unwrap_or(d.replace),
        }
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "level": self.level, "mb": self.mb, "height": self.height, "replace": self.replace })
    }

    fn room(&self) -> Option<u64> {
        (self.level == FIT).then_some((self.mb * 1e6) as u64)
    }

    /// the size to fit, as it was typed
    fn said(&self) -> String {
        format!("{} MB", mb_text(self.mb))
    }

    fn of<T: Copy>(&self, v: [T; 3]) -> T {
        v[self.level.min(2) as usize]
    }
}

const SOUND: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "aiff", "aif", "wma", "ape", "wv"];
const VIDEO: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts", "3gp", "ogv"]; // (not words)
const PICTURE: &[&str] = &["jpg", "png", "webp", "bmp"];

/// a file this can make smaller
pub fn takes(e: &Entry) -> bool {
    let ext = convert::ext_of(&e.name);
    !e.is_dir && e.origin.is_none() && match e.kind {
        Kind::Audio => SOUND.contains(&ext.as_str()),
        Kind::Video => VIDEO.contains(&ext.as_str()),
        Kind::Image => PICTURE.contains(&ext.as_str()),
        _ => false,
    }
}

/// what's missing for these, when something is
pub fn missing(entries: &[Entry]) -> Option<String> {
    let t = tools();
    if entries.iter().all(|e| e.kind == Kind::Image) {
        None
    } else if !t.ffmpeg {
        Some(tr("needs ffmpeg").into())
    } else if !t.ffprobe {
        Some(tr("needs ffprobe").into())
    } else {
        None
    }
}

/// what of these becomes another kind: "WAV → MP3"
pub fn turns(entries: &[Entry]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in entries {
        let from = convert::ext_of(&e.name);
        let to = becomes(&from, e.kind);
        let s = format!("{} → {}", from.to_uppercase(), to.to_uppercase());
        if to != from && !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

pub fn target(w: Want) -> convert::Target {
    convert::Target { label: String::new(), ext: String::new(), group: convert::Group::Edit, how: convert::How::Smaller(w), missing: None }
}

pub fn mb_text(mb: f64) -> String {
    format!("{}", (mb * 100.0).round() / 100.0)
}

/// a size as typed ("10", "9.5", "9,5"), in MB
pub fn mb_of(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase();
    t.trim_end_matches("mb").trim().replace(',', ".").parse::<f64>().ok().filter(|m| (0.1..=100_000.0).contains(m))
}

/// what became of one
pub enum Outcome {
    /// where it is, its size before and after
    Made(PathBuf, u64, u64),
    /// it wouldn't get smaller, or it fits already
    Fine,
}

/// what ffprobe says of a recording
#[derive(Debug, Default)]
struct About {
    len: f64,
    /// how many sound tracks, the first one's kind, kbit/s (0: not said) and channels
    tracks: usize,
    codec: String,
    rate: f64,
    channels: u64,
}

fn about(path: &Path, name: &str) -> Result<About, String> {
    if convert::is_a_list(path) {
        return Err(tr("That is a list of other files, not a recording").into());
    }
    let unsaid = || trf("Couldn't tell how long “{}” is", &[&name]);
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-protocol_whitelist", "file", "-show_entries", "format=duration,bit_rate:stream=codec_type,codec_name,bit_rate,channels", "-of", "json"]).arg(path).stderr(std::process::Stdio::null());
    let o = util::output_within(&mut c, std::time::Duration::from_secs(20)).ok_or_else(unsaid)?;
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|_| unsaid())?;
    let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite() && *n > 0.0);
    let len = num(&j["format"]["duration"]).ok_or_else(unsaid)?;
    let streams: Vec<&serde_json::Value> = j["streams"].as_array().into_iter().flatten().collect();
    let sound: Vec<&&serde_json::Value> = streams.iter().filter(|s| s["codec_type"] == "audio").collect();
    let first = sound.first();
    // (a sound file says it for the whole of it, when its track doesn't)
    let whole = || num(&j["format"]["bit_rate"]).filter(|_| !streams.iter().any(|s| s["codec_type"] == "video"));
    Ok(About {
        len,
        tracks: sound.len(),
        codec: first.and_then(|s| s["codec_name"].as_str()).unwrap_or("").into(),
        rate: first.and_then(|s| num(&s["bit_rate"])).or_else(whole).unwrap_or(0.0) / 1000.0,
        channels: first.and_then(|s| s["channels"].as_u64()).unwrap_or(2),
    })
}

/// the kind it's made into
fn becomes(from: &str, kind: Kind) -> &str {
    let t = tools();
    match kind {
        Kind::Video if ["mp4", "m4v", "mov", "mkv", "webm"].contains(&from) => from,
        Kind::Video => "mp4",
        Kind::Audio if ["mp3", "m4a", "aac", "ogg", "opus"].contains(&from) => from,
        Kind::Audio if from == "oga" => "ogg",
        Kind::Audio => if t.encoders.contains("libmp3lame") { "mp3" } else { "m4a" },
        _ if from == "jpg" => "jpg",
        _ => if t.magick.is_some() || t.encoders.contains("libwebp") { "webp" } else { "jpg" },
    }
}

fn weight(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// a video no larger than this along its shorter side (one held upright too), its sides even
fn scale(height: u32) -> String {
    match height {
        0 => "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
        h => format!("scale='if(gt(iw,ih),-2,trunc(min({h},iw)/2)*2)':'if(gt(iw,ih),trunc(min({h},ih)/2)*2,-2)':flags=lanczos"),
    }
}

/// what goes from the old video into the new one: the picture, every sound track, and the
/// subtitles where the same kind of file takes them again
fn tracks(from: &str, to: &str) -> Vec<std::ffi::OsString> {
    let mut a = argv(&["-map", "0:V:0", "-map", "0:a?"]);
    if from == to && to != "webm" {
        a.extend(argv(&["-map", "0:s?", "-c:s", "copy"]));
        if to == "mkv" {
            a.extend(argv(&["-map", "0:t?", "-c:t", "copy"]));
        }
    }
    a
}

fn video(job: &Job, base: u64, work: &Path, input: &Path, from: &str, to: &str, name: &str, out: &Path, w: &Want) -> Result<(), String> {
    let t = tools();
    let i = about(input, name)?;
    let webm = to == "webm";
    let codec = if webm { "libvpx-vp9" } else { convert::h264(t) };
    if webm && !t.encoders.contains(codec) {
        return Err(trf("this ffmpeg has no {}", &[&codec]));
    }
    let two = webm || codec == "libx264";
    let sound = |kbit: u32| -> Vec<std::ffi::OsString> {
        // (as good as asked for already, in a kind the file takes: as it is, not made worse for nothing)
        let kept = if webm { i.codec == "opus" } else { i.codec == "aac" };
        if i.tracks == 1 && kept && i.rate > 0.0 && i.rate <= kbit as f64 * 1.1 {
            return argv(&["-c:a", "copy"]);
        }
        argv(&["-c:a", if webm { "libopus" } else { "aac" }, "-b:a", &format!("{kbit}k")])
    };
    let speed: &[&str] = if webm { &["-row-mt", "1", "-deadline", "good", "-cpu-used", "4"] } else if codec == "libx264" { &["-preset", "medium"] } else { &[] };
    let front: &[&str] = if ["mp4", "m4v", "mov"].contains(&to) { &["-movflags", "+faststart"] } else { &[] };
    let Some(room) = w.room() else {
        let height = if w.height == 0 && w.level == 2 { 720 } else { w.height };
        let mut a = input_of(input);
        a.extend(tracks(from, to));
        a.extend(argv(&["-c:v", codec, "-vf", &scale(height), "-pix_fmt", "yuv420p"]));
        a.extend(argv(speed));
        a.extend(argv(&match codec {
            "libx264" => vec!["-crf", w.of(["23", "28", "31"])],
            "libvpx-vp9" => vec!["-crf", w.of(["32", "38", "43"]), "-b:v", "0"],
            "libopenh264" => vec!["-b:v", w.of(["3500k", "1800k", "900k"])],
            _ => vec!["-q:v", w.of(["5", "8", "12"])],
        }));
        a.extend(sound(w.of([160, 128, 96])));
        a.extend(argv(front));
        a.push(out.into());
        return ffmpeg_with(job, base, Some(i.len), (0.0, 1.0), &a);
    };
    // (to fit: what each second may take, less the sound, in two passes so that it lands there)
    let rate = room as f64 * 8.0 / 1000.0 / i.len;
    const LEAST: f64 = 100.0;
    let kbit = if i.tracks == 0 { 0 } else if rate > 2000.0 { 128 } else if rate > 800.0 { 96 } else if rate > 300.0 { 64 } else { 48 };
    for squeeze in [0.97, 0.9, 0.8, 0.65] {
        let v = (rate * squeeze - kbit as f64 * i.tracks as f64).floor();
        if v < LEAST {
            break;
        }
        let height = if w.height > 0 { w.height } else if v < 600.0 { 480 } else if v < 1800.0 { 720 } else if v < 5000.0 { 1080 } else { 0 };
        let (vf, b, log) = (scale(height), format!("{v}k"), work.join("pass"));
        let mut common = argv(&["-c:v", codec, "-b:v", &b, "-vf", &vf, "-pix_fmt", "yuv420p"]);
        common.extend(argv(speed));
        let pass = |n: &str| -> Vec<std::ffi::OsString> {
            let mut p = argv(&["-pass", n, "-passlogfile"]);
            p.push(log.clone().into());
            p
        };
        if two {
            let mut a = input_of(input);
            a.extend(argv(&["-map", "0:V:0"]));
            a.extend(common.clone());
            a.extend(pass("1"));
            a.extend(argv(&["-an", "-f", "null", "-"]));
            ffmpeg_with(job, base, Some(i.len), (0.0, 0.4), &a)?;
        }
        let mut a = input_of(input);
        a.extend(tracks(from, to));
        a.extend(common);
        if two {
            a.extend(pass("2"));
        }
        a.extend(sound(kbit.max(48)));
        a.extend(argv(front));
        a.push(out.into());
        ffmpeg_with(job, base, Some(i.len), (if two { 0.4 } else { 0.0 }, 1.0), &a)?;
        if weight(out) <= room {
            return Ok(());
        }
    }
    let fit = room as f64 * 8.0 / 1000.0 * 0.97 / (LEAST + 48.0 * i.tracks as f64) / 60.0;
    Err(trf("“{}” is too long for {} (about {} minutes fit)", &[&name, &w.said(), &(fit.floor() as u64)]))
}

const MP3_RATES: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

/// false: it wouldn't get any smaller
fn sound(job: &Job, base: u64, input: &Path, to: &str, name: &str, out: &Path, w: &Want) -> Result<bool, String> {
    let i = about(input, name)?;
    let (codec, levels, least) = match to {
        "mp3" => ("libmp3lame", [192, 128, 80], 32),
        "ogg" => ("libvorbis", [160, 112, 80], 48),
        "opus" => ("libopus", [128, 96, 56], 12),
        _ => ("aac", [160, 128, 80], 32),
    };
    if !tools().encoders.contains(codec) {
        return Err(trf("this ffmpeg has no {}", &[&codec]));
    }
    let room = w.room();
    let mut kbit = match room {
        None => {
            let b = w.of(levels);
            if i.channels == 1 { (b * 6 / 10).max(least) } else { b }
        }
        Some(room) => {
            let b = (room as f64 * 8.0 / 1000.0 * 0.97 / i.len).floor() as u32;
            if b < least {
                return Err(trf("“{}” is too long for {} (about {} minutes fit)", &[&name, &w.said(), &((room as f64 * 8.0 / 1000.0 * 0.97 / least as f64 / 60.0).floor() as u64)]));
            }
            b.min(320)
        }
    };
    if to == "mp3" {
        kbit = MP3_RATES.into_iter().rev().find(|r| *r <= kbit).unwrap_or(MP3_RATES[0]);
    }
    if room.is_none() && i.rate > 0.0 && kbit as f64 >= i.rate * 0.95 {
        return Ok(false);
    }
    // (its cover picture along, where the kind takes one; without it when that's what is too much)
    for cover in [["mp3", "m4a"].contains(&to), false] {
        let mut a = input_of(input);
        a.extend(argv(&["-map", "0:a:0"]));
        a.extend(if cover { argv(&["-map", "0:v?", "-c:v", "copy", "-disposition:v", "attached_pic"]) } else { argv(&["-vn"]) });
        a.extend(argv(&["-map_metadata", "0", "-c:a", codec, "-b:a", &format!("{kbit}k")]));
        if kbit < 56 && i.channels > 1 {
            a.extend(argv(&["-ac", "1"]));
        }
        if to == "mp3" {
            a.extend(argv(&["-id3v2_version", "3"]));
        }
        a.push(out.into());
        let r = ffmpeg_with(job, base, Some(i.len), (0.0, 1.0), &a);
        job.check_stop()?;
        match r {
            Ok(()) if room.is_none_or(|r| weight(out) <= r) => return Ok(true),
            Err(e) if !cover => return Err(e),
            _ => { let _ = std::fs::remove_file(out); }
        }
    }
    Err(trf("“{}” didn't fit in {}", &[&name, &w.said()]))
}

/// a picture at this quality, no larger than `side` across (0: as it is), with what it says of
/// itself (when it was taken, its colours) kept
fn picture_at(job: &Job, base: u64, input: &Path, to: &str, out: &Path, quality: u8, side: u32) -> Result<(), String> {
    let t = tools();
    if let Some(m) = t.magick {
        let mut c = Command::new(m);
        c.arg(input).arg("-auto-orient");
        if side > 0 {
            c.args(["-resize", &format!("{side}x{side}>")]);
        }
        if to == "jpg" {
            c.args(["-background", "white", "-flatten", "-sampling-factor", "4:2:0", "-interlace", "Plane"]); // (not words)
        }
        c.args(["-quality", &quality.to_string()]).arg(out);
        return ops::run(job, &mut c, |_| {});
    }
    if to == "webp" {
        let mut a = input_of(input);
        a.extend(argv(&["-frames:v", "1", "-c:v", "libwebp", "-quality", &quality.to_string()]));
        if side > 0 {
            a.extend(argv(&["-vf", &format!("scale='min({side},iw)':'min({side},ih)':force_original_aspect_ratio=decrease:flags=lanczos")]));
        }
        a.push(out.into());
        return ffmpeg_with(job, base, None, (0.0, 1.0), &a);
    }
    use image::{ImageDecoder, ImageEncoder};
    let img = convert::load_image(input, 2)?;
    let img = if side > 0 && img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::Lanczos3) } else { img };
    let rgb = convert::on_white(&img);
    let (mut exif, mut icc) = (None, None);
    if let Ok(mut d) = image::ImageReader::open(input).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string()).and_then(|r| r.into_decoder().map_err(|e| e.to_string())) {
        exif = d.exif_metadata().ok().flatten();
        icc = d.icc_profile().ok().flatten();
    }
    let f = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), quality);
    if let Some(mut x) = exif {
        // (turned already: not to be turned once more)
        let _ = image::metadata::Orientation::remove_from_exif_chunk(&mut x);
        let _ = enc.set_exif_metadata(x);
    }
    if let Some(p) = icc {
        let _ = enc.set_icc_profile(p);
    }
    enc.write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())
}

/// the most pixels a WebP has along a side
const WEBP_MOST: u32 = 16383;

/// more than one picture in it: a GIF, a WebP or a PNG that moves, whatever its name says it is
fn moves(b: &[u8]) -> bool {
    // (a PNG says so before its picture begins; its colours may stand before that, at any length)
    let png = b.starts_with(b"\x89PNG") && {
        let head = b.windows(4).position(|w| w == b"IDAT").unwrap_or(b.len());
        b[..head].windows(4).any(|w| w == b"acTL")
    };
    png || b.starts_with(b"GIF8") || convert::many_pictures(b, "webp")
}

fn picture(job: &Job, base: u64, input: &Path, to: &str, name: &str, out: &Path, w: &Want) -> Result<bool, String> {
    let b = std::fs::read(input).map_err(|e| e.to_string())?;
    // (one that moves would lose all but its first picture)
    if moves(&b) {
        return Ok(false);
    }
    // (by what it is, not by its name: a WebP or PNG saved as .jpg is common, and wasn't read)
    let size = image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|e| e.to_string()).and_then(|r| r.into_dimensions().map_err(|e| e.to_string()));
    drop(b);
    // (a WebP is no longer than this: a whole page in one screenshot is)
    let most = if to == "webp" && size.as_ref().is_ok_and(|s| s.0.max(s.1) > WEBP_MOST) { WEBP_MOST } else { 0 };
    let Some(room) = w.room() else {
        let side = w.of([0, 0, 2048]);
        picture_at(job, base, input, to, out, w.of([88, 78, 62]), if side == 0 { most } else { side })?;
        return Ok(true);
    };
    let (iw, ih) = size?;
    let mut side = if most > 0 { most } else { iw.max(ih) };
    for k in 0..12 {
        job.check_stop()?;
        if k > 3 {
            side = side * 3 / 4;
        }
        picture_at(job, base, input, to, out, [88, 80, 70, 60][k.min(3)], if k > 3 { side.max(64) } else { most })?;
        if weight(out) <= room {
            return Ok(true);
        }
    }
    Err(trf("“{}” didn't fit in {}", &[&name, &w.said()]))
}

/// one file made smaller; the result beside it (or in its place). `base`: its part of the job's bar
pub fn one(job: &Job, base: u64, src: &Path, w: &Want, dest: &Path) -> Result<Outcome, String> {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    job.note(&name);
    let from = convert::ext_of(&name);
    let kind = crate::mime::kind_of(crate::mime::db().of_name(&name));
    let before = weight(src);
    if w.room().is_some_and(|r| before <= r) {
        return Ok(Outcome::Fine);
    }
    let to = becomes(&from, kind).to_string();
    let work = convert::WorkDir::new(dest)?;
    let input = work.0.join(format!("in.{from}"));
    std::os::unix::fs::symlink(src, &input).map_err(|e| e.to_string())?;
    let out = work.0.join(format!("out.{to}"));
    let made = match kind {
        Kind::Video => video(job, base, &work.0, &input, &from, &to, &name, &out, w).map(|_| true)?,
        Kind::Audio => sound(job, base, &input, &to, &name, &out, w)?,
        _ => picture(job, base, &input, &to, &name, &out, w)?,
    };
    job.check_stop()?;
    if !made {
        return Ok(Outcome::Fine);
    }
    let after = weight(&out);
    if after == 0 {
        return Err(trf("“{}” couldn't be compressed", &[&name]));
    }
    // (hardly smaller: not worth losing any of it)
    if w.room().is_none() && after as f64 > before as f64 * 0.95 {
        return Ok(Outcome::Fine);
    }
    let at = if w.replace {
        // (when it was made stays what it was)
        if let Ok(t) = std::fs::metadata(src).and_then(|m| m.modified()) {
            let _ = std::fs::File::options().write(true).open(&out).and_then(|f| f.set_modified(t));
        }
        convert::replace_as(job, src, &out, &to)?
    } else {
        convert::keep(&out, dest, &format!("{} (small).{to}", util::split_ext(&name).0))? // (not words)
    };
    Ok(Outcome::Made(at, before, after))
}

/// all of them, one after the other: one that can't be done doesn't keep the others from it
pub fn all(job: &Job, sources: &[PathBuf], w: &Want, dest: &Path, made: &mut Vec<PathBuf>) -> Result<(), String> {
    let n = sources.len();
    job.total.store(n as u64 * 1000, Ordering::Relaxed);
    job.items.store(n as u64, Ordering::Relaxed);
    let (mut before, mut after, mut fine) = (0, 0, 0usize);
    let mut wrong: Vec<String> = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        job.check_stop()?;
        let base = i as u64 * 1000;
        job.done.store(base, Ordering::Relaxed);
        match one(job, base, src, w, dest) {
            Ok(Outcome::Made(at, b, a)) => {
                made.push(at);
                before += b;
                after += a;
            }
            Ok(Outcome::Fine) => fine += 1,
            Err(e) => {
                job.check_stop()?;
                wrong.push(e);
            }
        }
        job.done.store(base + 1000, Ordering::Relaxed);
        job.items_done.store(i as u64 + 1, Ordering::Relaxed);
    }
    if let Some(e) = wrong.first() {
        return Err(if n == 1 { e.clone() } else { trf("{} of {} couldn't be compressed. {}", &[&wrong.len(), &n, e]) });
    }
    let already = match fine {
        0 => String::new(),
        _ if n == 1 && w.room().is_some() => tr("It's under that size already: left as it is").into(),
        _ if n == 1 => tr("It wouldn't get smaller: left as it is").into(),
        _ => trf("Left as they were: {}", &[&fine]),
    };
    *job.said.lock().unwrap() = Some(if made.is_empty() { already } else {
        let s = trf("{} → {}, {} % smaller", &[&util::size_text(before), &util::size_text(after), &(100 - (after * 100).div_ceil(before.max(1)).min(100))]);
        if already.is_empty() { s } else { format!("{s}. {already}") }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::start;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("strata-small-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ff(args: &[&str], out: &Path) {
        let s = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap();
        assert!(s.success(), "{}", out.display());
    }

    /// what it made, and what it says of it
    fn run(files: &[PathBuf], w: Want) -> Result<(Vec<PathBuf>, String), String> {
        let j = start(&egui::Context::default(), files.to_vec(), target(w), 1, files[0].parent().unwrap().to_path_buf());
        while !j.finished.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if let Some(e) = j.error.lock().unwrap().clone() {
            return Err(e);
        }
        let v = (j.made.lock().unwrap().clone(), j.said.lock().unwrap().clone().unwrap_or_default());
        Ok(v)
    }

    fn says(p: &Path, what: &str) -> String {
        let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", what, "-of", "csv=p=0"]).arg(p).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().replace('\n', " ")
    }

    fn nothing_left(d: &Path) {
        let left: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(".strata")).collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn sizes_are_read_as_typed() {
        for (t, m) in [("10", Some(10.0)), (" 9,5 ", Some(9.5)), ("25 MB", Some(25.0)), ("0", None), ("-3", None), ("", None), ("nan", None), ("inf", None)] {
            assert_eq!(mb_of(t), m, "{t}");
        }
        let w = Want { level: 3, mb: 25.0, height: 720, replace: true };
        assert_eq!(Want::read(&w.json()), w);
        assert_eq!(Want::read(&serde_json::json!({ "level": 99, "mb": -4, "height": 5 })), Want { level: 3, ..Want::default() });
    }

    #[test]
    fn videos_get_smaller() {
        if !tools().ffmpeg || !tools().ffprobe || !tools().encoders.contains("libx264") {
            return;
        }
        let d = scratch("video");
        // (a recording as a game's: large, two sound tracks; held upright; without sound; an odd size)
        let clip = d.join("a clip's name.mp4");
        ff(&["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=6", "-f", "lavfi", "-i", "sine=440:d=6", "-f", "lavfi", "-i", "sine=880:d=6", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"], &clip);
        let up = d.join("up.mkv");
        ff(&["-f", "lavfi", "-i", "testsrc2=s=720x1281:r=30:d=3", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "5", "-pix_fmt", "yuv444p"], &up);
        let avi = d.join("old.avi");
        ff(&["-f", "lavfi", "-i", "testsrc2=s=640x480:r=25:d=3", "-f", "lavfi", "-i", "sine=440:d=3", "-c:v", "mpeg4", "-q:v", "1", "-c:a", "libmp3lame", "-b:a", "256k"], &avi);
        let mut last = weight(&clip);
        for level in 0..3 {
            let (made, said) = run(&[clip.clone()], Want { level, ..Want::default() }).unwrap();
            assert!(weight(&made[0]) < last, "level {level}: {} of {last}", weight(&made[0]));
            last = weight(&made[0]);
            assert!(said.contains('→') && said.contains('%'), "{said}");
            assert_eq!(says(&made[0], "stream=codec_type").matches("audio").count(), 2, "both sound tracks kept");
        }
        // (to a size, and there: not far under it either)
        let (made, _) = run(&[clip.clone()], Want { level: FIT, mb: 1.0, ..Want::default() }).unwrap();
        let got = weight(&made[0]);
        assert!(got <= 1_000_000 && got > 600_000, "{got}");
        let (made, _) = run(&[up.clone()], Want { height: 480, ..Want::default() }).unwrap();
        assert!(says(&made[0], "stream=width,height").starts_with("480,"), "{}", says(&made[0], "stream=width,height"));
        run(&[up.clone()], Want { level: 0, ..Want::default() }).unwrap();
        // (one under the size already, one that can't be that small, and the rest all the same)
        let (made, said) = run(&[avi.clone()], Want { level: FIT, mb: 100.0, ..Want::default() }).unwrap();
        assert!(made.is_empty() && !said.is_empty(), "{said}");
        assert!(run(&[clip.clone()], Want { level: FIT, mb: 0.1, ..Want::default() }).unwrap_err().contains("too long"));
        // (in its place, as another kind: Undo gives the old one back)
        let was = std::fs::read(&avi).unwrap();
        let ctx = egui::Context::default();
        let j = start(&ctx, vec![avi.clone()], target(Want { replace: true, ..Want::default() }), 1, d.clone());
        while !j.finished.load(Ordering::SeqCst) { std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!(j.error.lock().unwrap().is_none(), "{:?}", j.error.lock().unwrap());
        assert!(!avi.exists() && d.join("old.mp4").exists());
        let mut u = j.undo.lock().unwrap().take().unwrap();
        for back in [true, false, true] {
            let j = ops::undo(&ctx, u);
            while !j.finished.load(Ordering::SeqCst) { std::thread::sleep(std::time::Duration::from_millis(20)); }
            assert!(j.error.lock().unwrap().is_none(), "{:?}", j.error.lock().unwrap());
            assert_eq!((avi.exists(), d.join("old.mp4").exists()), (back, !back));
            u = j.undo.lock().unwrap().take().unwrap();
        }
        assert_eq!(std::fs::read(&avi).unwrap(), was);
        nothing_left(&d);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sound_gets_smaller() {
        if !tools().ffmpeg || !tools().ffprobe || !tools().encoders.contains("libmp3lame") {
            return;
        }
        let d = scratch("sound");
        let noise = ["-f", "lavfi", "-i", "anoisesrc=d=20:c=pink:a=0.4", "-ac", "2"];
        let at = |name: &str, more: &[&str]| { let p = d.join(name); ff(&[&noise[..], more].concat(), &p); p };
        let wav = at("take one.wav", &[]);
        let mp3 = at("song.mp3", &["-b:a", "320k", "-metadata", "title=Mine"]);
        let low = at("low.mp3", &["-b:a", "64k"]);
        let mut all = vec![wav.clone(), mp3.clone(), at("a.m4a", &["-c:a", "aac", "-b:a", "256k"]), at("a.flac", &[])];
        if tools().encoders.contains("libopus") { all.push(at("a.opus", &["-c:a", "libopus", "-b:a", "192k"])); }
        if tools().encoders.contains("libvorbis") { all.push(at("a.ogg", &["-c:a", "libvorbis", "-b:a", "256k"])); }
        let (made, said) = run(&[&all[..], &[low.clone()]].concat(), Want::default()).unwrap();
        assert_eq!(made.len(), all.len(), "{said}");
        assert!(said.contains("Left as they were: 1"), "{said}");
        for (m, a) in made.iter().zip(&all) {
            assert!(weight(m) < weight(a), "{}", m.display());
        }
        assert!(made[0].ends_with("take one (small).mp3"), "{}", made[0].display());
        assert!(says(&made[1], "format_tags=title").contains("Mine"));
        let (made, _) = run(&[wav.clone()], Want { level: FIT, mb: 0.2, ..Want::default() }).unwrap();
        assert!(weight(&made[0]) <= 200_000 && weight(&made[0]) > 120_000, "{}", weight(&made[0]));
        assert_eq!(run(&[low], Want::default()).unwrap().0.len(), 0);
        nothing_left(&d);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pictures_get_smaller() {
        let d = scratch("picture");
        let img = image::RgbImage::from_fn(2600, 1400, |x, y| image::Rgb([(x * y / 90 % 256) as u8, (x / 9 % 256) as u8, ((x ^ y) % 256) as u8]));
        let (jpg, png) = (d.join("photo.jpg"), d.join("shot.png"));
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::fs::File::create(&jpg).unwrap(), 98).encode_image(&img).unwrap();
        img.save(&png).unwrap();
        for w in [Want::default(), Want { level: 2, ..Want::default() }, Want { level: FIT, mb: 0.15, ..Want::default() }] {
            let (made, _) = run(&[jpg.clone(), png.clone()], w).unwrap();
            assert_eq!(made.len(), 2);
            for (m, a) in made.iter().zip([&jpg, &png]) {
                assert!(weight(m) < weight(a) && (w.level != FIT || weight(m) <= 150_000), "{w:?} {}", m.display());
            }
        }
        // (the small one in the photo's place, under its name)
        let was = weight(&jpg);
        let (made, _) = run(&[jpg.clone()], Want { replace: true, ..Want::default() }).unwrap();
        assert_eq!(made, [jpg.clone()]);
        assert!(weight(&jpg) < was);
        nothing_left(&d);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a picture from the web: what it is and what its name says are two things
    #[test]
    fn pictures_named_wrong_are_read_for_what_they_are() {
        let d = scratch("named");
        let img = image::RgbImage::from_fn(900, 700, |x, y| image::Rgb([(x * y / 90 % 256) as u8, (x / 9 % 256) as u8, ((x ^ y) % 256) as u8]));
        let named = d.join("really a png.jpg");
        img.save_with_format(&named, image::ImageFormat::Png).unwrap();
        let (made, _) = run(&[named.clone()], Want { level: FIT, mb: 0.1, ..Want::default() }).unwrap();
        assert!(weight(&made[0]) <= 100_000);
        // (one that moves keeps all of it, whatever it's called and however far in it says so)
        let frames = |p: &Path| {
            let mut e = image::codecs::gif::GifEncoder::new(std::fs::File::create(p).unwrap());
            for k in 0..3u8 { e.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(300, 300, image::Rgba([k * 80, 9, 9, 255])))).unwrap(); }
        };
        let gif = d.join("moves.png");
        frames(&gif);
        assert_eq!(run(&[gif], Want::default()).unwrap().0.len(), 0, "a GIF named .png");
        if tools().ffmpeg {
            let ap = d.join("moves too.jpg");
            ff(&["-f", "lavfi", "-i", "testsrc2=s=300x300:r=5:d=1", "-f", "apng"], &ap);
            assert_eq!(run(&[ap], Want::default()).unwrap().0.len(), 0, "a PNG that moves, named .jpg");
        }
        nothing_left(&d);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a whole page as one screenshot: longer than a WebP can be
    #[test]
    fn a_very_long_picture_gets_smaller_too() {
        let d = scratch("long");
        let png = d.join("page.png");
        image::RgbImage::from_fn(200, 17000, |x, y| image::Rgb([(x * y / 90 % 256) as u8, (x / 9 % 256) as u8, ((x ^ y) % 256) as u8])).save(&png).unwrap();
        for w in [Want::default(), Want { level: FIT, mb: 1.0, ..Want::default() }] {
            let (made, _) = run(&[png.clone()], w).unwrap();
            assert!(weight(&made[0]) > 0 && weight(&made[0]) < weight(&png), "{w:?}");
        }
        nothing_left(&d);
        let _ = std::fs::remove_dir_all(&d);
    }
}
