//! gzip on every core, for making .tar.gz: `strata --gzip` squeezes what it is given (from tar)
//! and writes it out. gzip itself uses one core, so a .tar.gz took several times as long as a zip
//! of the same things. The input goes through in pieces, each squeezed by itself and ended on a
//! whole byte, joined into one ordinary gzip file (as pigz does), which every program reads.

use flate2::{Compress, Compression, FlushCompress, Status};
use std::io::{Read, Write};
use std::sync::mpsc;

const PIECE: usize = 1 << 20;

type Done = (Vec<u8>, crc32fast::Hasher);

fn squeeze(data: &[u8], level: u32, last: bool) -> std::io::Result<Done> {
    let mut crc = crc32fast::Hasher::new();
    crc.update(data);
    let mut c = Compress::new(Compression::new(level), false);
    let mut out = Vec::with_capacity(data.len() / 2 + 1024);
    let flush = if last { FlushCompress::Finish } else { FlushCompress::Sync };
    loop {
        let (taken, room) = (c.total_in() as usize, out.capacity() - out.len());
        let said = c.compress_vec(&data[taken..], &mut out, flush).map_err(std::io::Error::other)?;
        // (all of it out: it ended, or it took everything and didn't fill the room it had)
        let filled = out.capacity() == out.len();
        if said == Status::StreamEnd || (!last && c.total_in() as usize == data.len() && !filled) {
            return Ok((out, crc));
        }
        if filled || room < 64 {
            out.reserve(PIECE / 2);
        }
    }
}

/// as much as fills `buf`, or as there is left
fn fill(from: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

pub fn gzip(mut from: impl Read, to: &mut impl Write, level: u32, threads: usize) -> std::io::Result<()> {
    to.write_all(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255])?;
    let threads = threads.max(1);
    std::thread::scope(|s| {
        let (work_tx, work_rx) = mpsc::sync_channel::<(Vec<u8>, bool, mpsc::Sender<std::io::Result<Done>>)>(threads);
        let work_rx = std::sync::Arc::new(std::sync::Mutex::new(work_rx));
        for _ in 0..threads {
            let rx = work_rx.clone();
            s.spawn(move || {
                loop {
                    let got = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((data, last, back)) = got else { return };
                    let _ = back.send(squeeze(&data, level, last));
                }
            });
        }
        // (each piece's answer waited for in the order they were read; a few ahead, no more, so
        // what is held stays small however big the whole)
        let mut waiting = std::collections::VecDeque::new();
        let (mut crc, mut size) = (crc32fast::Hasher::new(), 0u64);
        let mut piece = vec![0u8; PIECE];
        let mut n = fill(&mut from, &mut piece)?;
        piece.truncate(n);
        let mut more = true;
        while more || !waiting.is_empty() {
            while more && waiting.len() < threads * 2 {
                // (one read ahead: the last one has to know it is the last)
                let mut next = vec![0u8; PIECE];
                n = fill(&mut from, &mut next)?;
                next.truncate(n);
                size += piece.len() as u64;
                more = n > 0;
                let (tx, rx) = mpsc::channel();
                let gone = |_| std::io::Error::other("a worker ended"); // (not words)
                work_tx.send((std::mem::replace(&mut piece, next), !more, tx)).map_err(gone)?;
                waiting.push_back(rx);
            }
            if let Some(rx) = waiting.pop_front() {
                let (out, c) = rx.recv().map_err(std::io::Error::other)??;
                to.write_all(&out)?;
                crc.combine(&c);
            }
        }
        drop(work_tx);
        to.write_all(&crc.finalize().to_le_bytes())?;
        to.write_all(&(size as u32).to_le_bytes())?;
        to.flush()
    })
}

/// `strata --gzip[=LEVEL]`, as tar starts it
pub fn run(level: u32) -> i32 {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let mut out = std::io::BufWriter::with_capacity(PIECE, std::io::stdout().lock());
    match gzip(std::io::stdin().lock(), &mut out, level.clamp(1, 9), threads) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("strata --gzip: {e}");
            1
        }
    }
}

/// what tar is told to squeeze with: this program, at `level`; None where that can't be said to
/// it (a path with a space in it, which tar would take apart; a tar that isn't GNU's or BSD's)
pub fn for_tar(tar: &str, level: &str) -> Option<String> {
    static KNOWS: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    let exe = std::env::current_exe().ok()?;
    // (Strata was updated while it ran: its file is called "… (deleted)", the new one is there)
    let exe = exe.to_str()?.trim_end_matches(" (deleted)").to_string();
    if cfg!(test) || exe.contains(|c: char| c.is_whitespace() || "'\"\\".contains(c)) || !std::path::Path::new(&exe).is_file() {
        return None;
    }
    let mut k = KNOWS.lock().unwrap_or_else(|e| e.into_inner());
    let knows = match k.iter().find(|(t, _)| t == tar) {
        Some((_, yes)) => *yes,
        None => {
            let said = std::process::Command::new(tar).arg("--version").stdin(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase()).unwrap_or_default();
            let yes = said.contains("gnu tar") || said.contains("bsdtar");
            k.push((tar.to_string(), yes));
            yes
        }
    };
    knows.then(|| format!("--use-compress-program={exe} --gzip={level}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(data: &[u8], threads: usize) {
        let mut out = Vec::new();
        gzip(data, &mut out, 6, threads).unwrap();
        let mut back = Vec::new();
        // (GzDecoder reads one gzip member only: all of it has to be in that one)
        flate2::read::GzDecoder::new(&out[..]).read_to_end(&mut back).unwrap();
        assert!(back == data, "{} bytes came back as {}", data.len(), back.len());
    }

    #[test]
    fn what_goes_in_comes_out() {
        // (words, and noise that doesn't squeeze: a piece then comes out bigger than it went in)
        let mut x = 7u64;
        let noise: Vec<u8> = (0..PIECE * 3 + 77).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect();
        let words: Vec<u8> = (0..400_000).flat_map(|i| format!("line {i}\n").into_bytes()).collect();
        for data in [&b""[..], b"a", &words, &noise, &words[..PIECE], &words[..PIECE * 2], &words[..PIECE + 1]] {
            for threads in [1, 3, 16] {
                there_and_back(data, threads);
            }
        }
    }

    #[test]
    fn gzip_itself_reads_it() {
        let words: Vec<u8> = (0..300_000).flat_map(|i| format!("line {i}\n").into_bytes()).collect();
        let mut out = Vec::new();
        gzip(&words[..], &mut out, 6, 8).unwrap();
        let mut c = std::process::Command::new("gzip").arg("-dc").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut i = c.stdin.take().unwrap();
        let w = std::thread::spawn(move || i.write_all(&out).unwrap());
        let back = c.wait_with_output().unwrap();
        w.join().unwrap();
        assert!(back.status.success() && back.stdout == words);
    }
}
