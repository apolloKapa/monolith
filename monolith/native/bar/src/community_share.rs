//! Publish…: a look made one file for the gallery's page (its settings, a picture of the desktop,
//! one of the lock screen, the wallpaper), saved where you say; the page is opened to put it in.
//! Nothing is sent from here.
use super::*;
use base64::Engine;
use std::process::{Command, Stdio};

/// a screenshot in the gallery is at most this
const SHOT_BYTES: usize = 256 * 1024;
const PAGE: &str = "https://monolith-shell.apollonkapa.workers.dev/themes#publish";

/// asks where, writes it, opens the page. `profile`: one of yours by name, none: the look you're on
pub fn choose(profile: Option<String>, screen: (String, i32, i32)) {
    use crate::i18n::tr;
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_busy) = BUSY.try_lock() else { return };
    let start = format!("--filename={}/{}.monolith-share", home(), profile.as_deref().map_or("My look".to_string(), |n| n.chars().map(|c| if c.is_alphanumeric() || " _-".contains(c) { c } else { '-' }).collect()));
    let got = Command::new("zenity").args(["--file-selection", "--save", "--confirm-overwrite", &format!("--title={}", tr("Save your look, to check before you publish it")), &start]).output();
    let msg = match got {
        Ok(o) if !o.status.success() => return,
        Err(_) => tr("Publishing needs Zenity, for the file dialog.").to_string(),
        Ok(o) => {
            let raw = String::from_utf8_lossy(&o.stdout);
            let path = std::path::Path::new(raw.trim_end_matches('\n'));
            if path.extension().and_then(|x| x.to_str()) != Some("monolith-share") { tr("Keep the .monolith-share extension.").to_string() }
            else {
                match bundle(profile.as_deref(), &screen) {
                    Ok(b) if crate::secure::write_private(path, &b) => { crate::reap::bg(Command::new("xdg-open").arg(PAGE).spawn()); tr("Saved. Pick that file on the page that just opened; nothing is public until you press Publish there.").to_string() }
                    Ok(_) => tr("That file couldn't be written.").to_string(),
                    Err(e) => e,
                }
            }
        }
    };
    crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", tr("Publish your look"), &msg]).spawn());
}

/// a profile's file, or what you have now, and the settings that may leave
fn look_of(profile: Option<&str>) -> Result<(Value, Value), String> {
    let entry: Value = match profile {
        Some(n) => {
            let f = list().into_iter().find(|(x, _)| x == n).ok_or("No profile called that")?.1;
            let mut e: Value = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("Couldn't read the profile")?;
            // (saved before profiles kept the windows' borders and gaps: the ones you have, as they'd stay when you switch to it)
            if e["look"].is_null() { put::stamp(&mut e); }
            e
        }
        None => { let mut e = json!({ "data": settings_now()? }); put::stamp(&mut e); e }
    };
    let fields = portable_settings(&entry)?;
    Ok((entry, fields))
}
/// its wallpaper as it travels (nothing: none, or it can't be read), and whether it's one that moves
fn wall_for(entry: &Value, screen: &str) -> (Vec<u8>, bool) {
    if let Some(w) = entry["wallpaperWebp"].as_str() { return (base64::engine::general_purpose::STANDARD.decode(w).unwrap_or_default(), entry["community"]["look.still"] == true); }
    let Some((p, live)) = wall_of(&entry["data"], screen) else { return (Vec::new(), false) };
    let b = picture(&p).unwrap_or_default();
    let live = live && !b.is_empty();
    (b, live)
}

/// the look you're on as a file somebody else can import
pub(crate) fn file(name: &str) -> Result<Value, String> {
    let (entry, mut fields) = look_of(None)?;
    let (wall, live) = wall_for(&entry, &fit::screens_here().first().map_or(String::new(), |s| s.0.clone()));
    let wall = Some(wall).filter(|w| w.starts_with(b"RIFF"));
    if live && wall.is_some() { fields["look.still"] = json!(true); }
    // (an import takes plain names only)
    let name: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '-' }).take(48).collect();
    let mut out = json!({ "monolith": "profile", "name": name, "saved": now_text(), "wallpaper": wall.is_some(), "data": {}, "community": fields });
    if let Some(w) = wall { out["wallpaperWebp"] = json!(base64::engine::general_purpose::STANDARD.encode(w)); }
    Ok(out)
}

/// the look as the gallery takes it: a line of JSON, then the pictures one after the other
pub(crate) fn bundle(profile: Option<&str>, screen: &(String, i32, i32)) -> Result<Vec<u8>, String> {
    let (entry, mut fields) = look_of(profile)?;
    // (the main screen's: a picture without its widgets would say little)
    let main = fit::screens_here().into_iter().next();
    let shot = main.as_ref().map_or(screen.clone(), |m| (m.0.clone(), m.1 as i32, m.2 as i32));
    // (drawn in a process of its own: a profile you're not on isn't switched to)
    let (home, lock) = crate::profshot::shared_pictures(profile, &shot.0, shot.1, shot.2)?;
    let (wall, live) = wall_for(&entry, &shot.0);
    if live { fields["look.still"] = json!(true); } else if let Some(o) = fields.as_object_mut() { o.remove("look.still"); }
    let parts = [webp(&home, SHOT_BYTES).unwrap_or(home), webp(&lock, SHOT_BYTES).unwrap_or(lock), wall];
    let mut out = json!({ "format": "monolith-share-v2", "settings": fields, "sizes": parts.each_ref().map(Vec::len) }).to_string().into_bytes();
    out.push(b'\n');
    for p in parts { out.extend(p); }
    Ok(out)
}

/// the picture on that screen, and whether it's one that moves (a video's: its still)
fn wall_of(data: &Value, screen: &str) -> Option<(std::path::PathBuf, bool)> {
    let w = &untilde(data)["wallpaper"];
    let p = crate::wall::screen_own(w, screen).or_else(|| w["path"].as_str()).filter(|p| !p.is_empty())?.to_string();
    let live = crate::wall::is_live(&p);
    if !crate::wall::is_video(&p) { return Some((p.into(), live)); }
    let still = std::path::PathBuf::from(crate::wall::still_of(&p));
    if !still.is_file() { crate::wall::make_still(std::path::Path::new(&p), &still); }
    still.is_file().then_some((still, live))
}

/// a wallpaper as it travels: the whole picture, at most 4K, nothing but its pixels in the file
fn picture(p: &std::path::PathBuf) -> Option<Vec<u8>> {
    let mut pic = crate::wall::decode(p)?;
    let (w, h) = (pic.width() as f32, pic.height() as f32);
    let k = (3840.0 / w.max(h)).min((WALL_AREA as f32 / (w * h)).sqrt()).min(1.0);
    if k < 1.0 {
        pic = crate::wall::render_pixmap(&pic, ((w * k).floor() as u32).max(1), ((h * k).floor() as u32).max(1))?;
    }
    if pic.width().min(pic.height()) < 100 { return None; }
    let png = pic.encode_png().ok()?;
    Some(webp(&png, WALL_BYTES).unwrap_or(png))
}

/// a PNG made a WebP of at most `most` bytes, as good as that allows, and smaller when it's too
/// busy a picture for that (ffmpeg or cwebp; neither here: the page does it)
fn webp(png: &[u8], most: usize) -> Option<Vec<u8>> {
    let wide = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    for (q, part) in [("92", 1.0), ("86", 1.0), ("78", 1.0), ("68", 1.0), ("55", 1.0), ("55", 0.75), ("50", 0.6), ("45", 0.45)] {
        let w = ((wide as f32 * part) as u32).max(1).to_string();
        let out = run("ffmpeg", &["-nostdin", "-loglevel", "error", "-f", "png_pipe", "-i", "pipe:0", "-frames:v", "1", "-map_metadata", "-1", "-vf", &format!("scale={w}:-1"), "-c:v", "libwebp", "-pix_fmt", "yuv420p", "-quality", q, "-compression_level", "5", "-f", "webp", "pipe:1"], png)
            .or_else(|| run("cwebp", &["-quiet", "-metadata", "none", "-noalpha", "-m", "5", "-q", q, "-resize", &w, "0", "-o", "-", "--", "-"], png))?;
        if out.len() <= most { return Some(out); }
    }
    None
}
fn run(cmd: &str, args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut c = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let (mut i, bytes) = (c.stdin.take()?, input.to_vec());
    let t = std::thread::spawn(move || { let _ = i.write_all(&bytes); });
    let o = c.wait_with_output().ok()?;
    let _ = t.join();
    (o.status.success() && o.stdout.starts_with(b"RIFF") && o.stdout.get(8..12) == Some(b"WEBP")).then_some(o.stdout)
}

#[test]
fn a_busy_picture_still_fits() {
    let mut p = tiny_skia::Pixmap::new(640, 360).unwrap();
    let mut n = 7u32;
    for b in p.data_mut().chunks_exact_mut(4) { for x in &mut b[..3] { n = n.wrapping_mul(1664525).wrapping_add(1013904223); *x = (n >> 24) as u8; } b[3] = 255; }
    let png = p.encode_png().unwrap();
    // (neither program here: nothing to test)
    let Some(full) = webp(&png, usize::MAX) else { return };
    let small = webp(&png, full.len() / 6).unwrap();
    assert!(small.len() <= full.len() / 6 && small.starts_with(b"RIFF"));
}
