//! A song's tags (title, artist, album…): read with ffprobe, written with ffmpeg (the sound is
//! copied as it is, only the tags change), into a new file that then takes the old one's place.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// the tags shown, (the key ffmpeg uses, what it is called)
pub const FIELDS: [(&str, &str); 8] = [("title", "Title"), ("artist", "Artist"), ("album", "Album"), ("album_artist", "Album artist"), ("track", "Track"), ("date", "Year"), ("genre", "Genre"), ("comment", "Comment")];

pub fn read(path: &Path) -> Result<Vec<String>, String> {
    if !crate::util::has("ffprobe") {
        return Err("Reading tags needs ffprobe (ffmpeg)".into());
    }
    // (the file read as a file and nothing else: a playlist (.m3u) passing for a song named
    // addresses ffprobe went and fetched, telling a stranger you'd opened it)
    if crate::convert::is_a_list(path) {
        return Err("That is a list of other files, not a song".into());
    }
    let o = Command::new("ffprobe").args(["-v", "quiet", "-protocol_whitelist", "file", "-print_format", "json", "-show_format", "-show_streams"]).arg(path).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|_| "ffprobe couldn't read it".to_string())?;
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
                "album_artist" => &["album_artist", "albumartist", "album artist"],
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

/// the tags written (`values` in FIELDS' order); the file keeps its name
pub fn write(path: &Path, values: &[String], stopped: &dyn Fn() -> bool) -> Result<(), String> {
    if !crate::util::has("ffmpeg") {
        return Err("Changing tags needs ffmpeg".into());
    }
    let dir = path.parent().ok_or("No folder")?;
    let name = path.file_name().ok_or("No name")?.to_string_lossy().into_owned();
    let ext = crate::util::split_ext(&name).1.to_string();
    if crate::convert::is_a_list(path) {
        return Err("That is a list of other files, not a song".into());
    }
    // (a link: the new file would take the link's place, the song itself left with its old tags
    // (#142))
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("That is a link: change the tags on the song it points to".into());
    }
    // (made here first, under a name nobody could guess: a link waiting at a fixed name in a shared
    // folder had ffmpeg write over whatever it pointed to)
    // (a short name of its own: the song's whole name in it ran past the 255 a name may have (#349))
    let tmp = new_private(dir, ".strata-tags", &ext)?;
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(path).args(["-map", "0", "-c", "copy", "-map_metadata", "0"]);
    for ((k, _), v) in FIELDS.iter().zip(values) {
        c.arg("-metadata").arg(format!("{k}={}", v.trim()));
    }
    // (Ogg and Opus keep their tags on the stream)
    if matches!(ext.to_lowercase().as_str(), "ogg" | "opus" | "oga") {
        for ((k, _), v) in FIELDS.iter().zip(values) {
            c.arg("-metadata:s:a:0").arg(format!("{k}={}", v.trim()));
        }
    }
    if ext.eq_ignore_ascii_case("mp3") {
        c.args(["-id3v2_version", "3"]);
    }
    c.arg(&tmp).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // (not left behind, empty, when ffmpeg can't even start (#350))
    let o = c.output().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't run ffmpeg: {e}")
    })?;
    if !o.status.success() {
        let _ = std::fs::remove_file(&tmp);
        let e = String::from_utf8_lossy(&o.stderr);
        return Err(format!("ffmpeg couldn't write the tags: {}", e.lines().last().unwrap_or("")));
    }
    if let Ok(m) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    if stopped() {
        let _ = std::fs::remove_file(&tmp);
        return Err("Stopped".into());
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't put it in place: {e}")
    })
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
            Err(e) => return Err(format!("Couldn't write beside it: {e}")),
        }
    }
    Err("Couldn't write beside it".into())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            write(&f, &v, &|| false).unwrap();
            let back = read(&f).unwrap();
            assert_eq!(back[0], "A Song", "{ext}");
            assert_eq!(back[1], "Someone's Band", "{ext}");
            assert!(back[4].starts_with('3'), "{ext}: {:?}", back[4]);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
