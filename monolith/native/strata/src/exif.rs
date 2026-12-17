//! When a photo was taken: the EXIF DateTimeOriginal in a JPEG (or a TIFF-based raw file), read
//! straight from the file, for renaming photos by their date.

use std::path::Path;

/// "2024:07:14 18:03:55" → (2024, 7, 14, 18, 3, 55)
pub type Taken = (i32, u32, u32, u32, u32, u32);

pub fn taken(path: &Path) -> Option<Taken> {
    taken_how(path).map(|(d, _)| d)
}

/// …and whether it is the capture date (DateTimeOriginal: true) or only the date the picture
/// was last written (DateTime, set by an editor or an export: false) (#346)
pub fn taken_how(path: &Path) -> Option<(Taken, bool)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 256 * 1024];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    let tiff = if buf.starts_with(&[0xFF, 0xD8]) { jpeg_exif(&buf)? } else if buf.starts_with(b"II*\0") || buf.starts_with(b"MM\0*") { &buf[..] } else { return None };
    date_in(tiff)
}

/// the TIFF block in a JPEG's APP1 Exif segment
fn jpeg_exif(b: &[u8]) -> Option<&[u8]> {
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if marker == 0xE1 && b.get(i + 4..i + 10) == Some(b"Exif\0\0") {
            return b.get(i + 10..(i + 2 + len).min(b.len()));
        }
        if marker == 0xDA {
            return None;
        }
        i += 2 + len;
    }
    None
}

/// a day and a time there can be (the 30th of February was taken for one (#793))
fn real(d: Taken) -> Option<Taken> {
    let leap = d.0 % 4 == 0 && (d.0 % 100 != 0 || d.0 % 400 == 0);
    let days = match d.1 {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + leap as u32,
        _ => return None,
    };
    (d.0 > 1900 && (1..=days).contains(&d.2) && d.3 < 24 && d.4 < 60 && d.5 <= 60).then_some(d)
}

fn date_in(t: &[u8]) -> Option<(Taken, bool)> {
    let le = t.get(0..2)? == b"II";
    let u16_at = |o: usize| -> Option<u16> { let s = t.get(o..o + 2)?; Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) }) };
    let u32_at = |o: usize| -> Option<u32> { let s = t.get(o..o + 4)?; Some(if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) }) };
    // the entries of a directory: (tag, the value's place)
    let find = |ifd: usize, want: u16| -> Option<usize> {
        let n = u16_at(ifd)? as usize;
        (0..n.min(400)).find_map(|k| {
            let e = ifd + 2 + k * 12;
            (u16_at(e)? == want).then_some(e + 8)
        })
    };
    let ifd0 = u32_at(4)? as usize;
    let text_at = |value: usize| -> Option<Taken> {
        let off = u32_at(value)? as usize;
        let s = std::str::from_utf8(t.get(off..off + 19)?).ok()?;
        let num = |a: usize, b: usize| s.get(a..b).filter(|x| x.bytes().all(|c| c.is_ascii_digit()))?.parse::<u32>().ok();
        let y = num(0, 4)? as i32;
        real((y, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?))
    };
    // DateTimeOriginal (0x9003) in the Exif directory (0x8769), else DateTime (0x0132)
    if let Some(v) = find(ifd0, 0x8769) {
        if let Some(d) = u32_at(v).and_then(|exif| find(exif as usize, 0x9003)).and_then(text_at) {
            return Some((d, true));
        }
    }
    find(ifd0, 0x0132).and_then(text_at).map(|d| (d, false))
}

/// a date written with % codes: %Y %m %d %H %M %S
pub fn format(d: Taken, f: &str) -> String {
    f.replace("%Y", &format!("{:04}", d.0)).replace("%m", &format!("{:02}", d.1)).replace("%d", &format!("{:02}", d.2)).replace("%H", &format!("{:02}", d.3)).replace("%M", &format!("{:02}", d.4)).replace("%S", &format!("{:02}", d.5))
}

/// a file's time (seconds) as a date
pub fn of_secs(secs: i64) -> Taken {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    (tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a small JPEG with an Exif block, made by hand: big-endian TIFF, IFD0 → Exif IFD → 0x9003
    fn sample(le: bool) -> Vec<u8> {
        let w16 = |v: u16| if le { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() };
        let w32 = |v: u32| if le { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() };
        let mut t: Vec<u8> = if le { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        t.extend(w32(8));
        // IFD0 at 8: one entry, the Exif pointer → 26
        t.extend(w16(1));
        t.extend(w16(0x8769));
        t.extend(w16(4));
        t.extend(w32(1));
        t.extend(w32(26));
        t.extend(w32(0));
        // Exif IFD at 26: DateTimeOriginal, ASCII 20, at 44
        t.extend(w16(1));
        t.extend(w16(0x9003));
        t.extend(w16(2));
        t.extend(w32(20));
        t.extend(w32(44));
        t.extend(w32(0));
        t.extend(b"2024:07:14 18:03:55\0");
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1];
        j.extend(((t.len() + 8) as u16).to_be_bytes());
        j.extend(b"Exif\0\0");
        j.extend(t);
        j.extend([0xFF, 0xD9]);
        j
    }

    #[test]
    fn the_date_is_found() {
        let d = std::env::temp_dir().join(format!("strata-exif-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for le in [true, false] {
            let f = d.join(format!("p{le}.jpg"));
            std::fs::write(&f, sample(le)).unwrap();
            let got = taken(&f).expect("a date");
            assert_eq!(got, (2024, 7, 14, 18, 3, 55));
            assert_eq!(format(got, "%Y-%m-%d %H.%M"), "2024-07-14 18.03");
            assert_eq!(taken_how(&f).map(|x| x.1), Some(true), "the capture date (#346)");
        }
        std::fs::write(d.join("x.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        assert!(taken(&d.join("x.jpg")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_days_there_are() {
        assert!(real((2026, 2, 28, 12, 0, 0)).is_some() && real((2024, 2, 29, 23, 59, 60)).is_some());
        for bad in [(2026, 2, 30, 12, 0, 0), (2026, 2, 29, 12, 0, 0), (2100, 2, 29, 1, 1, 1), (2026, 13, 1, 0, 0, 0), (2026, 4, 31, 0, 0, 0), (2026, 1, 0, 0, 0, 0), (2026, 1, 1, 24, 0, 0), (0, 1, 1, 0, 0, 0)] {
            assert!(real(bad).is_none(), "{bad:?}");
        }
    }
}
