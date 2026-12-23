//! What kind of file something is, from its name, the way the desktop's file-type database
//! (shared-mime-info: /usr/share/mime) says; which icon names go with it; how to call it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::util;
use crate::i18n::{tr, trf};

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
    /// the rules that care about case ("*.C" is C++, "*.c" is C), looked at first, on the name as
    /// it is: folded with the others, main.c was C++ (#607)
    exts_cs: HashMap<String, String>,
    names_cs: HashMap<String, String>,
    /// the other patterns ("*.[1-9]" a manual page, "*.so.[0-9]*" a library): passed over, those
    /// had no type and no Open with (#608)
    globs: Vec<(String, bool, String)>,
    generic: HashMap<String, String>,
    /// what each type is made of: a .docx a zip, a .md text
    made_of: HashMap<String, Vec<String>>,
    said: Mutex<HashMap<String, Option<String>>>,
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
        let (mut exts_cs, mut names_cs, mut globs): (HashMap<String, String>, HashMap<String, String>, Vec<(String, bool, String)>) = (HashMap::new(), HashMap::new(), Vec::new());
        // (your own first, then the system's; in each file the heavier patterns come first)
        let mut made_of: HashMap<String, Vec<String>> = HashMap::new();
        for d in util::data_dirs() {
            if let Ok(t) = std::fs::read_to_string(d.join("mime/subclasses")) {
                for (a, b) in t.lines().filter_map(|l| l.split_once(' ')) {
                    let v = made_of.entry(a.to_string()).or_default();
                    if !v.iter().any(|x| x == b.trim()) {
                        v.push(b.trim().to_string());
                    }
                }
            }
            if let Ok(t) = std::fs::read_to_string(d.join("mime/globs2")) {
                for l in t.lines().filter(|l| !l.starts_with('#')) {
                    let mut it = l.splitn(4, ':');
                    let (Some(_w), Some(mime), Some(glob)) = (it.next(), it.next(), it.next()) else { continue };
                    let cs = it.next().is_some_and(|f| f.split(',').any(|x| x == "cs"));
                    let glob = if cs { glob.to_string() } else { glob.to_lowercase() };
                    let (ex, nm) = if cs { (&mut exts_cs, &mut names_cs) } else { (&mut exts, &mut names) };
                    match glob.strip_prefix("*.") {
                        Some(ext) if !ext.contains(['*', '?', '[']) => {
                            ex.entry(ext.to_string()).or_insert_with(|| mime.to_string());
                        }
                        _ if !glob.contains(['*', '?', '[']) => {
                            nm.entry(glob).or_insert_with(|| mime.to_string());
                        }
                        _ => globs.push((glob, cs, mime.to_string())),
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
        Db { exts, names, exts_cs, names_cs, globs, generic, made_of, said: Mutex::new(HashMap::new()) }
    }

    /// the types a type is made of (any text type of text/plain, whether that is said or not)
    pub fn made_of(&self, mime: &str) -> Vec<String> {
        let mut v = self.made_of.get(mime).cloned().unwrap_or_default();
        if mime.starts_with("text/") && mime != "text/plain" && !v.iter().any(|m| m == "text/plain") {
            v.push("text/plain".into());
        }
        v
    }

    /// the type of a file from its name ("" when its name says nothing)
    pub fn of_name(&self, name: &str) -> &str {
        if let Some(m) = self.names_cs.get(name) {
            return m;
        }
        let low = name.to_lowercase();
        if let Some(m) = self.names.get(&low) {
            return m;
        }
        // (the longest ending that is known: "a.tar.gz" is tar.gz before gz; one written with its
        // case first)
        let (mut rest, mut rest_low) = (name, low.as_str());
        loop {
            let (Some(d), Some(dl)) = (rest.find('.'), rest_low.find('.')) else { break };
            rest = &rest[d + 1..];
            rest_low = &rest_low[dl + 1..];
            if let Some(m) = self.exts_cs.get(rest) {
                return m;
            }
            if let Some(m) = self.exts.get(rest_low) {
                return m;
            }
        }
        self.globs.iter().find(|(g, cs, _)| util::glob_match(g, name, *cs)).map(|g| g.2.as_str()).unwrap_or("")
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
        v.push(format!("{top}-x-generic")); // (not words)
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
        // (the database's words kept for the type; the stand-in made from each name's own
        // ending: a .jpeg was called "JPG file" after a .jpg (#609))
        let fallback = || {
            let (_, ext) = util::split_ext(name);
            if !ext.is_empty() { trf("{} file", &[&(ext.to_uppercase())]) } else if mime.is_empty() { tr("File").into() } else { mime.to_string() }
        };
        if mime.is_empty() {
            return fallback();
        }
        // (in the language Strata speaks: the database has most types' words in each (#63))
        let lang = crate::i18n::code();
        let key = format!("{lang}\u{1}{mime}");
        if let Some(s) = self.said.lock().unwrap().get(&key) {
            return s.clone().unwrap_or_else(fallback);
        }
        let langs = [lang.clone(), lang.replace('-', "_"), if lang == "zh-CN" { "zh-Hans-CN".into() } else { String::new() }, lang.split('-').next().unwrap_or("").to_string()];
        let mut text = None;
        for d in util::data_dirs() {
            if let Ok(t) = std::fs::read_to_string(d.join(format!("mime/{mime}.xml"))) {
                let comment = |want: Option<&str>| {
                    t.lines().find_map(|l| {
                        let l = l.trim();
                        let rest = match want {
                            None => l.strip_prefix("<comment>")?,
                            Some(w) => l.strip_prefix(&format!("<comment xml:lang=\"{w}\">"))?,
                        };
                        rest.strip_suffix("</comment>").map(unescape)
                    })
                };
                text = if lang == "en" { None } else { langs.iter().filter(|w| !w.is_empty()).find_map(|w| comment(Some(w))) }.or_else(|| comment(None));
                if text.is_some() {
                    break;
                }
            }
        }
        self.said.lock().unwrap().insert(key, text.clone());
        text.unwrap_or_else(fallback)
    }
}

fn unescape(s: &str) -> String {
    // (the numbered ones too (#993))
    util::xml_unescape(s)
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
        // (where the system's database is: case kept where it matters (#607), and the patterns
        // that aren't plain endings (#608))
        if std::path::Path::new("/usr/share/mime/globs2").is_file() {
            assert_eq!(d.of_name("main.c"), "text/x-csrc");
            assert_eq!(d.of_name("main.C"), "text/x-c++src");
            assert_eq!(d.of_name("tool.1"), "application/x-troff-man");
        }
        // (a stand-in name from each file's own ending (#609))
        assert_eq!(d.describe("", "a.jpeg"), "JPEG file");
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
