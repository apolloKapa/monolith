//! Text read off a picture: the capture menu's Text and Translate. Tesseract reads scanned pages;
//! a game's menu or words over a photo it mostly doesn't see at all. This reads them with
//! PaddleOCR's small models (PP-OCR, Apache-2.0), run by rten (no Python, nothing to install):
//! one finds the lines, one reads Latin letters, Chinese and Japanese, and a small one each reads
//! Korean, Greek, Cyrillic, Arabic, Hindi and Thai. Which one a picture needs is found out by
//! reading a few of its lines with each.
//!
//! The models aren't shipped: they're fetched once (31 MB, the others about 8 MB each), kept in
//! ~/.cache/monolith/reader and checked against the sums here. The reading itself is done by the
//! shell's own program started again as `monolith-bar read`, so its memory goes when it's done.
//! Built without the "reader" feature (an older Rust), or with no way to fetch them: tesseract.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tiny_skia::Pixmap;

/// a line of text on the picture (its pixels)
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub text: String }

/// a model: its id, PaddlePaddle's repository and the version of it, its size and checksum
struct Model { id: &'static str, repo: &'static str, rev: &'static str, size: u64, sum: &'static str }
const MODELS: &[Model] = &[
    Model { id: "find", repo: "PP-OCRv6_small_det_onnx", rev: "28fe5895c24fd108c19eb3e8479f4ab385fbfc62", size: 9880512, sum: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e" },
    Model { id: "main", repo: "PP-OCRv6_small_rec_onnx", rev: "b8f84f0b80c529de40b4fbb3544b84fa7233a513", size: 21159378, sum: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634" },
    Model { id: "korean", repo: "korean_PP-OCRv5_mobile_rec_onnx", rev: "5c6f574b8e2230adf4287b33e736d71b9fabd28e", size: 13418787, sum: "92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08" },
    Model { id: "cyrillic", repo: "cyrillic_PP-OCRv5_mobile_rec_onnx", rev: "2cef88145434beb8afa9dd82d77d799eb1ad7b29", size: 8048799, sum: "5371ee1ddaa7983cc62d0818d99e982b6804638c85e4f960d59a574094e172e5" },
    Model { id: "greek", repo: "el_PP-OCRv5_mobile_rec_onnx", rev: "8152b89d2ee0e1d4c92decab75fe75e5e3d836b6", size: 7808735, sum: "2acf17fcaea2bc81b878e311e6263b8885f48bb03796f75f9f30ed3242bbaa6d" },
    Model { id: "arabic", repo: "arabic_PP-OCRv5_mobile_rec_onnx", rev: "14aaedcd75825982689ecf5cd64ab33ee083215a", size: 7998947, sum: "799113ebf267fbe742deb99eb36e8d42c9ddc5291ceacf92add41b4d52a59110" },
    Model { id: "hindi", repo: "devanagari_PP-OCRv5_mobile_rec_onnx", rev: "251aec19e36739540d35e2cc943f6aa7503b98e5", size: 7912311, sum: "cb789212ce96c69d3e74728ae4309d179281d68cb3945d0616b67cafab41c986" },
    Model { id: "thai", repo: "th_PP-OCRv5_mobile_rec_onnx", rev: "1d4adbbafb1034a2fd6618498575b81ea7b69f69", size: 7891015, sum: "27618be66018f8598ac0a526a593f9f1cebf794e7eded93428e8fb016e537f5f" },
];
/// the scripts with a model of their own, to pick from (Settings → Screenshots → Text to look for)
pub const SCRIPTS: &[(&str, &str)] = &[("korean", "Korean"), ("cyrillic", "Cyrillic"), ("greek", "Greek"), ("arabic", "Arabic"), ("hindi", "Hindi"), ("thai", "Thai")];

fn dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("XDG_CACHE_HOME").ok().filter(|x| x.starts_with('/')).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{home}/.cache"))).join("monolith/reader")
}
fn file_in(dir: &Path, id: &str) -> PathBuf { dir.join(format!("{id}.onnx")) }
/// whether a model is here whole (its sum was looked at when it came)
fn there_in(dir: &Path, m: &Model) -> bool { std::fs::metadata(file_in(dir, m.id)).is_ok_and(|f| f.len() == m.size) }
fn there(id: &str) -> bool { MODELS.iter().find(|m| m.id == id).is_some_and(|m| there_in(&dir(), m)) }
/// the models among `ids` that are here by their size but not by their sum (damaged since they
/// came): thrown away, so they're fetched again. Which ones (#959)
fn damaged(dir: &Path, models: &[Model], ids: &[&str]) -> Vec<&'static str> {
    let bad = |m: &&Model| ids.contains(&m.id) && there_in(dir, m) && !std::fs::read(file_in(dir, m.id)).is_ok_and(|b| sha256(&b) == m.sum);
    models.iter().filter(bad).map(|m| { let _ = std::fs::remove_file(file_in(dir, m.id)); m.id }).collect()
}

/// SHA-256 (the BSDs' program for it has another name on each)
pub fn sha256(b: &[u8]) -> String {
    fn primes(n: usize) -> Vec<u64> { let mut v: Vec<u64> = Vec::new(); let mut k = 2u64; while v.len() < n { if v.iter().all(|p| !k.is_multiple_of(*p)) { v.push(k); } k += 1; } v }
    // (the constants are the first 32 bits of the primes' roots past the point, worked out whole)
    fn root(p: u64, cube: bool) -> u32 {
        let (mut lo, mut hi) = (0u128, 1u128 << 40);
        let target = (p as u128) << if cube { 96 } else { 64 };
        while hi - lo > 1 { let m = (lo + hi) / 2; let v = if cube { m * m * m } else { m * m }; if v <= target { lo = m; } else { hi = m; } }
        lo as u32
    }
    let ps = primes(64);
    let k: Vec<u32> = ps.iter().map(|p| root(*p, true)).collect();
    let mut h: Vec<u32> = ps[..8].iter().map(|p| root(*p, false)).collect();
    let mut tail = b[b.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 { tail.push(0); }
    tail.extend_from_slice(&((b.len() as u64) * 8).to_be_bytes());
    let mut w = [0u32; 64];
    for c in b.chunks_exact(64).chain(tail.chunks_exact(64)) {
        for i in 0..16 { w[i] = u32::from_be_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]]); }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = [0u32; 8];
        v.copy_from_slice(&h);
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let t1 = v[7].wrapping_add(s1).wrapping_add((v[4] & v[5]) ^ (!v[4] & v[6])).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let t2 = s0.wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) { *a = a.wrapping_add(b); }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// one fetch of a model at a time (Text pressed while the others still come): the files being
/// fetched now, and a word to those who wait when one is done
static BUSY: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
static FREED: std::sync::Condvar = std::sync::Condvar::new();
/// a model's fetch, held: let go when it's dropped
struct Mine(PathBuf);
impl Drop for Mine {
    fn drop(&mut self) { BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| *p != self.0); FREED.notify_all(); }
}

/// why models didn't come: their folder couldn't be made (the system's word for it), or the
/// fetch itself failed
#[derive(Debug, PartialEq)]
enum Short { Folder(String), Net }
impl Short {
    fn say(&self) -> String {
        match self {
            Short::Folder(e) => crate::i18n::trf("The text reader's folder couldn't be made: {}", &[e]),
            Short::Net if crate::net::off() => crate::i18n::tr("The text reader has to be fetched once, and Internet lookups are off (Settings → General)").into(),
            Short::Net => crate::i18n::tr("The text reader couldn't be fetched. Is this PC online?").into(),
        }
    }
}

/// the models asked for, fetched if they aren't here; `say` is told how far it is (MB, of MB)
fn fetch(ids: &[&str], say: &dyn Fn(u32, u32)) -> Result<(), Short> { fetch_in(&dir(), MODELS, ids, say, &curl) }

/// a model's file fetched to `part` (`far`: its bytes so far). Whether it came
fn curl(m: &Model, part: &Path, far: &dyn Fn(u64)) -> bool {
    let url = format!("https://huggingface.co/PaddlePaddle/{}/resolve/{}/inference.onnx", m.repo, m.rev);
    let Ok(mut c) = crate::net::curl().args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--connect-timeout", "10", "--max-time", "600", "--speed-limit", "1000", "--speed-time", "20", "-A", "Monolith", "-o"]).arg(part).arg(&url).stderr(Stdio::null()).spawn() else { return false };
    loop {
        far(std::fs::metadata(part).map_or(0, |f| f.len()));
        match c.try_wait() { Ok(Some(s)) => return s.success(), Ok(None) => std::thread::sleep(std::time::Duration::from_millis(150)), Err(_) => return false }
    }
}

/// `models`' ones named in `ids` fetched into `dir` by `get`, the ones that aren't there yet.
/// One that fails ends it: the ones that came before it stay, and are used (#960)
fn fetch_in(dir: &Path, models: &[Model], ids: &[&str], say: &dyn Fn(u32, u32), get: &dyn Fn(&Model, &Path, &dyn Fn(u64)) -> bool) -> Result<(), Short> {
    // (what's here is looked at before anything is waited for. Every fetch stood behind one lock
    // held for the whole list, up to ten minutes a model: a scan with its models here waited
    // for the other languages to come (#958))
    let want: Vec<&Model> = models.iter().filter(|m| ids.contains(&m.id) && !there_in(dir, m)).collect();
    if want.is_empty() { return Ok(()); }
    let all: u64 = want.iter().map(|m| m.size).sum();
    std::fs::create_dir_all(dir).map_err(|e| Short::Folder(e.to_string()))?;
    let mut done = 0;
    for m in want {
        let (part, to) = (dir.join(format!("{}.part", m.id)), file_in(dir, m.id));
        say((done / 1_000_000) as u32, (all / 1_000_000) as u32);
        // (each model by itself: another's fetch of this one is waited for, then it's looked at
        // again; the others are free meanwhile (#958))
        let mine = {
            let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
            while busy.contains(&to) { busy = FREED.wait(busy).unwrap_or_else(|e| e.into_inner()); }
            if there_in(dir, m) { done += m.size; continue; }
            busy.push(to.clone());
            Mine(to.clone())
        };
        let _ = std::fs::remove_file(&part);
        // (what came is what was meant to: its size and its sum, or it's thrown away)
        let ok = get(m, &part, &|n| say(((done + n) / 1_000_000) as u32, (all / 1_000_000) as u32)) && std::fs::read(&part).is_ok_and(|b| b.len() as u64 == m.size && sha256(&b) == m.sum) && std::fs::rename(&part, &to).is_ok();
        if !ok { let _ = std::fs::remove_file(&part); }
        drop(mine);
        if !ok { return Err(Short::Net); }
        done += m.size;
    }
    Ok(())
}

/// it can read here and now, with nothing to fetch first
pub fn ready() -> bool { cfg!(feature = "reader") && there("find") && there("main") }

/// the scripts switched on (all, unless some were switched off)
pub fn scripts_on(v: &Value) -> Vec<String> { SCRIPTS.iter().filter(|(id, _)| v["capture"]["scripts"][*id].as_bool() != Some(false)).map(|(id, _)| id.to_string()).collect() }

/// the picture's lines of text, top to bottom. `say`: how far the models' coming is
pub fn read(shot: &Pixmap, say: &dyn Fn(u32, u32)) -> Result<Vec<Line>, String> { read_more(shot, say).map(|r| r.0) }

/// the same, and the scripts whose readers were wanted for it and couldn't be fetched (their names)
pub fn read_more(shot: &Pixmap, say: &dyn Fn(u32, u32)) -> Result<(Vec<Line>, Vec<String>), String> {
    let v = crate::prefs::load();
    // (why its own reader didn't read it: kept for when tesseract can't either (#962))
    let mut own = None;
    if cfg!(feature = "reader") {
        match fetch(&["find", "main"], say) {
            Ok(()) => match own_read(shot, &scripts_on(&v), say) { Ok(r) => return Ok(r), Err(e) => own = Some(e) },
            Err(e) => own = Some(e.say()),
        }
    }
    tesseract(shot, v["capture"]["ocr"].as_str().unwrap_or("eng")).map(|l| (l, Vec::new())).map_err(|t| both(own, t))
}

/// the picture read by its own models (the first two are here), and the scripts left out
fn own_read(shot: &Pixmap, on: &[String], say: &dyn Fn(u32, u32)) -> Result<(Vec<Line>, Vec<String>), String> {
    let mut ran = run(shot, on);
    // (a model that's whole by its size but damaged: the reader stopped at every try, and tesseract
    // was never asked. Their sums are looked at now, a damaged one is thrown away and fetched once
    // more; what still fails goes on to tesseract (#959))
    let all: Vec<&str> = ["find", "main"].into_iter().chain(on.iter().map(String::as_str)).collect();
    let gone = match &ran { Err(_) => damaged(&dir(), MODELS, &all), Ok(r) => damaged(&dir(), MODELS, &r.bad.iter().map(String::as_str).collect::<Vec<_>>()) };
    if ran.is_err() && !gone.is_empty() {
        fetch(&["find", "main"], say).map_err(|e| e.say())?;
        ran = run(shot, on);
    }
    let mut ran = ran?;
    let missing: Vec<&str> = on.iter().map(String::as_str).filter(|s| !there(s)).collect();
    let mut left = Vec::new();
    if !missing.is_empty() {
        if ran.unsure {
            let _ = fetch(&missing, say);
            let still: Vec<&str> = missing.iter().copied().filter(|s| !there(s)).collect();
            // (the ones that came are asked, whatever became of the rest: one that failed later
            // left the ones before it unused for this picture (#960))
            if still.len() < missing.len() { if let Ok(again) = run(shot, on) { ran = again; } }
            left = SCRIPTS.iter().filter(|(id, _)| still.contains(id)).map(|(_, name)| name.to_string()).collect();
        }
        // (read well without them: they come meanwhile, for the next one)
        else { let m: Vec<String> = missing.iter().map(|s| s.to_string()).collect(); std::thread::spawn(move || { let m: Vec<&str> = m.iter().map(String::as_str).collect(); let _ = fetch(&m, &|_, _| {}); }); }
    }
    Ok((ran.lines, left))
}

/// what's said when tesseract couldn't read it either: why its own reader didn't, and what
/// tesseract said. "Is this PC online?" only when a fetch failed: it was said for a tesseract
/// that isn't installed, whatever had gone before (#962)
fn both(own: Option<String>, t: Tess) -> String {
    match (own, t) {
        (Some(o), Tess::Missing) => o,
        (None, Tess::Missing) => crate::i18n::tr("Tesseract isn't installed").into(),
        (Some(o), Tess::Failed(t)) => format!("{o} (tesseract: {t})"),
        (None, Tess::Failed(t)) => t,
    }
}

/// what `monolith-bar read` made of a picture: its lines, whether it wasn't sure of them, and
/// the scripts whose models it couldn't open
struct Ran { lines: Vec<Line>, unsure: bool, bad: Vec<String> }

/// the picture given to `monolith-bar read`
fn run(shot: &Pixmap, scripts: &[String]) -> Result<Ran, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // (the shell updated under itself: the file it was started from is gone, its own copy isn't)
    let exe = if exe.exists() { exe } else { PathBuf::from("/proc/self/exe") };
    let have: Vec<&str> = scripts.iter().map(String::as_str).filter(|s| there(s)).collect();
    let mut c = Command::new(exe).arg("read").arg(dir()).arg(have.join(",")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut raw = format!("P6 {} {} 255\n", shot.width(), shot.height()).into_bytes();
    raw.extend(shot.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
    let mut i = c.stdin.take().ok_or("no pipe")?;
    let wrote = i.write_all(&raw);
    drop(i);
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    let v: Value = if o.status.success() && wrote.is_ok() { serde_json::from_slice(&o.stdout).unwrap_or(Value::Null) } else { Value::Null };
    let Some(l) = v["lines"].as_array() else { return Err(crate::i18n::tr("The text reader stopped").into()) };
    let n = |x: &Value| x.as_f64().unwrap_or(0.0) as f32;
    let bad = v["bad"].as_array().map(|b| b.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    Ok(Ran { lines: l.iter().map(|l| Line { x: n(&l["x"]), y: n(&l["y"]), w: n(&l["w"]), h: n(&l["h"]), text: l["text"].as_str().unwrap_or("").into() }).collect(), unsure: v["unsure"].as_bool() == Some(true), bad })
}

/// why tesseract didn't read it: it isn't installed, or what went wrong
#[derive(Debug, PartialEq)]
enum Tess { Missing, Failed(String) }

/// the same by tesseract, in the languages it was set to
fn tesseract(shot: &Pixmap, lang: &str) -> Result<Vec<Line>, Tess> { tesseract_by("tesseract", shot, lang) }
fn tesseract_by(program: &str, shot: &Pixmap, lang: &str) -> Result<Vec<Line>, Tess> {
    let png = shot.encode_png().map_err(|e| Tess::Failed(e.to_string()))?;
    let mut c = match Command::new(program).args(["-", "-", "-l", lang, "tsv"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Tess::Missing),
        Err(e) => return Err(Tess::Failed(e.to_string())),
    };
    if let Some(mut i) = c.stdin.take() { let _ = i.write_all(&png); }
    let o = c.wait_with_output().map_err(|e| Tess::Failed(e.to_string()))?;
    if !o.status.success() { return Err(Tess::Failed(String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("tesseract").trim().to_string())); }
    Ok(tsv(&String::from_utf8_lossy(&o.stdout)))
}

/// whether a space goes between two of tesseract's words on a line: the words, the gap between
/// their boxes and how high the line is. One went between every two, so Chinese or Japanese
/// characters found one by one came out spaced, and a mark found by itself stood off its word (#963)
fn spaced(before: &str, after: &str, gap: f32, h: f32) -> bool {
    let (Some(a), Some(b)) = (before.chars().last(), after.chars().next()) else { return false };
    // (written without spaces: only a real gap, half a letter wide or more, is one)
    if crate::i18n::cjk(a) && crate::i18n::cjk(b) { return gap > h * 0.5; }
    // (a mark by itself right against its word: "name" "." "txt", "Hello" ",")
    let mark = |t: &str| t.chars().all(|c| c.is_ascii_punctuation());
    if mark(before) || mark(after) { return gap > h * 0.12; }
    true
}

/// tesseract's table of words put together into its lines
fn tsv(t: &str) -> Vec<Line> {
    let mut out: Vec<(String, Line)> = Vec::new();
    // (the word before on the line: its text, its left edge and its width)
    let mut last = (String::new(), 0.0f32, 0.0f32);
    for l in t.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 12 || f[0] != "5" || f[11].trim().is_empty() { continue; }
        let n = |i: usize| f[i].parse::<f32>().unwrap_or(0.0);
        let (key, x, y, w, h) = (f[1..5].join("."), n(6), n(7), n(8), n(9));
        let word = f[11].trim();
        match out.last_mut().filter(|o| o.0 == key) {
            Some((_, l)) => {
                // (between the two boxes, whichever comes first: Arabic's words run to the left)
                let gap = (x - (last.1 + last.2)).max(last.1 - (x + w));
                let space = if spaced(&last.0, word, gap, l.h.max(h)) { " " } else { "" };
                let (r, b) = ((l.x + l.w).max(x + w), (l.y + l.h).max(y + h)); l.x = l.x.min(x); l.y = l.y.min(y); l.w = r - l.x; l.h = b - l.y; l.text = format!("{}{space}{word}", l.text);
            }
            None => out.push((key, Line { x, y, w, h, text: word.into() })),
        }
        last = (word.to_string(), x, w);
    }
    out.into_iter().map(|o| o.1).collect()
}

/// `monolith-bar read DIR SCRIPTS`: the picture on stdin (P6), its lines on stdout
pub fn main(args: &[String]) -> i32 {
    let mut b = Vec::new();
    if std::io::stdin().read_to_end(&mut b).is_err() { return 1; }
    let Some(px) = crate::capture::ppm(&b) else { return 1 };
    drop(b);
    let scripts: Vec<&str> = args.get(1).map(|s| s.split(',').filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    match args.first().and_then(|d| look(&px, d, &scripts)) {
        Some((l, unsure, bad)) => { println!("{}", json!({ "unsure": unsure, "bad": bad, "lines": l.iter().map(|l| json!({ "x": l.x, "y": l.y, "w": l.w, "h": l.h, "text": l.text })).collect::<Vec<_>>() })); 0 }
        None => 1,
    }
}

#[cfg(not(feature = "reader"))]
fn look(_: &Pixmap, _: &str, _: &[&str]) -> Option<(Vec<Line>, bool, Vec<String>)> { None }
#[cfg(feature = "reader")]
use eye::look;

#[cfg(feature = "reader")]
mod eye {
    use super::Line;
    use rten_tensor::prelude::*;
    use rten_tensor::{NdTensor, Tensor};
    use tiny_skia::Pixmap;

    /// a part of the picture resized to w × h, as the models take it: blue, green, red, a plane each
    /// (made smaller: each pixel the average of what it covers, or thin letters break up)
    fn plane(px: &Pixmap, r: [f32; 4], w: usize, h: usize, turn: bool, norm: impl Fn(usize, f32) -> f32) -> Vec<f32> {
        let (pw, ph) = (px.width() as i32, px.height() as i32);
        let d = px.data();
        let mut out = vec![0f32; w * h * 3];
        // (turned: a column of text laid on its side, its top at the left)
        let (kx, ky) = if turn { (r[3] / w as f32, r[2] / h as f32) } else { (r[2] / w as f32, r[3] / h as f32) };
        let taps = |k: f32| (k.ceil() as i32).clamp(1, 6);
        let (tx, ty) = (taps(kx), taps(ky));
        let at = |x: f32, y: f32, c: usize| -> f32 {
            let (x, y) = (x - 0.5, y - 0.5);
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let (x, y) = (x.floor() as i32, y.floor() as i32);
            let g = |x: i32, y: i32| d[((y.clamp(0, ph - 1) * pw + x.clamp(0, pw - 1)) * 4) as usize + 2 - c] as f32;
            (g(x, y) * (1.0 - fx) + g(x + 1, y) * fx) * (1.0 - fy) + (g(x, y + 1) * (1.0 - fx) + g(x + 1, y + 1) * fx) * fy
        };
        for oy in 0..h { for ox in 0..w { for c in 0..3 {
            let mut sum = 0.0;
            for j in 0..ty { for i in 0..tx {
                let (u, v) = ((ox as f32 + (i as f32 + 0.5) / tx as f32) * kx, (oy as f32 + (j as f32 + 0.5) / ty as f32) * ky);
                sum += if turn { at(r[0] + r[2] - v, r[1] + u, c) } else { at(r[0] + u, r[1] + v, c) };
            } }
            out[c * w * h + oy * w + ox] = norm(c, sum / (tx * ty) as f32 / 255.0);
        } } }
        out
    }

    fn run(m: &rten::Model, data: Vec<f32>, h: usize, w: usize) -> Option<Tensor<f32>> {
        m.run_one(NdTensor::from_data([1, 3, h, w], data).into(), None).ok()?.try_into().ok()
    }

    /// where the text is: boxes [x, y, w, h] on the picture
    fn find(m: &rten::Model, px: &Pixmap) -> Option<Vec<[f32; 4]>> {
        let (w, h) = (px.width() as f32, px.height() as f32);
        // (a small piece made bigger: the finder misses letters that fill little of what it's shown;
        // a whole big screen no bigger than 2560)
        let k = (736.0 / w.min(h)).clamp(1.0, 2.0).min(2560.0 / w.max(h));
        let side = |x: f32| (((x * k / 32.0).round() as usize).max(1)) * 32;
        let (nw, nh) = (side(w), side(h));
        let (mean, dev) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        let o = run(m, plane(px, [0.0, 0.0, w, h], nw, nh, false, |c, v| (v - mean[c]) / dev[c]), nh, nw)?;
        let o = o.to_vec();
        if o.len() != nw * nh { return None; }
        let (kx, ky) = (w / nw as f32, h / nh as f32);
        let mut seen = vec![false; o.len()];
        let mut out = Vec::new();
        let mut stack = Vec::new();
        for s in 0..o.len() {
            if seen[s] || o[s] <= 0.2 { continue; }
            let (mut x0, mut y0, mut x1, mut y1, mut sum, mut n) = (nw, nh, 0, 0, 0.0, 0);
            seen[s] = true;
            stack.push(s);
            while let Some(i) = stack.pop() {
                let (x, y) = (i % nw, i / nw);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                sum += o[i]; n += 1;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (a, b) = (x as i32 + dx, y as i32 + dy);
                    if a < 0 || b < 0 || a >= nw as i32 || b >= nh as i32 { continue; }
                    let j = b as usize * nw + a as usize;
                    if !seen[j] && o[j] > 0.2 { seen[j] = true; stack.push(j); }
                }
            }
            let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
            if bw.min(bh) < 3.0 || sum / (n as f32) < 0.45 { continue; }
            // (the finder marks the middle of a line: let out by the share it was drawn in by)
            let out_by = bw * bh * 1.4 / (2.0 * (bw + bh));
            let (a, b) = ((x0 as f32 - out_by).max(0.0) * kx, (y0 as f32 - out_by).max(0.0) * ky);
            let (c, d) = (((x1 + 1) as f32 + out_by).min(nw as f32) * kx, ((y1 + 1) as f32 + out_by).min(nh as f32) * ky);
            out.push([a, b, c - a, d - b]);
        }
        // (top to bottom, and along a row)
        out.sort_by(|a, b| a[1].total_cmp(&b[1]));
        Some(out)
    }

    /// a reader and the letters it knows
    struct Reader { id: String, m: rten::Model, letters: Vec<&'static str> }
    fn reader(dir: &str, id: &str) -> Option<Reader> {
        let l = match id {
            "main" => include_str!("ocr/main.txt"), "korean" => include_str!("ocr/korean.txt"), "cyrillic" => include_str!("ocr/cyrillic.txt"), "greek" => include_str!("ocr/greek.txt"),
            "arabic" => include_str!("ocr/arabic.txt"), "hindi" => include_str!("ocr/hindi.txt"), "thai" => include_str!("ocr/thai.txt"), _ => return None,
        };
        Some(Reader { id: id.into(), m: rten::Model::load_file(format!("{dir}/{id}.onnx")).ok()?, letters: l.split_terminator('\n').collect() })
    }

    /// a line as one reader has it: its pieces (from, to: shares of its length; the text), how sure
    /// (spaces don't count: a reader that knows none of the letters is very sure of its spaces)
    #[derive(Clone, Default)]
    struct Said { bits: Vec<(f32, f32, String)>, sure: f32 }
    impl Said { fn has(&self, f: impl Fn(char) -> bool) -> bool { self.bits.iter().any(|b| b.2.chars().any(&f)) } }

    fn line(r: &Reader, px: &Pixmap, b: [f32; 4]) -> Said {
        let turn = b[3] > b[2] * 1.5;
        let (bw, bh) = if turn { (b[3], b[2]) } else { (b[2], b[3]) };
        let w = ((48.0 * bw / bh.max(1.0)).ceil() as usize).clamp(48, 3200).next_multiple_of(8);
        let Some(o) = run(&r.m, plane(px, b, w, 48, turn, |_, v| v * 2.0 - 1.0), 48, w) else { return Said::default() };
        let (steps, n) = (o.size(1), o.size(2));
        let o = o.to_vec();
        let (mut bits, mut sum, mut letters, mut all, mut last, mut end) = (Vec::<(f32, f32, String)>::new(), 0.0, 0, 0, 0, 0usize);
        for (at, step) in o.chunks_exact(n).enumerate() {
            let (i, p) = step.iter().enumerate().fold((0, f32::MIN), |m, (i, p)| if *p > m.1 { (i, *p) } else { m });
            if i != 0 && i != last {
                let c = r.letters.get(i - 1).copied().unwrap_or(" ");
                all += 1;
                let space = c.trim().is_empty();
                if !space { sum += p; letters += 1; }
                // (a step is a sixth of the line's height: over a height and a third with nothing in
                // it, and it's another text: two buttons side by side came out as one word)
                let (x0, x1) = (at as f32 / steps as f32, (at + 1) as f32 / steps as f32);
                if !turn && !space && !bits.is_empty() && at - end > 9 { bits.push((x0, x1, String::new())); }
                if bits.is_empty() { bits.push((x0, x1, String::new())); }
                if let Some(b) = bits.last_mut() { b.2.push_str(c); if !space { b.1 = x1; end = at; } }
            } else if i != 0 { end = at; if let Some(b) = bits.last_mut() { b.1 = (at + 1) as f32 / steps as f32; } }
            last = i;
        }
        // (more spaces than letters: letters it doesn't know)
        let sure = if letters == 0 { 0.0 } else { sum / letters as f32 * ((letters as f32 / all as f32) * 1.6).min(1.0) };
        for b in &mut bits { b.2 = b.2.trim().to_string(); if r.id == "arabic" { b.2 = logical(&b.2); } }
        bits.retain(|b| !b.2.is_empty());
        Said { bits, sure }
    }

    /// Arabic comes as it's seen, from the left: put in the order it's read (numbers and Latin words kept)
    pub fn logical(t: &str) -> String {
        let rtl = |c: char| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff);
        if !t.chars().any(rtl) { return t.to_string(); }
        let mut out = String::new();
        let mut run: Vec<char> = Vec::new();
        for c in t.chars().rev() {
            if c.is_ascii_alphanumeric() || (!run.is_empty() && matches!(c, '.' | ',' | ':' | '/' | '-')) { run.push(c); continue; }
            out.extend(run.drain(..).rev());
            out.push(c);
        }
        out.extend(run.drain(..).rev());
        out
    }

    /// a letter of that script and no other (A, O and E look the same in Greek and Cyrillic)
    fn own(id: &str, c: char) -> bool {
        match id {
            "greek" => "ΓΔΘΛΞΠΣΦΨΩ".contains(c) || ('ά'..='ώ').contains(&c) && !"βμπ".contains(c),
            "cyrillic" => matches!(c as u32, 0x400..=0x4ff), "korean" => matches!(c as u32, 0xac00..=0xd7a3 | 0x3130..=0x318f),
            "arabic" => matches!(c as u32, 0x600..=0x6ff), "hindi" => matches!(c as u32, 0x900..=0x97f), "thai" => matches!(c as u32, 0xe00..=0xe7f), _ => false,
        }
    }

    /// the lines another reader is asked about: the ones doubted (`hints`, a line each), then the
    /// widest few; and whether a reader that isn't here yet is worth waiting for. That went by
    /// the doubted ones alone: a wide Greek heading read as sure Latin capitals was asked about
    /// only once its reader had come by itself, for a later picture (#961)
    pub fn second(hints: &[bool], wide: Vec<usize>) -> (Vec<usize>, bool) {
        let mut ask: Vec<usize> = (0..hints.len()).filter(|i| hints[*i]).collect();
        ask.extend(wide.into_iter().filter(|i| !hints.get(*i).copied().unwrap_or(false)));
        let unsure = !ask.is_empty();
        (ask, unsure)
    }

    /// the picture's lines, whether another reader should be asked, and the scripts whose
    /// models couldn't be opened (None: one of the first two couldn't, or the finder failed)
    pub fn look(px: &Pixmap, dir: &str, scripts: &[&str]) -> Option<(Vec<Line>, bool, Vec<String>)> {
        let boxes = find(&rten::Model::load_file(format!("{dir}/find.onnx")).ok()?, px)?;
        if boxes.is_empty() { return Some((Vec::new(), false, Vec::new())); }
        let main = reader(dir, "main")?;
        let mut got: Vec<Said> = boxes.iter().map(|b| line(&main, px, *b)).collect();
        drop(main);
        // which lines another reader is asked about: the ones this one isn't sure of, and the widest
        // few whatever it says (Greek capitals are Latin ones to it, and it leaves out letters it
        // doesn't know without a word). Small Latin letters and Chinese or Japanese it knows well
        let known = |s: &Said| s.sure > 0.985 && { let n = |f: &dyn Fn(char) -> bool| s.bits.iter().flat_map(|b| b.2.chars()).filter(|c| f(*c)).count(); n(&|c: char| c.is_ascii_lowercase() || crate::i18n::cjk(c)) * 2 > n(&|c: char| c.is_alphanumeric()) };
        let hint = |s: &Said| s.sure < 0.93 || s.has(|c| own("greek", c) || own("cyrillic", c));
        let mut wide: Vec<usize> = (0..boxes.len()).filter(|i| !known(&got[*i])).collect();
        wide.sort_by(|a, b| (boxes[*b][2] / boxes[*b][3]).total_cmp(&(boxes[*a][2] / boxes[*a][3])));
        wide.truncate(4);
        let (ask, unsure) = second(&got.iter().map(hint).collect::<Vec<bool>>(), wide);
        if ask.is_empty() { return Some((lines(&boxes, &got), false, Vec::new())); }
        // (a script's model that can't be opened is told: it was left out without a word, at every try (#959))
        let mut bad: Vec<String> = Vec::new();
        let mut readers: Vec<(usize, Reader)> = scripts.iter().filter_map(|id| match reader(dir, id) { Some(r) => Some((0, r)), None => { bad.push(id.to_string()); None } }).collect();
        // (theirs is taken when it's surer, or has letters of its own the first one can't have had)
        let better = |r: &Reader, s: &Said, g: &Said| s.sure > g.sure + 0.03 || s.sure > 0.85 && s.sure > g.sure - 0.08 && s.has(|c| own(&r.id, c));
        for i in ask {
            // (the one that was right last goes first, and is enough when it's sure)
            readers.sort_by_key(|r| std::cmp::Reverse(r.0));
            let mut best: Option<(usize, Said)> = None;
            for (k, (_, r)) in readers.iter().enumerate() {
                let s = line(r, px, boxes[i]);
                let now = best.as_ref().map_or(&got[i], |b| &b.1);
                if (best.is_none() && better(r, &s, now)) || s.sure > now.sure + 0.03 { best = Some((k, s)); }
                if best.as_ref().is_some_and(|b| b.1.sure > 0.95 && b.1.has(|c| own(&readers[b.0].1.id, c))) { break; }
            }
            if let Some((k, s)) = best { if s.has(|c| own(&readers[k].1.id, c)) { readers[k].0 += 1; } got[i] = s; }
        }
        // (a script is there: the rest of the lines by its reader too)
        for (_, r) in readers.iter().filter(|r| r.0 > 0) {
            for (i, b) in boxes.iter().enumerate() {
                if known(&got[i]) || got[i].has(|c| own(&r.id, c)) { continue; }
                let s = line(r, px, *b);
                if s.has(|c| own(&r.id, c) || r.id == "greek" && ('Α'..='ω').contains(&c)) && better(r, &s, &Said { sure: s.sure.min(got[i].sure), ..Default::default() }) || s.sure > got[i].sure + 0.03 { got[i] = s; }
            }
        }
        Some((lines(&boxes, &got), unsure, bad))
    }

    fn lines(boxes: &[[f32; 4]], got: &[Said]) -> Vec<Line> {
        let mut out = Vec::new();
        for (b, g) in boxes.iter().zip(got).filter(|(_, g)| g.sure > 0.5) {
            if let [one] = &g.bits[..] { out.push(Line { x: b[0], y: b[1], w: b[2], h: b[3], text: one.2.clone() }); continue; }
            for (n, (x0, x1, t)) in g.bits.iter().enumerate() {
                // (a letter is told at its middle or after: let out to both sides, the ends to the box's)
                let x = if n == 0 { b[0] } else { b[0] + x0 * b[2] - b[3] * 0.5 };
                let end = if n + 1 == g.bits.len() { b[0] + b[2] } else { b[0] + x1 * b[2] + b[3] * 0.4 };
                out.push(Line { x, y: b[1], w: end - x, h: b[3], text: t.clone() });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(&[b'a'; 1000]), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn tesseracts_words_make_lines() {
        let t = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t10\t20\t30\t10\t96\tHello\n5\t1\t1\t1\t1\t2\t45\t18\t30\t14\t96\tthere\n5\t1\t1\t1\t2\t1\t10\t40\t30\t10\t96\tYou\n";
        assert_eq!(tsv(t), [Line { x: 10.0, y: 18.0, w: 65.0, h: 14.0, text: "Hello there".into() }, Line { x: 10.0, y: 40.0, w: 30.0, h: 10.0, text: "You".into() }]);
    }

    #[test]
    fn characters_found_one_by_one_get_no_spaces_between() {
        let head = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";
        let row = |line: u32, x: u32, w: u32, t: &str| format!("5\t1\t1\t1\t{line}\t1\t{x}\t20\t{w}\t20\t96\t{t}\n");
        let text = |rows: &[String]| tsv(&format!("{head}{}", rows.concat())).into_iter().map(|l| l.text).collect::<Vec<_>>();
        // (touching Japanese characters; a real gap between them is still one)
        assert_eq!(text(&[row(1, 10, 20, "日"), row(1, 31, 20, "本"), row(1, 52, 20, "語")]), ["日本語"]);
        assert_eq!(text(&[row(1, 10, 20, "日本"), row(1, 60, 20, "東京")]), ["日本 東京"]);
        // (a mark found by itself against its word: a file's name stays one; a dash with room stays apart)
        assert_eq!(text(&[row(1, 10, 60, "report_final"), row(1, 71, 3, "."), row(1, 75, 30, "txt")]), ["report_final.txt"]);
        assert_eq!(text(&[row(1, 10, 50, "Hello"), row(1, 61, 3, ","), row(1, 72, 50, "world")]), ["Hello, world"]);
        assert_eq!(text(&[row(1, 10, 20, "a"), row(1, 38, 8, "-"), row(1, 54, 20, "b")]), ["a - b"]);
        // (ordinary words keep their space, close together or not, and to the left as Arabic's go)
        assert_eq!(text(&[row(1, 10, 50, "Hello"), row(1, 61, 50, "there"), row(2, 10, 30, "You")]), ["Hello there", "You"]);
        assert_eq!(text(&[row(1, 100, 40, "زر"), row(1, 50, 40, "أي")]), ["زر أي"]);
        // (stacked, as in a column of Japanese: none)
        assert!(!spaced("日", "本", -20.0, 40.0));
    }

    /// a folder of its own for a test, and small stand-ins for the models: their ids and what's in them
    fn bench(name: &str, files: &[(&'static str, &'static [u8])]) -> (PathBuf, Vec<Model>) {
        let d = std::env::temp_dir().join(format!("monolith-reader-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        (d, files.iter().map(|(id, b)| Model { id, repo: "", rev: "", size: b.len() as u64, sum: Box::leak(sha256(b).into_boxed_str()) }).collect())
    }
    /// a fetch that writes what `files` has for the model (nothing: it fails)
    fn hand(files: &'static [(&'static str, &'static [u8])]) -> impl Fn(&Model, &Path, &dyn Fn(u64)) -> bool {
        move |m, part, _| files.iter().find(|f| f.0 == m.id).is_some_and(|f| std::fs::write(part, f.1).is_ok())
    }

    #[test]
    fn a_scan_with_its_models_here_does_not_wait_for_the_others_to_come() {
        const FILES: &[(&str, &[u8])] = &[("main", b"the main one"), ("greek", b"the greek one")];
        let (d, models) = bench("wait", FILES);
        assert_eq!(fetch_in(&d, &models, &["main"], &|_, _| {}, &hand(FILES)), Ok(()));
        // (Greek is coming, slowly: held until the scan below is through)
        let (started, has_started) = std::sync::mpsc::channel::<()>();
        let (go, may_go) = std::sync::mpsc::channel::<()>();
        let (d2, models2) = (d.clone(), bench("wait-2", FILES).1);
        let slow = std::thread::spawn(move || {
            let may_go = std::sync::Mutex::new(may_go);
            let started = std::sync::Mutex::new(started);
            fetch_in(&d2, &models2, &["greek"], &|_, _| {}, &|m, part, _| { let _ = started.lock().unwrap().send(()); let _ = may_go.lock().unwrap().recv(); std::fs::write(part, FILES.iter().find(|f| f.0 == m.id).unwrap().1).is_ok() })
        });
        has_started.recv_timeout(std::time::Duration::from_secs(20)).expect("the slow fetch began");
        let (done, is_done) = std::sync::mpsc::channel();
        let (d3, models3) = (d.clone(), bench("wait-3", FILES).1);
        std::thread::spawn(move || { let _ = done.send(fetch_in(&d3, &models3, &["main"], &|_, _| {}, &|_, _, _| false)); });
        // (it has its model: through at once, the other fetch still held)
        let through = is_done.recv_timeout(std::time::Duration::from_secs(20));
        let _ = go.send(());
        assert_eq!(through, Ok(Ok(())));
        assert_eq!(slow.join().unwrap(), Ok(()));
        assert!(there_in(&d, &models[1]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_fetches_of_one_model_fetch_it_once() {
        const FILES: &[(&str, &[u8])] = &[("greek", b"the greek one")];
        let (d, models) = bench("once", FILES);
        let times = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let both: Vec<_> = (0..2).map(|_| {
            let (d, models, times) = (d.clone(), bench("once-2", FILES).1, times.clone());
            std::thread::spawn(move || fetch_in(&d, &models, &["greek"], &|_, _| {}, &|m, part, _| { times.fetch_add(1, std::sync::atomic::Ordering::SeqCst); std::thread::sleep(std::time::Duration::from_millis(150)); std::fs::write(part, FILES.iter().find(|f| f.0 == m.id).unwrap().1).is_ok() }))
        }).collect();
        for t in both { assert_eq!(t.join().unwrap(), Ok(())); }
        assert_eq!(times.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(there_in(&d, &models[0]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_fetch_that_fails_later_keeps_the_ones_that_came() {
        const FILES: &[(&str, &[u8])] = &[("greek", b"the greek one"), ("arabic", b"the arabic one"), ("thai", b"the thai one")];
        const CAME: &[(&str, &[u8])] = &[("greek", b"the greek one"), ("arabic", b"cut sho")];
        let (d, models) = bench("later", FILES);
        // (Greek comes, Arabic comes cut short: said, Greek kept, nothing left half done)
        assert_eq!(fetch_in(&d, &models, &["greek", "arabic", "thai"], &|_, _| {}, &hand(CAME)), Err(Short::Net));
        assert_eq!(models.iter().map(|m| there_in(&d, m)).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        // (the next time only the missing ones are asked for)
        assert_eq!(fetch_in(&d, &models, &["greek", "arabic", "thai"], &|_, _| {}, &hand(&FILES[1..])), Ok(()));
        assert!(models.iter().all(|m| there_in(&d, m)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_model_is_thrown_away_and_comes_again() {
        const FILES: &[(&str, &[u8])] = &[("find", b"the finder"), ("main", b"the main one")];
        let (d, models) = bench("damaged", FILES);
        assert_eq!(fetch_in(&d, &models, &["find", "main"], &|_, _| {}, &hand(FILES)), Ok(()));
        assert!(damaged(&d, &models, &["find", "main"]).is_empty());
        // (the same size, other bytes: still "here" by its size)
        std::fs::write(file_in(&d, "main"), b"the m\0in one").unwrap();
        assert!(there_in(&d, &models[1]));
        assert_eq!(damaged(&d, &models, &["find", "main"]), ["main"]);
        assert!(there_in(&d, &models[0]) && !there_in(&d, &models[1]));
        assert_eq!(fetch_in(&d, &models, &["find", "main"], &|_, _| {}, &hand(FILES)), Ok(()));
        assert!(damaged(&d, &models, &["find", "main"]).is_empty() && there_in(&d, &models[1]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_not_called_an_outage() {
        const FILES: &[(&str, &[u8])] = &[("find", b"the finder")];
        let (d, models) = bench("folder", FILES);
        // (a file where the folder should go)
        std::fs::write(&d, b"in the way").unwrap();
        let why = fetch_in(&d.join("reader"), &models, &["find"], &|_, _| {}, &hand(FILES)).unwrap_err();
        assert!(matches!(why, Short::Folder(_)));
        assert!(!why.say().contains("online"));
        let _ = std::fs::remove_file(&d);
    }

    #[test]
    fn a_missing_tesseract_is_said_as_that() {
        let shot = Pixmap::new(2, 2).unwrap();
        assert_eq!(tesseract_by("monolith-test-no-such-program", &shot, "eng"), Err(Tess::Missing));
        // (no fetch was tried: nothing about being online)
        assert_eq!(both(None, Tess::Missing), "Tesseract isn't installed");
        // (its own reader's reason is kept, and tesseract's own beside it)
        assert_eq!(both(Some("The text reader stopped".into()), Tess::Missing), "The text reader stopped");
        assert_eq!(both(Some("The text reader stopped".into()), Tess::Failed("no eng".into())), "The text reader stopped (tesseract: no eng)");
        assert_eq!(both(None, Tess::Failed("no eng".into())), "no eng");
    }

    #[cfg(feature = "reader")]
    #[test]
    fn a_wide_line_waits_for_its_reader_as_a_doubted_one_does() {
        // (no line doubted, one asked about for its width: worth fetching a reader for)
        assert_eq!(eye::second(&[false, false, false], vec![1]), (vec![1], true));
        // (doubted ones first, a line never twice; nothing to ask: nothing to wait for)
        assert_eq!(eye::second(&[false, true, false], vec![1, 2]), (vec![1, 2], true));
        assert_eq!(eye::second(&[false, false], Vec::new()), (Vec::new(), false));
    }

    #[cfg(feature = "reader")]
    #[test]
    fn a_model_that_cannot_be_opened_stops_the_reader() {
        let d = std::env::temp_dir().join(format!("monolith-reader-test-open-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("find.onnx"), b"not a model").unwrap();
        assert!(eye::look(&Pixmap::new(64, 64).unwrap(), &d.to_string_lossy(), &[]).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(feature = "reader")]
    #[test]
    fn arabic_in_reading_order() {
        assert_eq!(eye::logical("رز يأ ىلع طغضا"), "اضغط على أي زر");
        assert_eq!(eye::logical("12:30 ةعاسلا"), "الساعة 12:30");
        assert_eq!(eye::logical("plain"), "plain");
    }
}
