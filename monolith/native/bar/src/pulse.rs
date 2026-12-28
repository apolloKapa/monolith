//! One `pactl subscribe` for the whole shell (PipeWire's PulseAudio side saying what changed),
//! its lines handed to everyone listening: the volume pop-up, the balance, the taskbar's volume.
//! Each of them used to run one of its own, and the taskbar asked wpctl every 3 s on top.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, Once};
use std::time::Duration;

static LISTENERS: Mutex<Vec<Sender<String>>> = Mutex::new(Vec::new());
static RUNNING: AtomicBool = AtomicBool::new(false);
static START: Once = Once::new();

/// whether `pactl subscribe` is running now: while it isn't (no pactl, no sound server yet), what
/// would have waited for its word looks for itself every few seconds
/// how often the sound server was reached: another number, another one (it may have started again)
pub fn round() -> u32 { ROUND.load(Ordering::Relaxed) }
static ROUND: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn running() -> bool { RUNNING.load(Ordering::Relaxed) }

/// every line `pactl subscribe` prints from now on ("Event 'change' on sink #56", …)
pub fn listen() -> Receiver<String> {
    let (tx, rx) = channel();
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
    START.call_once(|| { std::thread::spawn(run); });
    rx
}

fn run() {
    // (sndio, OpenBSD's: pactl would start PulseAudio by itself. sndioctl -m says each change
    // instead, "output[0].level=0.502", passed on in pactl's words so the OSD and the bar follow it)
    if !crate::audio::pulse_ok() {
        match crate::audio::backend() { crate::audio::Backend::Sndio => sndio(), crate::audio::Backend::Oss => oss(), _ => {} }
        return;
    }
    loop {
        // (it ends when the shell does: left behind, one a restart, they filled the sound server's
        // room for clients and nothing new could listen)
        let mut cmd = Command::new("pactl");
        cmd.arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null());
        crate::reap::plain_words(&mut cmd);
        #[cfg(target_os = "linux")]
        unsafe { use std::os::unix::process::CommandExt; cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
        if let Ok(mut child) = cmd.spawn() {
            if let Some(out) = child.stdout.take() {
                RUNNING.store(true, Ordering::Relaxed);
                ROUND.fetch_add(1, Ordering::Relaxed);
                // (there again, or for the first time: whoever keeps something of a server looks anew)
                LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|tx| tx.send("Event 'change' on server #0".into()).is_ok());
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|tx| tx.send(line.clone()).is_ok());
                }
            }
            RUNNING.store(false, Ordering::Relaxed);
            let _ = child.kill();
            let _ = child.wait();
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// OSS (FreeBSD's mixer) tells no one of a change: looked at once a second, and a change passed on
fn oss() {
    RUNNING.store(true, Ordering::Relaxed);
    let mut last = String::new();
    loop {
        if let Ok(o) = Command::new("mixer").arg("-o").stdin(Stdio::null()).stderr(Stdio::null()).output() {
            let now = String::from_utf8_lossy(&o.stdout).to_string();
            if !last.is_empty() && now != last {
                let changed = |n: &str| now.lines().filter(|l| l.starts_with(n)).ne(last.lines().filter(|l| l.starts_with(n)));
                let mut said = Vec::new();
                if changed("vol.") { said.push("Event 'change' on sink #0"); }
                if changed("mic.") || changed("rec.") || changed("igain.") { said.push("Event 'change' on source #0"); }
                for w in said { LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|tx| tx.send(w.to_string()).is_ok()); }
            }
            last = now;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn sndio() {
    // (no sound device: sndioctl -m ends at once. Asked again after 3 s, then less and less
    // often, up to a minute: it was a process every 3 s all day on a PC without sound)
    let mut wait = 3u64;
    loop {
        let started = std::time::Instant::now();
        let mut cmd = Command::new("sndioctl");
        cmd.arg("-m").stdout(Stdio::piped()).stderr(Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            if let Some(out) = child.stdout.take() {
                RUNNING.store(true, Ordering::Relaxed);
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    // ("output[0].level=0.502", a channel each; "output.level" where it's one control)
                    let said = if line.starts_with("output.") || line.starts_with("output[") { "Event 'change' on sink #0" }
                        else if line.starts_with("input.") || line.starts_with("input[") { "Event 'change' on source #0" } else { continue };
                    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|tx| tx.send(said.to_string()).is_ok());
                }
            }
            RUNNING.store(false, Ordering::Relaxed);
            let _ = child.kill();
            let _ = child.wait();
        }
        wait = if started.elapsed() > Duration::from_secs(30) { 3 } else { (wait * 2).min(60) };
        std::thread::sleep(Duration::from_secs(wait));
    }
}

/// (tests: a line said to every listener as if pactl had)
#[cfg(test)]
pub fn say(line: &str) { LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|tx| tx.send(line.to_string()).is_ok()); }
