//! A song's lyrics, as the shell finds them (core/Lyrics.qml): the file you picked for it, else a
//! .lrc beside the song, else lrclib.net (synced lines, or plain words); timed lines parsed from LRC.

use std::process::Command;

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State { #[default] None, Loading, Ok, Missing }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Lyrics { pub key: String, pub state: State, pub lines: Vec<(f32, String)>, pub plain: String }

/// the shell's key for a song's picked file: djb2-xor over the UTF-16 of "artist\u{1}title"
fn hash(t: &str) -> String {
    let mut h: u32 = 5381;
    for c in t.encode_utf16() { h = (h.wrapping_mul(33)) ^ c as u32; }
    format!("{h:x}")
}

/// timed lines out of LRC ("[01:02.34]words", several stamps a line allowed), word stamps dropped
pub fn parse(lrc: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    for l in lrc.lines() {
        let mut rest = l.trim();
        let mut times = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let stamp = &r[..end];
            let Some((m, sec)) = stamp.split_once(':') else { break };
            let (Ok(m), Ok(sec)) = (m.parse::<f32>(), sec.replacen(':', ".", 1).parse::<f32>()) else { break };
            times.push(m * 60.0 + sec);
            rest = &r[end + 1..];
        }
        // (word stamps <00:01.23> out)
        let mut text = String::new();
        let mut skip = false;
        for ch in rest.chars() {
            match ch { '<' => skip = true, '>' if skip => skip = false, _ if !skip => text.push(ch), _ => {} }
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for t in times { out.push((t, text.clone())); }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn picked(key: &str) -> Option<String> {
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok())?;
    v["lyrics"]["files"][format!("k{}", hash(key))].as_str().map(String::from).filter(|s| !s.is_empty())
}

/// the lyrics for a song (on a thread: it may ask lrclib.net)
pub fn fetch(m: &crate::widgets::Media) -> Lyrics {
    let key = format!("{}\u{1}{}", m.artist, m.title);
    let mut out = Lyrics { key: key.clone(), state: State::Missing, ..Default::default() };
    // the file you picked, or the song's own .lrc
    let song = m.url.strip_prefix("file://").map(|u| percent_decode(u)).unwrap_or_default();
    let beside = std::path::Path::new(&song).with_extension("lrc");
    for f in [picked(&key).map(std::path::PathBuf::from), (!song.is_empty()).then_some(beside)].into_iter().flatten() {
        if let Ok(t) = std::fs::read_to_string(&f) {
            if t.trim().is_empty() { continue; }
            out.lines = parse(&t);
            if out.lines.is_empty() { out.plain = t.trim().to_string(); }
            out.state = State::Ok;
            return out;
        }
    }
    // (the song's name goes to lrclib.net: not when Settings has online lyrics off)
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if v["lyrics"]["online"].as_bool() == Some(false) { out.state = State::Missing; return out; }
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let mut u = format!("https://lrclib.net/api/get?artist_name={}&track_name={}", enc(&m.artist), enc(&m.title));
    if !m.album.is_empty() { u += &format!("&album_name={}", enc(&m.album)); }
    if m.len > 0.0 { u += &format!("&duration={}", m.len.round()); }
    let Some(o) = Command::new("curl").args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "12", "-A", "monolith (https://github.com/apolloKapa/monolith)", &u]).output().ok() else { return out };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) else { return out };
    out.lines = v["syncedLyrics"].as_str().map(parse).unwrap_or_default();
    out.plain = v["plainLyrics"].as_str().unwrap_or("").to_string();
    out.state = if !out.lines.is_empty() || !out.plain.is_empty() { State::Ok } else { State::Missing };
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() { if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; } }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// the line playing at `pos` (seconds)
pub fn index_at(lines: &[(f32, String)], pos: f64) -> Option<usize> {
    let mut i = None;
    for (k, (t, _)) in lines.iter().enumerate() { if (*t as f64) <= pos + 0.25 { i = Some(k); } else { break; } }
    i
}

/// a lyrics file picked for this song (zenity or kdialog), kept as the shell keeps it
pub fn pick(m: &crate::widgets::Media) -> bool {
    let key = format!("{}\u{1}{}", m.artist, m.title);
    let o = Command::new("sh").args(["-c", "if command -v zenity >/dev/null; then zenity --file-selection --title='Lyrics for this song' --file-filter='Lyrics (.lrc, .txt) | *.lrc *.LRC *.txt' --file-filter='All files | *'; elif command -v kdialog >/dev/null; then kdialog --title 'Lyrics for this song' --getopenfilename \"$HOME\" 'Lyrics (*.lrc *.txt)'; else notify-send -a Monolith 'No file chooser' 'Install zenity or kdialog to pick a lyrics file'; fi"]).output();
    let Some(path) = o.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|p| !p.is_empty()) else { return false };
    crate::settings::write(&format!("lyrics.files.k{}", hash(&key)), path.into())
}
