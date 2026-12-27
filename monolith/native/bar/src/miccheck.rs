//! The microphone check (Settings → Devices → Microphone & camera): three seconds listened to, then
//! whether you're too quiet, too loud, not heard at all or just right, and the level put right with
//! a press. What it hears stays in memory and goes with the answer; nothing is kept or sent.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use tiny_skia::PixmapMut;

use crate::i18n::tr;

const RATE: usize = 16000;
const SECS: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict { Good, Quiet, Loud, Silent, Unclear, NoRecorder }

#[derive(Clone, PartialEq, Debug)]
enum Now {
    Idle,
    /// how much of it is done (0..1), how loud it is now (dB under full)
    Listening(f32, f32),
    /// the answer, and what the level should be then
    Done(Verdict, Option<f32>),
}
/// it was muted before the check, and is again
static MUTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NOW: Mutex<Now> = Mutex::new(Now::Idle);
fn now() -> Now { NOW.lock().map(|n| n.clone()).unwrap_or(Now::Idle) }
fn say(n: Now) { if let Ok(mut x) = NOW.lock() { *x = n; } }
/// it listens now: the page is drawn again as it goes
pub fn going() -> bool { matches!(now(), Now::Listening(..)) }
/// an old answer isn't shown the next time the page opens
pub fn forget() { if !going() { say(Now::Idle); } }

/// what records here, raw 16-bit mono to its output
/// (`old`: the first gave nothing at all: PipeWire's own before 1.4 doesn't know --raw)
fn recorder(old: bool) -> Option<Command> {
    let there = |p: &str| crate::launcher::on_path(p);
    let r = RATE.to_string();
    let (p, a): (&str, Vec<&str>) = match crate::audio::backend() {
        crate::audio::Backend::Wp if !old && there("pw-record") => ("pw-record", vec!["--raw", "--format", "s16", "--rate", &r, "--channels", "1", "-"]),
        crate::audio::Backend::Wp | crate::audio::Backend::Pa if there("parecord") => ("parecord", vec!["--raw", "--format=s16le", "--rate", &r, "--channels=1"]),
        crate::audio::Backend::Sndio if there("aucat") => ("aucat", vec!["-h", "raw", "-e", "s16le", "-r", &r, "-c", "0:0", "-o", "-"]),
        crate::audio::Backend::Oss if there("ffmpeg") => ("ffmpeg", vec!["-v", "quiet", "-f", "oss", "-i", "/dev/dsp", "-ar", &r, "-ac", "1", "-f", "s16le", "-"]),
        _ if there("arecord") => ("arecord", vec!["-q", "-t", "raw", "-f", "S16_LE", "-r", &r, "-c", "1"]),
        _ => return None,
    };
    let mut c = Command::new(p);
    c.args(a);
    Some(c)
}

fn db(x: f32) -> f32 { 20.0 * x.max(1e-5).log10() }
fn loud(w: &[i16]) -> f32 { db((w.iter().map(|x| (*x as f32 / 32768.0).powi(2)).sum::<f32>() / w.len().max(1) as f32).sqrt()) }

/// the answer, by tenths of a second: the loudest of them are the voice, the quietest the room.
/// And how loud the voice was
fn judge(s: &[i16]) -> (Verdict, f32) {
    // (its first moment is the microphone waking up, a click on some)
    let s = &s[(RATE / 5).min(s.len())..];
    let mut l: Vec<f32> = s.chunks_exact(RATE / 10).map(loud).collect();
    if l.len() < 10 || s.iter().all(|x| x.unsigned_abs() < 4) { return (Verdict::Silent, -100.0); }
    l.sort_by(f32::total_cmp);
    let n = (l.len() / 10).max(1);
    let mean = |x: &[f32]| x.iter().sum::<f32>() / x.len() as f32;
    let (room, voice) = (mean(&l[..n]), mean(&l[l.len() - n..]));
    let cut = s.iter().filter(|x| x.unsigned_abs() >= 32700).count() as f32 / s.len() as f32;
    let v = if cut > 0.001 || voice > -6.0 || room > -28.0 { Verdict::Loud } else if voice - room < 8.0 { Verdict::Unclear } else if voice < -34.0 { Verdict::Quiet } else { Verdict::Good };
    (v, voice)
}

/// what the level should be for a voice this loud to come to about -20 dB (its scale is the cube root
/// of how loud it is), at least a step the right way, 150 % at most
fn better(v: Verdict, level: f32, voice: f32) -> Option<f32> {
    let to = level.max(0.05) * 10f32.powf((-20.0 - voice) / 60.0);
    let to = match v { Verdict::Loud => to.min(level * 0.8).max(0.1), Verdict::Quiet => to.max(level + 0.1).min(1.5), _ => return None };
    let to = (to * 20.0).round() / 20.0;
    ((to - level).abs() > 0.02).then_some(to)
}

/// the button: checks, or puts right what the last check found and checks again
pub fn press() {
    let fix = match now() { Now::Listening(..) => return, Now::Done(_, f) => f, Now::Idle => None };
    say(Now::Listening(0.0, -100.0));
    std::thread::spawn(move || {
        if let Some(l) = fix { crate::audio::set(true, l); std::thread::sleep(Duration::from_millis(150)); }
        let (level, muted) = crate::audio::get(true).unwrap_or((1.0, false));
        // (muted: heard for the check alone, then muted again: someone in a call may have done that)
        MUTED.store(muted, std::sync::atomic::Ordering::Relaxed);
        if muted { crate::audio::mute(true, Some(false)); }
        let r = match listen() {
            None => Now::Done(Verdict::NoRecorder, None),
            Some(s) => { let (v, voice) = judge(&s); Now::Done(v, better(v, level, voice)) }
        };
        if muted { crate::audio::mute(true, Some(true)); }
        say(r);
    });
}

fn listen() -> Option<Vec<i16>> {
    let got = listen_with(false)?;
    // (it recorded nothing, not even silence: the next recorder there is)
    if got.is_empty() && crate::audio::backend() == crate::audio::Backend::Wp { return listen_with(true).filter(|g| !g.is_empty()); }
    Some(got)
}

fn listen_with(old: bool) -> Option<Vec<i16>> {
    let mut c = recorder(old)?.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut o = c.stdout.take()?;
    // (one that gives nothing at all is stopped too, which ends the reading)
    let pid = c.id() as i32;
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let e = ended.clone();
    std::thread::spawn(move || { std::thread::sleep(Duration::from_secs_f32(SECS + 3.0)); if !e.load(std::sync::atomic::Ordering::Relaxed) { unsafe { libc::kill(pid, libc::SIGTERM); } } });
    let want = (RATE as f32 * SECS) as usize;
    let (mut raw, mut buf) = (Vec::with_capacity(want * 2), [0u8; 3200]);
    while raw.len() < want * 2 {
        match o.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => raw.extend_from_slice(&buf[..n]) }
        let last: Vec<i16> = raw[raw.len().saturating_sub(3200) / 2 * 2..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        say(Now::Listening((raw.len() as f32 / 2.0 / want as f32).min(1.0), loud(&last)));
    }
    ended.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = c.kill();
    let _ = c.wait();
    Some(raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

fn words(v: Verdict, fix: bool) -> (&'static str, &'static str) {
    match v {
        Verdict::Good => ("Just right", "Others hear you well"),
        Verdict::Quiet if fix => ("Too quiet", "Others have to strain to hear you. Fix it turns it up, then listens again"),
        Verdict::Quiet => ("Too quiet", "It's as loud as it goes here: sit closer to it, or turn it up on the microphone itself"),
        Verdict::Loud if fix => ("Too loud", "It crackles, or the room roars with it. Fix it turns it down, then listens again"),
        Verdict::Loud => ("Too loud", "It's turned down already: sit further from it, or turn it down on the microphone itself"),
        Verdict::Silent => ("Nothing at all", "Its own switch may be off, it isn't plugged in, or another one is picked below"),
        Verdict::Unclear => ("Didn't hear you", "Nothing stood out from the room. Say something while it listens"),
        Verdict::NoRecorder => ("Can't listen", "There's nothing here to record with (pw-record, parecord or arecord)"),
    }
}

/// its card on the page
#[allow(clippy::too_many_arguments)]
pub fn card(p: &mut crate::draw::Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::draw::Painter;
    const H: f32 = 72.0;
    let Some(pm) = pm else { return H };
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let (on_accent, danger) = (p.colors.m("on_primary", (0, 0, 0), 1.0), p.colors.m("error", (255, 180, 171), 1.0));
    let n = now();
    crate::prefs::boxed(pm, x, y, w, H, 14.0, crate::prefrail::card(p, high), 0.0, high, s);
    let (ic, col, title, line) = match &n {
        Now::Idle => ("graphic_eq", sub, "Check your microphone", "Listens for three seconds while you speak, then says if you're too quiet or too loud"),
        Now::Listening(..) => ("mic", accent, "Say something…", ""),
        Now::Done(v, f) => { let (t, l) = words(*v, f.is_some()); let l = if MUTED.load(std::sync::atomic::Ordering::Relaxed) && matches!(v, Verdict::Good) { "It works, but it's muted: nobody hears you until you unmute it" } else { l }; (if *v == Verdict::Good { "check_circle" } else { "mic" }, if *v == Verdict::Good { accent } else { danger }, t, l) }
    };
    crate::cc::glyph_f(p, pm, ic, x + 30.0, y + H / 2.0, 24.0, col, s, *&matches!(n, Now::Done(Verdict::Good, _)));
    let label = tr(match &n { Now::Idle => "Check", Now::Listening(..) => "Listening…", Now::Done(_, Some(_)) => "Fix it", _ => "Check again" });
    let lw = p.width_k(label, 13.0 * s, 5) / s;
    let bw = (lw + 32.0).max(96.0);
    let (bx, by) = (x + w - 14.0 - bw, y + (H - 40.0) / 2.0);
    let hit = crate::prefs::Hit::Set("act", "mic.check");
    let busy = matches!(n, Now::Listening(..));
    let first = matches!(n, Now::Done(_, Some(_)));
    Painter::pill(pm, bx * s, by * s, bw * s, 40.0 * s, 10.0 * s, if first { accent } else if st.hover.as_ref() == Some(&hit) && !busy { crate::draw::lerp(highest, text, 0.12) } else { highest });
    p.text_k(pm, label, (bx + (bw - lw) / 2.0) * s, (by + 20.0) * s, 13.0 * s, if first { on_accent } else if busy { sub } else { text }, 5);
    let (tx, room) = (x + 58.0, bx - 14.0 - x - 58.0);
    p.text_k(pm, tr(title), tx * s, (y + 24.0) * s, 13.0 * s, text, 5);
    if let Now::Listening(k, l) = n {
        // how loud it is now, and how much of the three seconds is gone
        let bar = |pm: &mut PixmapMut, yy: f32, h: f32, k: f32, c| { Painter::pill(pm, tx * s, yy * s, room * s, h * s, h / 2.0 * s, highest); if k > 0.0 { Painter::pill(pm, tx * s, yy * s, (room * k).max(h) * s, h * s, h / 2.0 * s, c); } };
        bar(pm, y + 38.0, 8.0, ((l + 60.0) / 60.0).clamp(0.0, 1.0), if l > -6.0 { danger } else { accent });
        bar(pm, y + 54.0, 3.0, k, sub);
    } else {
        for (i, l) in crate::prefs::wrap(p, tr(line), 11.0 * s, room * s, 2).iter().enumerate() { p.text_k(pm, l, tx * s, (y + 42.0 + i as f32 * 14.0) * s, 11.0 * s, sub, 0); }
    }
    if !busy { hits.push((bx, by, bw, 40.0, hit)); }
    H
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a room's hiss with a voice in the middle of it, both this loud (0..1)
    fn heard(room: f32, voice: f32) -> Vec<i16> {
        let mut r = 1u32;
        (0..RATE * 3).map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (r >> 16) as f32 / 32768.0 - 1.0;
            let v = if (RATE..RATE * 2).contains(&i) { (i as f32 * 0.08).sin() * voice } else { 0.0 };
            ((n * room + v) * 32767.0).clamp(-32768.0, 32767.0) as i16
        }).collect()
    }

    #[test]
    fn a_voice_is_judged() {
        for (room, voice, want) in [(0.002, 0.15, Verdict::Good), (0.0005, 0.01, Verdict::Quiet), (0.002, 1.6, Verdict::Loud), (0.12, 0.3, Verdict::Loud), (0.003, 0.0, Verdict::Unclear), (0.0, 0.0, Verdict::Silent)] {
            assert_eq!(judge(&heard(room, voice)).0, want, "{room} {voice}");
        }
        assert_eq!(judge(&[]).0, Verdict::Silent);
        // (put right the right way, and never past what it can be)
        assert!(better(Verdict::Quiet, 0.5, -44.0).is_some_and(|l| l > 0.9 && l <= 1.5));
        assert!(better(Verdict::Quiet, 1.5, -50.0).is_none());
        assert!(better(Verdict::Loud, 1.0, -3.0).is_some_and(|l| (0.4..=0.8).contains(&l)));
        assert!(better(Verdict::Good, 1.0, -20.0).is_none());
    }
}
