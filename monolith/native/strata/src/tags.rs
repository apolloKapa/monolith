//! A song's tags (title, artist, album…): read with ffprobe, written with ffmpeg (the sound is
//! copied as it is, only the tags change), into a new file that then takes the old one's place.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::i18n::{tr, trf};

/// the tags shown, (the key ffmpeg uses, what it is called)
pub const FIELDS: [(&str, &str); 8] = [("title", words!("Title")), ("artist", words!("Artist")), ("album", words!("Album")), ("album_artist", words!("Album artist")), ("track", words!("Track")), ("date", words!("Year")), ("genre", words!("Genre")), ("comment", words!("Comment"))];

/// the tags being edited (Properties → Tags), next to how they were read
pub struct Form {
    pub values: Vec<String>,
    was: Vec<String>,
    /// a tag changed here that the file now says something else for
    pub clash: Vec<Option<String>>,
    /// why they couldn't be read again, after the file changed
    pub unread: Option<String>,
    /// the ones last asked to be written, and whether they were
    sent: Option<(Vec<String>, Arc<AtomicBool>)>,
}

impl Form {
    pub fn new(read: Vec<String>) -> Form {
        Form { clash: vec![None; read.len()], was: read.clone(), values: read, unread: None, sent: None }
    }

    /// only the tags changed here (None: left as the file has it, whatever that is by then)
    pub fn changes(&self) -> Vec<Option<String>> {
        self.values.iter().zip(&self.was).map(|(v, w)| (v != w).then(|| v.clone())).collect()
    }

    /// off to be written: what comes back says whether they were
    pub fn sending(&mut self) -> Arc<AtomicBool> {
        let ok = Arc::new(AtomicBool::new(false));
        self.sent = Some((self.values.clone(), ok.clone()));
        ok
    }

    /// the file changed and was read again: what was typed here and not saved stays, the rest is
    /// as the file has it now (#866); not readable: all stays as it is, and is said (#868)
    pub fn again(&mut self, now: Result<Vec<String>, String>) {
        let now = match now {
            Ok(n) => n,
            Err(e) => return self.unread = Some(e),
        };
        self.unread = None;
        // (the change was our own: what was saved isn't "typed and not saved" any more)
        if self.sent.as_ref().is_some_and(|s| s.1.load(Ordering::SeqCst)) && let Some((sent, _)) = self.sent.take() {
            self.was = sent;
            self.clash = vec![None; now.len()];
        }
        for (k, n) in now.iter().enumerate() {
            if self.values[k] == self.was[k] || self.values[k].trim() == n.trim() {
                self.values[k] = n.clone();
                self.clash[k] = None;
            } else if n != &self.was[k] {
                self.clash[k] = Some(n.clone());
            }
        }
        self.was = now;
    }
}

pub fn read(path: &Path) -> Result<Vec<String>, String> {
    if !crate::util::has("ffprobe") {
        return Err(tr("Reading tags needs ffprobe (ffmpeg)").into());
    }
    // (the file read as a file and nothing else: a playlist (.m3u) passing for a song named
    // addresses ffprobe went and fetched, telling a stranger you'd opened it)
    if crate::convert::is_a_list(path) {
        return Err(tr("That is a list of other files, not a song").into());
    }
    let o = crate::util::output_within(Command::new("ffprobe").args(["-v", "quiet", "-protocol_whitelist", "file", "-print_format", "json", "-show_format", "-show_streams"]).arg(path).stderr(Stdio::null()), std::time::Duration::from_secs(20)).ok_or(tr("ffprobe couldn't read it"))?;
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|_| tr("ffprobe couldn't read it").to_string())?;
    // (tags are in the format's, or (Ogg, Opus) the stream's; names in any case)
    let mut found: Vec<(String, String)> = Vec::new();
    let mut take = |t: &serde_json::Value| {
        if let Some(o) = t.as_object() {
            for (k, v) in o {
                if let Some(v) = v.as_str() {
                    found.push((k.to_lowercase(), v.to_string()));
                }
            }
        }
    };
    take(&j["format"]["tags"]);
    if let Some(ss) = j["streams"].as_array() {
        for s in ss {
            take(&s["tags"]);
        }
    }
    Ok(FIELDS
        .iter()
        .map(|(k, _)| {
            let alts: &[&str] = match *k {
                "album_artist" => &["album_artist", "albumartist", "album artist"], // (not words)
                "date" => &["date", "year"],
                "track" => &["track", "tracknumber"],
                "comment" => &["comment", "description"],
                other => std::slice::from_ref(match other {
                    "title" => &"title",
                    "artist" => &"artist",
                    "album" => &"album",
                    _ => &"genre",
                }),
            };
            alts.iter().find_map(|a| found.iter().find(|(fk, _)| fk == a).map(|(_, v)| v.clone())).unwrap_or_default()
        })
        .collect())
}

/// which version of a file it is
fn version(m: &std::fs::Metadata) -> (u64, u64, u64, i64, i64) {
    (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec())
}

/// `new` put in `path`'s place, if what is there is still the version `was`; the old one goes.
/// Looked at once more after the two are swapped in one step: a file that came in between the
/// look and the swap goes straight back (#867)
fn put_in_place(new: &Path, path: &Path, was: (u64, u64, u64, i64, i64)) -> Result<(), String> {
    const OTHER: &str = words!("The song changed while its tags were being written, so it was left as it is now. Save the tags again to put them on it");
    let same = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| version(&m) == was);
    if !same(path) {
        return Err(tr(OTHER).into());
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
        let (a, b) = (c(new)?, c(path)?);
        let swap = || unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) == 0 };
        if swap() {
            if same(new) {
                let _ = std::fs::remove_file(new);
                return Ok(());
            }
            return Err(if swap() { tr(OTHER).into() } else { trf("{}. The one that came meanwhile is at “{}”", &[&tr(OTHER), &(new.display())]) });
        }
    }
    // (a drive that can't swap two files: only looked at before)
    std::fs::rename(new, path).map_err(|e| trf("Couldn't put it in place: {}", &[&e]))
}

/// the tags changed (`values` in FIELDS' order, None: that one is left alone); the file keeps its
/// name
pub fn write(path: &Path, values: &[Option<String>], stopped: &dyn Fn() -> bool) -> Result<(), String> {
    if !crate::util::has("ffmpeg") {
        return Err(tr("Changing tags needs ffmpeg").into());
    }
    let dir = path.parent().ok_or(tr("No folder"))?;
    let name = path.file_name().ok_or(tr("No name"))?.to_string_lossy().into_owned();
    let ext = crate::util::split_ext(&name).1.to_string();
    if crate::convert::is_a_list(path) {
        return Err(tr("That is a list of other files, not a song").into());
    }
    // (a link: the new file would take the link's place, the song itself left with its old tags
    // (#142))
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(tr("That is a link: change the tags on the song it points to").into());
    }
    // (made here first, under a name nobody could guess: a link waiting at a fixed name in a shared
    // folder had ffmpeg write over whatever it pointed to)
    // (a short name of its own: the song's whole name in it ran past the 255 a name may have (#349))
    let was = version(&std::fs::metadata(path).map_err(|e| trf("Couldn't read it: {}", &[&e]))?);
    let ogg = matches!(ext.to_lowercase().as_str(), "ogg" | "opus" | "oga");
    // (its cover: ffmpeg reads it as a picture and can't write one into an Ogg file, so nothing
    // could be changed on such a song. Handed over as the tag it is kept in there)
    let cover = if ogg { ogg_cover(path) } else { None };
    let tmp = new_private(dir, ".strata-tags", &ext)?;
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path);
    match &cover {
        Some(f) => c.args(["-protocol_whitelist", "file", "-f", "ffmetadata", "-i"]).arg(&f.0).args(["-map", "0:a", "-c", "copy", "-map_metadata", "0", "-map_metadata:s:a:0", "0:s:a:0", "-map_metadata:s:a:0", "1:g"]),
        None => c.args(["-map", "0", "-c", "copy", "-map_metadata", "0"]),
    };
    // (only the ones changed are named: the others come over from the file as they are in it now.
    // All of them given, the ones read before were written over newer ones (#347, #868))
    let given: Vec<(&str, &str)> = FIELDS.iter().zip(values).filter_map(|((k, _), v)| Some((*k, v.as_deref()?.trim()))).collect();
    for (k, v) in &given {
        c.arg("-metadata").arg(format!("{k}={v}"));
    }
    // (Ogg and Opus keep their tags on the stream)
    if ogg {
        for (k, v) in &given {
            c.arg("-metadata:s:a:0").arg(format!("{k}={v}"));
        }
    }
    if ext.eq_ignore_ascii_case("mp3") {
        c.args(["-id3v2_version", "3"]);
    }
    c.arg(&tmp).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // (not left behind, empty, when ffmpeg can't even start (#350))
    let o = c.output().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        trf("Couldn't run ffmpeg: {}", &[&e])
    })?;
    if !o.status.success() {
        let _ = std::fs::remove_file(&tmp);
        let e = String::from_utf8_lossy(&o.stderr);
        return Err(trf("ffmpeg couldn't write the tags: {}", &[&(e.lines().last().unwrap_or(""))]));
    }
    // (Dolphin's stars, tags and comments are on the file itself: they went with the old one)
    crate::ops::marks_to(path, &tmp);
    if let Ok(m) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    if stopped() {
        let _ = std::fs::remove_file(&tmp);
        return Err(tr("Stopped").into());
    }
    let made = std::fs::metadata(&tmp).ok().map(|m| m.ino());
    // (tests: another app saves the song while ffmpeg is at it)
    #[cfg(test)]
    if name.starts_with("raced") {
        std::fs::write(path, "newer sound").unwrap();
    }
    let r = put_in_place(&tmp, path, was);
    // (left where it is only when it is the one that came meanwhile, and couldn't go back)
    if r.is_err() && std::fs::symlink_metadata(&tmp).is_ok_and(|m| made.is_some_and(|x| version(&m).1 == x)) {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// a file that goes when this does
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// the one cover an Ogg or Opus song has, as its tag, in a file ffmpeg reads tags from (None: it
/// has none, or more than one)
fn ogg_cover(path: &Path) -> Option<Gone> {
    let o = Command::new("ffprobe").args(["-v", "error", "-protocol_whitelist", "file", "-show_entries", "stream=codec_name,width,height:stream_disposition=attached_pic:stream_tags=title,comment", "-of", "json"]).arg(path).stdin(Stdio::null()).output().ok()?;
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).ok()?;
    let pics: Vec<&serde_json::Value> = j["streams"].as_array()?.iter().filter(|s| s["disposition"]["attached_pic"] == 1).collect();
    let [one] = pics[..] else { return None };
    let mime = match one["codec_name"].as_str()? {
        "mjpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => return None,
    };
    let bytes = Command::new("ffmpeg").args(["-v", "error", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-map", "0:v:0", "-c", "copy", "-f", "image2pipe", "-"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?.stdout;
    if bytes.is_empty() {
        return None;
    }
    // (FLAC's picture block: what it is of, its type, its words, its size, the picture)
    let words = one["tags"]["title"].as_str().unwrap_or("");
    let of = PICTURES.iter().position(|p| one["tags"]["comment"].as_str().is_some_and(|c| c.eq_ignore_ascii_case(p))).unwrap_or(3) as u32;
    let mut b = Vec::with_capacity(bytes.len() + 64);
    let num = |b: &mut Vec<u8>, n: usize| b.extend((n as u32).to_be_bytes());
    num(&mut b, of as usize);
    num(&mut b, mime.len());
    b.extend(mime.as_bytes());
    num(&mut b, words.len());
    b.extend(words.as_bytes());
    for n in [one["width"].as_u64().unwrap_or(0) as usize, one["height"].as_u64().unwrap_or(0) as usize, 24, 0, bytes.len()] {
        num(&mut b, n);
    }
    b.extend(&bytes);
    let f = new_private(&std::env::temp_dir(), "strata-cover", "txt").ok()?;
    let f = Gone(f);
    std::fs::write(&f.0, format!(";FFMETADATA1\nMETADATA_BLOCK_PICTURE={}\n", base64(&b).replace('=', "\\="))).ok()?;
    Some(f)
}

/// what a picture in a song can be of, as ffmpeg names them (its number: its place here)
const PICTURES: [&str; 21] = ["Other", "32x32 pixels 'file icon' (PNG only)", "Other file icon", "Cover (front)", "Cover (back)", "Leaflet page", "Media (e.g. label side of CD)", "Lead artist/lead performer/soloist", "Artist/performer", "Conductor", "Band/Orchestra", "Composer", "Lyricist/text writer", "Recording Location", "During recording", "During performance", "Movie/video screen capture", "A bright coloured fish", "Illustration", "Band/artist logotype", "Publisher/Studio logotype"]; // (not words)

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// a new empty file of your own beside the song, named `<stem>-<random>.<ext>` (never one there already)
fn new_private(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt;
    for _ in 0..20 {
        let mut b = [0u8; 6];
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b));
        let tag: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let p = dir.join(format!("{stem}-{tag}.{ext}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(trf("Couldn't write beside it: {}", &[&e])),
        }
    }
    Err(tr("Couldn't write beside it").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a song's cover stays when its tags change (Opus and Ogg), and the change is made
    #[test]
    fn an_opus_song_keeps_its_cover() {
        assert_eq!((base64(b"a"), base64(b"ab"), base64(b"abc")), ("YQ==".into(), "YWI=".into(), "YWJj".into()));
        if !crate::util::has("ffmpeg") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-ogg-cover-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ff = |a: &[&str]| assert!(Command::new("ffmpeg").current_dir(&d).args(["-nostdin", "-v", "error", "-y"]).args(a).status().unwrap().success(), "{a:?}");
        ff(&["-f", "lavfi", "-i", "testsrc=size=600x600", "-frames:v", "1", "c.png"]);
        let pic = std::fs::read(d.join("c.png")).unwrap();
        let mut b = Vec::new();
        for (n, t) in [(3u32, &b""[..]), (9, b"image/png"), (0, b""), (600, b""), (600, b""), (24, b""), (0, b""), (pic.len() as u32, &pic)] {
            b.extend(n.to_be_bytes());
            b.extend(t);
        }
        std::fs::write(d.join("m"), format!(";FFMETADATA1\nMETADATA_BLOCK_PICTURE={}\n", base64(&b).replace('=', "\\="))).unwrap();
        for (ext, codec) in [("opus", "libopus"), ("ogg", "libvorbis")] {
            let f = format!("s.{ext}");
            ff(&["-f", "lavfi", "-i", "sine=duration=1", "-f", "ffmetadata", "-i", "m", "-map", "0:a", "-c:a", codec, "-map_metadata:s:a:0", "1:g", "-metadata:s:a:0", "title=One", "-metadata:s:a:0", "artist=Me", &f]);
            let mut v: Vec<Option<String>> = FIELDS.iter().map(|_| None).collect();
            v[FIELDS.iter().position(|f| f.0 == "title").unwrap()] = Some("Two".into());
            write(&d.join(&f), &v, &|| false).unwrap();
            let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream_tags=title,artist", "-of", "csv=p=0"]).arg(d.join(&f)).output().unwrap();
            let said = String::from_utf8_lossy(&o.stdout).into_owned();
            assert!(said.contains("Two") && said.contains("Me") && !said.contains("One"), "{said}");
            ff(&["-i", &f, "-map", "0:v", "-c", "copy", "out.png"]);
            assert_eq!(std::fs::read(d.join("out.png")).unwrap(), pic);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// two files swapped in one step, and back when the one there was not the one meant
    #[test]
    fn a_newer_file_is_never_replaced() {
        let d = std::env::temp_dir().join(format!("strata-swap-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (new, at) = (d.join("new"), d.join("at"));
        std::fs::write(&new, "new").unwrap();
        std::fs::write(&at, "old").unwrap();
        let was = version(&std::fs::metadata(&at).unwrap());
        std::fs::write(&at, "other").unwrap();
        assert!(put_in_place(&new, &at, was).is_err());
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "other");
        put_in_place(&new, &at, version(&std::fs::metadata(&at).unwrap())).unwrap();
        assert!(std::fs::read_to_string(&at).unwrap() == "new" && !new.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// what was typed stays when the file changes, and says when both changed (#866, #868)
    #[test]
    fn what_was_typed_stays() {
        let v = |s: &str| s.split('|').map(String::from).collect::<Vec<_>>();
        let mut f = Form::new(v("Song|Band|Album"));
        f.values[0] = "My Song".into();
        assert_eq!(f.changes(), [Some("My Song".into()), None, None]);
        f.again(Ok(v("Song|Other band|Album")));
        assert_eq!((f.values.clone(), f.clash.clone()), (v("My Song|Other band|Album"), vec![None, None, None]));
        f.again(Ok(v("Their Song|Other band|Album")));
        assert_eq!((f.values[0].as_str(), f.clash[0].as_deref()), ("My Song", Some("Their Song")));
        f.again(Err("no".into()));
        assert!(f.unread.is_some() && f.values[0] == "My Song");
        // (saved: the file's own new ones aren't a clash, and what is typed since stays)
        f.sending().store(true, Ordering::SeqCst);
        f.values[2] = "Typed since".into();
        f.again(Ok(v("My Song|Other band|Album")));
        assert_eq!((f.values.clone(), f.clash.clone()), (v("My Song|Other band|Typed since"), vec![None, None, None]));
        assert_eq!(f.changes(), [None, None, Some("Typed since".into())]);
    }

    #[test]
    fn tags_go_round() {
        if !crate::util::has("ffmpeg") || !crate::util::has("ffprobe") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-tags-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for ext in ["flac", "mp3", "ogg"] {
            let f = d.join(format!("t.{ext}"));
            let codec = match ext {
                "mp3" => "libmp3lame",
                "ogg" => "libvorbis",
                _ => "flac",
            };
            let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=duration=1", "-c:a", codec]).arg(&f).status().is_ok_and(|s| s.success());
            if !ok {
                continue;
            }
            let mut v = read(&f).unwrap();
            v[0] = "A Song".into();
            v[1] = "Someone's Band".into();
            v[4] = "3".into();
            write(&f, &v.iter().cloned().map(Some).collect::<Vec<_>>(), &|| false).unwrap();
            let back = read(&f).unwrap();
            assert_eq!(back[0], "A Song", "{ext}");
            assert_eq!(back[1], "Someone's Band", "{ext}");
            assert!(back[4].starts_with('3'), "{ext}: {:?}", back[4]);
            // (one of them only: the others stay as the file has them)
            let mut one = vec![None; 8];
            one[2] = Some("An Album".to_string());
            write(&f, &one, &|| false).unwrap();
            let back = read(&f).unwrap();
            assert_eq!((back[0].as_str(), back[1].as_str(), back[2].as_str()), ("A Song", "Someone's Band", "An Album"), "{ext}");
            // (the song saved anew by another app meanwhile: that one stays (#867))
            let raced = d.join(format!("raced.{ext}"));
            std::fs::copy(&f, &raced).unwrap();
            let e = write(&raced, &one, &|| false).unwrap_err();
            assert!(e.contains("changed while"), "{e}");
            assert_eq!(std::fs::read_to_string(&raced).unwrap(), "newer sound");
            assert_eq!(std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".strata")).count(), 0, "nothing left behind");
            std::fs::remove_file(&raced).unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
