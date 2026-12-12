//! What kind of file something is, from its name, the way the desktop's file-type database
//! (shared-mime-info: /usr/share/mime) says; which icon names go with it; how to call it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::util;

/// the broad kind of a file: what it can be converted into depends on it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    Audio,
    Video,
    Image,
    Archive,
    Pdf,
    Document,
    Text,
    Other,
}

pub struct Db {
    exts: HashMap<String, String>,
    names: HashMap<String, String>,
    generic: HashMap<String, String>,
    said: Mutex<HashMap<String, String>>,
}

/// endings known even where there is no file-type database
const BUILT_IN: &[(&str, &str)] = &[
    ("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("webp", "image/webp"),
    ("bmp", "image/bmp"), ("svg", "image/svg+xml"), ("ico", "image/vnd.microsoft.icon"), ("tiff", "image/tiff"), ("tif", "image/tiff"),
    ("avif", "image/avif"), ("heic", "image/heic"), ("jxl", "image/jxl"),
    ("mp3", "audio/mpeg"), ("flac", "audio/flac"), ("ogg", "audio/ogg"), ("opus", "audio/ogg"), ("wav", "audio/x-wav"),
    ("m4a", "audio/mp4"), ("aac", "audio/aac"), ("wma", "audio/x-ms-wma"), ("aiff", "audio/x-aiff"),
    ("mp4", "video/mp4"), ("mkv", "video/x-matroska"), ("webm", "video/webm"), ("mov", "video/quicktime"), ("avi", "video/x-msvideo"),
    ("zip", "application/zip"), ("7z", "application/x-7z-compressed"), ("rar", "application/vnd.rar"), ("tar", "application/x-tar"),
    ("tar.gz", "application/x-compressed-tar"), ("tgz", "application/x-compressed-tar"), ("tar.xz", "application/x-xz-compressed-tar"),
    ("tar.zst", "application/x-zstd-compressed-tar"), ("tar.bz2", "application/x-bzip-compressed-tar"), ("gz", "application/gzip"),
    ("xz", "application/x-xz"), ("zst", "application/zstd"), ("bz2", "application/x-bzip2"),
    ("pdf", "application/pdf"), ("txt", "text/plain"), ("md", "text/markdown"), ("html", "text/html"), ("json", "application/json"),
    ("odt", "application/vnd.oasis.opendocument.text"), ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("doc", "application/msword"), ("rtf", "application/rtf"), ("epub", "application/epub+zip"),
];

pub fn db() -> &'static Db {
    static DB: OnceLock<Db> = OnceLock::new();
    DB.get_or_init(Db::load)
}

impl Db {
    fn load() -> Db {
        let (mut exts, mut names, mut generic) = (HashMap::new(), HashMap::new(), HashMap::new());
        // (your own first, then the system's; in each file the heavier patterns come first)
        for d in util::data_dirs() {
            if let Ok(t) = std::fs::read_to_string(d.join("mime/globs2")) {
                for l in t.lines().filter(|l| !l.starts_with('#')) {
                    let mut it = l.splitn(4, ':');
                    let (Some(_w), Some(mime), Some(glob)) = (it.next(), it.next(), it.next()) else { continue };
                    let glob = glob.to_lowercase();
                    if let Some(ext) = glob.strip_prefix("*.") {
                        if !ext.contains(['*', '?', '[']) {
                            exts.entry(ext.to_string()).or_insert_with(|| mime.to_string());
                        }
                    } else if !glob.contains(['*', '?', '[']) {
                        names.entry(glob).or_insert_with(|| mime.to_string());
                    }
                }
            }
            if let Ok(t) = std::fs::read_to_string(d.join("mime/generic-icons")) {
                for l in t.lines() {
                    if let Some((m, i)) = l.split_once(':') {
                        generic.entry(m.to_string()).or_insert_with(|| i.to_string());
                    }
                }
            }
        }
        for (e, m) in BUILT_IN {
            exts.entry(e.to_string()).or_insert_with(|| m.to_string());
        }
        Db { exts, names, generic, said: Mutex::new(HashMap::new()) }
    }

    /// the type of a file from its name ("" when its name says nothing)
    pub fn of_name(&self, name: &str) -> &str {
        let low = name.to_lowercase();
        if let Some(m) = self.names.get(&low) {
            return m;
        }
        // (the longest ending that is known: "a.tar.gz" is tar.gz before gz)
        let mut rest = low.as_str();
        while let Some(dot) = rest.find('.') {
            rest = &rest[dot + 1..];
            if let Some(m) = self.exts.get(rest) {
                return m;
            }
        }
        ""
    }

    /// the icon names to try for a type, the most exact first
    pub fn icon_names(&self, mime: &str) -> Vec<String> {
        let mut v = Vec::new();
        if mime.is_empty() {
            return vec!["unknown".into(), "application-octet-stream".into(), "text-x-generic".into()];
        }
        v.push(mime.replace('/', "-"));
        if let Some(g) = self.generic.get(mime) {
            v.push(g.clone());
        }
        let top = mime.split('/').next().unwrap_or("");
        v.push(format!("{top}-x-generic"));
        match kind_of(mime) {
            Kind::Archive => v.push("package-x-generic".into()),
            Kind::Document | Kind::Pdf => v.push("x-office-document".into()),
            _ => {}
        }
        v.extend(["unknown".to_string(), "application-octet-stream".to_string(), "text-x-generic".to_string()]);
        v
    }

    /// what people call a type: "FLAC audio", "PNG image"
    pub fn describe(&self, mime: &str, name: &str) -> String {
        if mime.is_empty() {
            let (_, ext) = util::split_ext(name);
            return if ext.is_empty() { "File".into() } else { format!("{} file", ext.to_uppercase()) };
        }
        if let Some(s) = self.said.lock().unwrap().get(mime) {
            return s.clone();
        }
        let mut text = None;
        for d in util::data_dirs() {
            if let Ok(t) = std::fs::read_to_string(d.join(format!("mime/{mime}.xml"))) {
                text = t.lines().find_map(|l| l.trim().strip_prefix("<comment>")?.strip_suffix("</comment>").map(unescape));
                if text.is_some() {
                    break;
                }
            }
        }
        let s = text.unwrap_or_else(|| {
            let (_, ext) = util::split_ext(name);
            if ext.is_empty() { mime.to_string() } else { format!("{} file", ext.to_uppercase()) }
        });
        self.said.lock().unwrap().insert(mime.to_string(), s.clone());
        s
    }
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&quot;", "\"")
}

const ARCHIVES: &[&str] = &[
    "application/zip", "application/x-7z-compressed", "application/vnd.rar", "application/x-rar", "application/x-rar-compressed",
    "application/x-tar", "application/x-compressed-tar", "application/x-xz-compressed-tar", "application/x-zstd-compressed-tar",
    "application/x-bzip-compressed-tar", "application/x-bzip2-compressed-tar", "application/x-lzma-compressed-tar", "application/x-tarz",
    "application/gzip", "application/x-xz", "application/zstd", "application/x-bzip", "application/x-bzip2", "application/x-lz4-compressed-tar",
    "application/x-cpio", "application/x-archive", "application/vnd.ms-cab-compressed", "application/x-lha", "application/x-iso9660-image",
    "application/x-cd-image", "application/vnd.efi.iso", "application/java-archive", "application/x-lzip-compressed-tar",
];

const DOCUMENTS: &[&str] = &[
    "application/msword", "application/rtf", "text/rtf", "application/epub+zip", "application/vnd.ms-excel", "application/vnd.ms-powerpoint",
    "text/csv", "text/markdown", "text/html", "application/xhtml+xml", "text/x-tex", "text/x-rst", "application/x-fictionbook+xml",
];

pub fn kind_of(mime: &str) -> Kind {
    if mime == "inode/directory" {
        Kind::Folder
    } else if mime == "application/pdf" {
        Kind::Pdf
    } else if mime.starts_with("audio/") {
        Kind::Audio
    } else if mime.starts_with("video/") {
        Kind::Video
    } else if mime.starts_with("image/") {
        Kind::Image
    } else if ARCHIVES.contains(&mime) {
        Kind::Archive
    } else if DOCUMENTS.contains(&mime) || mime.starts_with("application/vnd.oasis.opendocument") || mime.starts_with("application/vnd.openxmlformats-officedocument") {
        Kind::Document
    } else if mime.starts_with("text/") || ["application/json", "application/xml", "application/x-shellscript", "application/toml", "application/yaml", "application/x-yaml", "application/javascript"].contains(&mime) {
        Kind::Text
    } else {
        Kind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_their_type() {
        let d = db();
        assert_eq!(d.of_name("Song.FLAC"), "audio/flac");
        assert_eq!(d.of_name("photo.png"), "image/png");
        assert!(["application/x-compressed-tar", "application/gzip"].contains(&d.of_name("backup.2026.tar.gz")));
        assert_eq!(d.of_name("no-ending"), "");
        assert_eq!(kind_of(d.of_name("a.zip")), Kind::Archive);
        assert_eq!(kind_of(d.of_name("a.mp4")), Kind::Video);
        assert_eq!(kind_of(d.of_name("a.pdf")), Kind::Pdf);
        assert_eq!(kind_of(d.of_name("a.docx")), Kind::Document);
    }

    #[test]
    fn icons_go_from_exact_to_general() {
        let v = db().icon_names("audio/flac");
        assert_eq!(v[0], "audio-flac");
        assert!(v.contains(&"audio-x-generic".to_string()));
        assert!(db().icon_names("").contains(&"unknown".to_string()));
    }
}
