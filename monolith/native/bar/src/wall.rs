//! The wallpaper: Monolith's own (Settings → Wallpaper; a monitor's own when it has one; a video's
//! still frame, the one the shell keeps), cropped to fill the monitor. Decoded on a thread of its
//! own (a 4K JPEG takes a moment), at the monitor's size: the picture itself isn't kept.

use std::path::PathBuf;
use std::time::SystemTime;

use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

fn settings() -> String { format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default()) }

pub fn stamp() -> Option<SystemTime> { std::fs::metadata(settings()).ok()?.modified().ok() }

/// a video or an animated picture (shown as "Live")
pub fn is_live(p: &str) -> bool { let l = p.to_lowercase(); [".mp4", ".webm", ".mkv", ".mov", ".gif"].iter().any(|e| l.ends_with(e)) }
/// the file to show for a wallpaper: itself, or the still the shell made of a video
pub fn still_of(p: &str) -> String {
    let l = p.to_lowercase();
    if [".mp4", ".webm", ".mkv", ".mov"].iter().any(|e| l.ends_with(e)) { format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", std::env::var("HOME").unwrap_or_default(), md5::compute(p.as_bytes())) } else { p.to_string() }
}

/// the picture for a monitor (by its name)
pub fn path_for(output: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    let w = &v["wallpaper"];
    let p = w["screens"][output].as_str().filter(|s| !s.is_empty()).or(w["path"].as_str())?.to_string();
    let lower = p.to_lowercase();
    if [".mp4", ".webm", ".mkv", ".mov"].iter().any(|e| lower.ends_with(e)) {
        // (a video: the still the shell made of it)
        let home = std::env::var("HOME").unwrap_or_default();
        return Some(PathBuf::from(format!("{home}/.cache/monolith/live-thumbs/{:x}.jpg", md5::compute(p.as_bytes()))));
    }
    Some(PathBuf::from(p))
}

pub fn decode(path: &PathBuf) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { return Pixmap::decode_png(&bytes).ok(); }
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(&bytes), opts);
    let data = d.decode().ok()?;
    let info = d.info()?;
    Pixmap::from_vec(data, IntSize::from_wh(info.width as u32, info.height as u32)?)
}

/// the picture `w` x `h`, cropped to fill, in the buffers' order (B, G, R, A)
pub fn render(path: &PathBuf, w: u32, h: u32) -> Option<Vec<u8>> {
    let src = decode(path)?;
    let mut out = Pixmap::new(w, h)?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    drop(src);
    let mut v = out.take();
    for px in v.chunks_exact_mut(4) { px.swap(0, 2); }
    Some(v)
}

/// a picture drawn small (`w` x `h`, cropped to fill): the blurred washes are these drawn big
pub fn render_pixmap(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    Some(out)
}
