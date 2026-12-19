//! Properties → Checksum: a file's SHA-256, SHA-512, SHA-1 and MD5, read once for all four, in
//! the background; a checksum pasted in is compared with them.

use sha1::Digest;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use crate::i18n::tr;

pub const NAMES: [&str; 4] = ["SHA-256", "SHA-512", "SHA-1", "MD5"];

pub struct Sums {
    pub path: PathBuf,
    /// the file as it was when reading began (which file, its size and time): one replaced or
    /// changed since isn't the one these are of (#179)
    stamp: Option<Stamp>,
    pub size: u64,
    pub read: AtomicU64,
    /// the four, in NAMES's order, once read; or why it couldn't be
    pub got: Mutex<Option<Result<[String; 4], String>>>,
    pub stop: AtomicBool,
}

type Stamp = (u64, u64, u64, i64, i64);

fn stamp_of(m: &std::fs::Metadata) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec())
}

impl Sums {
    /// the file at that path isn't the one read any more (replaced, or changed): read it again
    pub fn stale(&self) -> bool {
        std::fs::metadata(&self.path).ok().map(|m| stamp_of(&m)) != self.stamp
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// started reading the file; `ctx` is asked to draw again as it goes
pub fn start(path: PathBuf, ctx: egui::Context) -> Arc<Sums> {
    let meta = std::fs::metadata(&path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let s = Arc::new(Sums { path: path.clone(), stamp: meta.as_ref().map(stamp_of), size, read: AtomicU64::new(0), got: Mutex::new(None), stop: AtomicBool::new(false) });
    let me = s.clone();
    std::thread::spawn(move || {
        let r = (|| -> Result<[String; 4], String> {
            let mut f = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            // (the one opened is the one stamped, else it was swapped just now)
            if f.metadata().ok().map(|m| stamp_of(&m)) != me.stamp {
                return Err(tr("It changed as it was opened: open the Checksum tab again").into());
            }
            let (mut a, mut b, mut c, mut d) = (sha2::Sha256::new(), sha2::Sha512::new(), sha1::Sha1::new(), md5::Md5::new());
            let mut buf = vec![0u8; 1 << 20];
            loop {
                if me.stop.load(Ordering::Relaxed) {
                    return Err("stopped".into());
                }
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                let part = &buf[..n];
                a.update(part);
                b.update(part);
                c.update(part);
                d.update(part);
                me.read.fetch_add(n as u64, Ordering::Relaxed);
            }
            // (changed while it was read: these would be of neither one (#179))
            if f.metadata().ok().map(|m| stamp_of(&m)) != me.stamp {
                return Err(tr("It changed while it was being read: open the Checksum tab again").into());
            }
            Ok([hex(&a.finalize()), hex(&b.finalize()), hex(&c.finalize()), hex(&d.finalize())])
        })();
        *me.got.lock().unwrap() = Some(r);
        ctx.request_repaint();
    });
    s
}

/// a checksum as pasted (any case, spaces, a "sha256:" in front, or a whole sha256sum line with the
/// file's name after it) against the four: which it is, or None
pub fn matches(pasted: &str, sums: &[String; 4]) -> Option<&'static str> {
    let first = pasted.split_whitespace().find(|w| w.chars().filter(|c| c.is_ascii_hexdigit()).count() >= 32).unwrap_or(pasted.trim());
    let word: String = first.rsplit(':').next().unwrap_or(first).chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_ascii_lowercase();
    // (written in groups with spaces between ("ab12 cd34 …", a long one split in two): all its
    // digits together, before the first group alone is taken for it (#180))
    let body = pasted.trim().rsplit(':').next().unwrap_or("");
    let words: Vec<&str> = body.split_whitespace().collect();
    if words.len() > 1 && words.iter().all(|w| w.chars().all(|c| c.is_ascii_hexdigit())) {
        let joined = words.concat().to_ascii_lowercase();
        if let Some(i) = sums.iter().position(|s| *s == joined) {
            return Some(NAMES[i]);
        }
    }
    sums.iter().position(|s| *s == word).map(|i| NAMES[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_read_once_gives_all_four() {
        let d = std::env::temp_dir().join(format!("strata-sums-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("abc.txt");
        std::fs::write(&f, "abc").unwrap();
        let s = start(f, egui::Context::default());
        for _ in 0..400 {
            if s.got.lock().unwrap().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let got = s.got.lock().unwrap().clone().unwrap().unwrap();
        assert_eq!(got[0], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(got[2], "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(got[3], "900150983cd24fb0d6963f7d28e17f72");
        assert!(got[1].starts_with("ddaf35a193617aba"));
        assert_eq!(matches("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD", &got), Some("SHA-256"));
        assert_eq!(matches("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  ubuntu.iso", &got), Some("SHA-256"));
        assert_eq!(matches("ba7816bf8f01cfea414140de5dae2223 b00361a396177a9cb410ff61f20015ad", &got), Some("SHA-256"), "split in two (#180)");
        assert_eq!(matches("md5: 900150983cd24fb0d6963f7d28e17f72", &got), Some("MD5"));
        assert_eq!(matches("900150983cd24fb0d6963f7d28e17f73", &got), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
