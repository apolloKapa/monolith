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

/// the video (or animated picture) a monitor's wallpaper is, when it's one: played over its still
pub fn live_for(output: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    let w = &v["wallpaper"];
    let p = w["screens"][output].as_str().filter(|s| !s.is_empty()).or(w["path"].as_str())?;
    (is_live(p) && std::path::Path::new(p).is_file()).then(|| PathBuf::from(p))
}

/// A video wallpaper playing: ffmpeg decodes it (on the graphics card where it can), cropped to
/// fill the monitor, 30 pictures a second, over and over, and a thread hands each picture to the
/// shell (`tx`: the monitor, which playing this is, the picture). The next one is read only when
/// the shell gives the picture's memory back (`back`): held while the wallpaper isn't on screen,
/// ffmpeg waits with its pipe full and does nothing.
pub struct Live { pub src: PathBuf, pub size: (u32, u32), pub turn: u32, child: std::process::Child, pub back: std::sync::mpsc::Sender<Vec<u8>>,
    /// the picture on screen, kept until the screen has shown it
    pub held: Option<Vec<u8>> }

impl Drop for Live {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

pub type LiveFrame = (String, u32, Vec<u8>);

pub fn play(src: PathBuf, w: u32, h: u32, turn: u32, name: String, tx: calloop::channel::Sender<LiveFrame>) -> Option<Live> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    if w == 0 || h == 0 { return None; }
    let vf = format!("fps=30,scale={w}:{h}:force_original_aspect_ratio=increase:flags=bilinear,crop={w}:{h}");
    let mut child = Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-loglevel", "error", "-hwaccel", "auto", "-stream_loop", "-1", "-i"]).arg(&src)
        .args(["-an", "-sn", "-vf", &vf, "-pix_fmt", "bgr0", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    {
        // (a bigger pipe: a picture is megabytes)
        use std::os::fd::AsRawFd;
        unsafe { libc::fcntl(out.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20); }
    }
    let (back, free) = std::sync::mpsc::channel::<Vec<u8>>();
    let n = w as usize * h as usize * 4;
    let _ = std::thread::Builder::new().name("livewall".into()).spawn(move || {
        let mut buf = vec![0u8; n];
        let step = Duration::from_micros(33_333);
        let mut next = Instant::now();
        loop {
            if out.read_exact(&mut buf).is_err() { return; }
            let now = Instant::now();
            if next > now { std::thread::sleep(next - now); next += step; } else { next = now + step; }
            if tx.send((name.clone(), turn, buf)).is_err() { return; }
            buf = match free.recv() { Ok(b) if b.len() == n => b, Ok(_) => vec![0u8; n], Err(_) => return };
        }
    });
    Some(Live { src, size: (w, h), turn, child, back, held: None })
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

// ── one wallpaper giving way to the next (Settings → Wallpaper → Transition) ──

/// the transitions there are (wallpaper.transition; "random" picks one of them each time)
pub const TRANSITIONS: &[&str] = &["fade", "slide", "wipe", "grow", "shuffle"];

/// the transition wanted and how long it takes, None with it (or animations) off
pub fn transition(v: &serde_json::Value) -> Option<(&'static str, f32)> {
    if !crate::draw::animations_on() { return None; }
    let w = &v["wallpaper"];
    let ms = w["transitionMs"].as_f64().unwrap_or(700.0).clamp(100.0, 5000.0) as f32;
    let kind = match w["transition"].as_str().unwrap_or("fade") {
        "none" => return None,
        "random" => { let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize / 1000).unwrap_or(0); TRANSITIONS[n % TRANSITIONS.len()] }
        k => TRANSITIONS.iter().copied().find(|t| *t == k).unwrap_or("fade"),
    };
    Some((kind, ms))
}

/// `a` towards `b` by `k` 256ths
#[inline]
fn mix(dst: &mut [u8], a: &[u8], b: &[u8], k: u32) {
    let j = 256 - k;
    for ((d, x), y) in dst.iter_mut().zip(a).zip(b) { *d = ((*x as u32 * j + *y as u32 * k) >> 8) as u8; }
}

/// rows `y0..` of a frame of the change (`dst`: those rows of it), `t` from 0 to 1
fn blend_rows(kind: &str, t: f32, old: &[u8], new: &[u8], dst: &mut [u8], w: usize, h: usize, y0: usize) {
    let stride = w * 4;
    let ease = |t: f32| if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
    for (r, row) in dst.chunks_exact_mut(stride).enumerate() {
        let y = y0 + r;
        let (o, n) = (&old[y * stride..(y + 1) * stride], &new[y * stride..(y + 1) * stride]);
        match kind {
            // the new one comes in from the right, pushing the old one out
            "slide" => {
                let off = ((ease(t) * w as f32).round() as usize).min(w) * 4;
                row[..stride - off].copy_from_slice(&o[off..]);
                row[stride - off..].copy_from_slice(&n[..off]);
            }
            // a soft edge crossing from the left, the new one behind it
            "wipe" => {
                let f = (w as f32 * 0.22).max(8.0);
                let e = ease(t) * (w as f32 + f);
                let (x0, x1) = (((e - f).max(0.0) as usize).min(w), (e.max(0.0).ceil() as usize).min(w));
                row[..x0 * 4].copy_from_slice(&n[..x0 * 4]);
                row[x1 * 4..].copy_from_slice(&o[x1 * 4..]);
                for x in x0..x1 {
                    let k = (((e - x as f32) / f).clamp(0.0, 1.0) * 256.0) as u32;
                    mix(&mut row[x * 4..x * 4 + 4], &o[x * 4..x * 4 + 4], &n[x * 4..x * 4 + 4], k);
                }
            }
            // a circle of the new one growing from the middle, soft at its rim
            "grow" => {
                let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
                let f = (w.min(h) as f32 * 0.16).max(8.0);
                let big = ease(t) * ((cx * cx + cy * cy).sqrt() + f);
                let dy = y as f32 + 0.5 - cy;
                let half = |rad: f32| if rad > dy.abs() { (rad * rad - dy * dy).sqrt() } else { 0.0 };
                let (ho, hi) = (half(big), half(big - f));
                let px = |v: f32| (v.max(0.0) as usize).min(w);
                let (a, b, c, d) = (px(cx - ho), px(cx - hi), px(cx + hi), px((cx + ho).ceil()));
                let (b, c) = (b.max(a), c.max(b.max(a)));
                let d = d.max(c);
                row[..a * 4].copy_from_slice(&o[..a * 4]);
                row[b * 4..c * 4].copy_from_slice(&n[b * 4..c * 4]);
                row[d * 4..].copy_from_slice(&o[d * 4..]);
                for x in (a..b).chain(c..d) {
                    let dx = x as f32 + 0.5 - cx;
                    let k = (((big - (dx * dx + dy * dy).sqrt()) / f).clamp(0.0, 1.0) * 256.0) as u32;
                    mix(&mut row[x * 4..x * 4 + 4], &o[x * 4..x * 4 + 4], &n[x * 4..x * 4 + 4], k);
                }
            }
            // tiles turning over one by one, in a shuffled order (each fades quickly in its turn)
            "shuffle" => {
                let cols = 16usize;
                let side = w.div_ceil(cols).max(1);
                let ty = y / side;
                for (tx, x0) in (0..w).step_by(side).enumerate() {
                    let x1 = (x0 + side).min(w);
                    // (the tile's turn: a fixed shuffle of all of them, so each comes once)
                    let mut z = ((ty * cols + tx) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    z ^= z >> 29; z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9); z ^= z >> 32;
                    let turn = (z % 1000) as f32 / 1000.0 * 0.7;
                    let k = ((t - turn) / 0.3).clamp(0.0, 1.0);
                    let k = (k * k * (3.0 - 2.0 * k) * 256.0) as u32;
                    let (a, b) = (x0 * 4, x1 * 4);
                    match k { 0 => row[a..b].copy_from_slice(&o[a..b]), 256 => row[a..b].copy_from_slice(&n[a..b]), _ => mix(&mut row[a..b], &o[a..b], &n[a..b], k) }
                }
            }
            // one fading into the other
            _ => mix(row, o, n, ((t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0) * 256.0) as u32),
        }
    }
}

/// a frame of the change from `old` to `new` (each `w` x `h`, four bytes a pixel) into `out`, `t`
/// from 0 to 1. On a few threads: a 4K frame is 33 MB to go through
pub fn blend(kind: &str, t: f32, old: &[u8], new: &[u8], out: &mut [u8], w: usize, h: usize) {
    let stride = w * 4;
    if stride == 0 || old.len() < stride * h || new.len() < stride * h || out.len() < stride * h { return; }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, part) in out[..stride * h].chunks_mut(rows * stride).enumerate() {
            sc.spawn(move || blend_rows(kind, t, old, new, part, w, h, i * rows));
        }
    });
}

#[cfg(test)]
mod transition_test {
    /// every transition starts as the old picture and ends as the new one, and never reads or
    /// writes outside the frame on the way (odd sizes too)
    #[test]
    fn starts_old_ends_new() {
        for (w, h) in [(64usize, 36usize), (37, 23), (1, 1), (5, 300)] {
            let old: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
            let new: Vec<u8> = (0..w * h * 4).map(|i| 255 - (i % 239) as u8).collect();
            for kind in super::TRANSITIONS {
                let mut out = vec![0u8; w * h * 4];
                super::blend(kind, 0.0, &old, &new, &mut out, w, h);
                assert_eq!(out, old, "{kind} {w}x{h} at 0");
                super::blend(kind, 1.0, &old, &new, &mut out, w, h);
                assert_eq!(out, new, "{kind} {w}x{h} at 1");
                for t in [0.1, 0.33, 0.5, 0.77, 0.95] { super::blend(kind, t, &old, &new, &mut out, w, h); }
            }
        }
    }
}
