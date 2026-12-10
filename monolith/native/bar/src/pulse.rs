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
pub fn running() -> bool { RUNNING.load(Ordering::Relaxed) }

/// every line `pactl subscribe` prints from now on ("Event 'change' on sink #56", …)
pub fn listen() -> Receiver<String> {
    let (tx, rx) = channel();
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
    START.call_once(|| { std::thread::spawn(run); });
    rx
}

fn run() {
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
